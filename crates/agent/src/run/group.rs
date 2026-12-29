//! Several actions from one reply, run in order with one view at the end. Each step is an ordinary
//! call through [`Tools::run`]: the same parsing, policy, approvals, focus and Stop checks.
use super::*;
use crate::tools::step;

/// A step changed more of the view than this: a new page, dialog or scroll position.
const NAVIGATED: f64 = 0.2;

/// Half the side of the box around an aimed point that must still look as it did.
const AIM: f64 = 24.;

/// Whether most of what is around any point this step aims at has been replaced.
fn covered(call: &Call, seen: &Image, now: &Image) -> bool {
    let points = match call {
        Call::Click { at, .. } | Call::Move { at, .. } | Call::Scroll { at, .. } => {
            at.iter().copied().collect()
        }
        Call::Drag { from, to, path, .. } => {
            let mut points = vec![*from, *to];
            points.extend(path.iter().flatten());
            points
        }
        _ => vec![],
    };
    points.into_iter().any(|p| {
        let area = Region {
            x: p.x - AIM,
            y: p.y - AIM,
            w: 2. * AIM,
            h: 2. * AIM,
        };
        matches!((seen.crop(&area), now.crop(&area)), (Some(a), Some(b)) if a.share_changed(&b) > 0.5)
    })
}

/// Positions and element numbers belong to the view the model saw. A name is looked up when its
/// step runs.
fn aims(call: &Call) -> bool {
    let number = |element: &Option<String>| {
        (element.as_ref()).is_some_and(|e| e.trim().parse::<u32>().is_ok())
    };
    match call {
        Call::Click { at, element, .. }
        | Call::Move { at, element }
        | Call::Scroll { at, element, .. } => at.is_some() || number(element),
        Call::Drag { .. } => true,
        Call::SetValue { element, .. } => element.trim().parse::<u32>().is_ok(),
        Call::TypeText { element, .. } => number(element),
        _ => false,
    }
}

/// What the next step of a group or a script may still rely on.
#[derive(Default)]
pub(super) struct Footing {
    /// The view the model saw, to tell when its positions stop applying.
    pub(super) seen: Option<Image>,
    pub(super) stale: bool,
}

pub(super) const STOPPED: &str = "stopped or paused by the user";

pub(crate) const CORRECTED: &str = "the user sent a correction, which follows these results";

impl<D: Desktop> Tools<D> {
    pub(super) async fn ready(
        &mut self,
        call: &Call,
        footing: &mut Footing,
        first: bool,
    ) -> Result<(), &'static str> {
        // The worker's single thread also runs the stop watcher; give it its turn.
        tokio::task::yield_now().await;
        self.supervisor.hold().await;
        if self.supervisor.state() != State::Running {
            return Err(STOPPED);
        }
        // An earlier input may open a dialog well after its own short settle. Only a step
        // that aims afterwards waits for that.
        self.late = None;
        if aims(call)
            && !footing.stale
            && !first
            && let Some(seen) = &footing.seen
        {
            // Setting through accessibility acts on the very element or not at all, so it
            // cannot land on a late dialog. A replace that has to type instead waits there.
            if matches!(
                call,
                Call::SetValue { .. }
                    | Call::TypeText {
                        replace: Some(true),
                        element: Some(_),
                        ..
                    }
            ) {
                self.late = Some(seen.clone());
            } else {
                let now = self.settled().await;
                footing.stale = now.is_none_or(|now| {
                    seen.share_changed(&now) > NAVIGATED || covered(call, seen, &now)
                });
                if self.supervisor.state() != State::Running {
                    return Err(STOPPED);
                }
            }
        }
        if footing.stale && aims(call) {
            return Err(
                "an earlier step changed the view, so its position no longer applies. Look before aiming again",
            );
        }
        Ok(())
    }

    pub(crate) async fn group(
        &mut self,
        id: &str,
        steps: &[serde_json::Map<String, serde_json::Value>],
    ) -> ToolResult {
        let expanded: Vec<(&str, Vec<_>)> = match steps.iter().map(step).collect() {
            Ok(steps) => steps,
            Err(reject) => return ToolResult::failed(id, reject.to_string()),
        };
        // More steps than one call may run without a look: the rest waits for the next one.
        let within = (expanded.iter().take(crate::tools::MAX_STEPS))
            .map(|(_, calls)| calls.len())
            .sum::<usize>();
        let steps: Vec<(String, Call)> = expanded
            .into_iter()
            .enumerate()
            .flat_map(|(i, (op, calls))| {
                let many = calls.len() > 1;
                calls.into_iter().map(move |(tool, call)| {
                    let n = i + 1;
                    if many {
                        (format!("{n} {op}/{tool}"), call)
                    } else {
                        (format!("{n} {op}"), call)
                    }
                })
            })
            .collect();
        let total = steps.len();
        let mut footing = Footing::default();
        // A note touches nothing: the steps around it behave as if it were not there.
        let note = |c: &Call| matches!(c, Call::Note { .. });
        if steps
            .iter()
            .filter(|(_, c)| !note(c))
            .skip(1)
            .any(|(_, c)| aims(c))
        {
            footing.seen = self.clean_sample().await;
        }
        let mut lines = Vec::with_capacity(total);
        let mut stopped = None;
        let mut untouched = true;
        for (i, (label, call)) in steps.iter().enumerate() {
            let n = i + 1;
            let ready = self.ready(call, &mut footing, untouched).await;
            // Checked after `ready`, which waits out typing.
            let ready = ready.and_then(|()| match self.supervisor.has_steer() {
                true => Err(CORRECTED),
                false => Ok(()),
            });
            if let Err(why) = ready {
                stopped = Some(if why == STOPPED {
                    format!("Stopped before step {label}: {why}.")
                } else {
                    format!("Step {label} skipped: {why}.")
                });
                break;
            }
            let last = n == within;
            let handoff = call.policy() == Policy::Handoff;
            let scrolls = matches!(call, Call::Scroll { .. });
            self.quiet = !last;
            let keys = |c: &Call| matches!(c, Call::PressKeys { .. });
            self.typing_on = keys(call) && steps.get(n).is_some_and(|(_, next)| keys(next));
            let result = self.run(id, call.clone()).await;
            self.quiet = false;
            self.typing_on = false;
            let failed = if result.ok { "" } else { " failed" };
            lines.push(format!("{label}{failed}: {}", result.text));
            if !result.ok || self.has_ended() || self.limited {
                stopped = Some(format!("Stopped at step {label}."));
                break;
            }
            if last {
                break;
            }
            if note(call) {
                continue;
            }
            untouched = false;
            match self
                .between_steps(
                    handoff,
                    footing.seen.as_ref(),
                    steps[n..].iter().any(|(_, c)| aims(c)),
                )
                .await
            {
                Ok(changed) => footing.stale |= changed || scrolls,
                Err(why) => {
                    stopped = Some(format!("Stopped after step {label}: {why}."));
                    break;
                }
            }
        }
        let ran = lines.len();
        if stopped.is_none() && within < total {
            stopped = Some(format!(
                "One call runs {} steps. Look at the result, then go on.",
                crate::tools::MAX_STEPS
            ));
        }
        let ok = stopped.is_none();
        let mut text = format!("Ran {ran} of {total} actions. {}", lines.join("; "));
        if !text.ends_with(['.', '!', '?', '\n']) {
            text.push('.');
        }
        if let Some(why) = stopped {
            self.release_pointer().await;
            text.push_str(&format!(" {why}"));
            if ran < total {
                let skipped: Vec<_> = steps
                    .iter()
                    .skip(ran)
                    .map(|(label, _)| label.as_str())
                    .collect();
                text.push_str(&format!(" Not run: {}.", skipped.join(", ")));
            }
            if ran > 1 {
                text.push_str(" Steps that ran were not undone; do not repeat them blindly.");
            }
        }
        ToolResult {
            id: id.into(),
            ok,
            text,
            image: None,
        }
    }

    /// The view once an earlier input has had time to open something late.
    async fn settled(&mut self) -> Option<Image> {
        if let Some(at) = self.input_at {
            // The clean sample waits this long itself for the pointer to leave.
            let lead = match self.own_pointer {
                Some(_) => crate::desktop::HIDE,
                None => Duration::ZERO,
            };
            tokio::select! {
                biased;
                _ = self.supervisor.stopped() => {}
                _ = sleep_until(at + LATE - lead) => {}
            }
        }
        self.clean_sample().await
    }

    /// Before a replace that was not waited for falls back to the keyboard or pointer.
    pub(super) async fn moved_late(&mut self) -> bool {
        let Some(seen) = self.late.take() else {
            return false;
        };
        let now = self.settled().await;
        now.is_none_or(|now| seen.share_changed(&now) > NAVIGATED)
    }

    /// Only what the next step needs: the right window has focus, and whether the view moved
    /// on from the one the model saw.
    pub(crate) async fn between_steps(
        &mut self,
        handoff: bool,
        seen: Option<&Image>,
        aimed_later: bool,
    ) -> Result<bool, String> {
        // Nothing queued may follow a launch that never took focus: the model has not seen
        // which window it would land in.
        if handoff && self.launch_unfocused {
            return Err("the launched window did not take focus".into());
        }
        let mut want = self.shown_window;
        let mut moved = handoff;
        if !handoff && let Some(from) = want {
            let now = self.focused_window_id().await?;
            if now != Some(from) {
                // A window the step itself opened or closed; anything else ends the group.
                if !now.is_some_and(|now| self.follow_focus(from, now)) {
                    self.invalidate_view();
                    return Err("the target window changed".into());
                }
                (want, moved) = (now, true);
            }
        }
        if moved {
            self.look().await?;
            if want.is_some() && self.shown_window != want {
                return Err("the target window changed".into());
            }
            return Ok(true);
        }
        // Only a later position depends on how much of the view moved.
        if !aimed_later {
            return Ok(false);
        }
        Ok(match (seen, self.baseline().await) {
            (Some(seen), Some(now)) => seen.share_changed(&now) > NAVIGATED,
            _ => true,
        })
    }
}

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
        Call::Click { at, .. } | Call::Move { at, .. } | Call::Scroll { at, .. } => [*at, None],
        Call::Drag { from, to } => [Some(*from), Some(*to)],
        _ => [None, None],
    };
    points.into_iter().flatten().any(|p| {
        let area = Region {
            x: p.x - AIM,
            y: p.y - AIM,
            w: 2. * AIM,
            h: 2. * AIM,
        };
        matches!((seen.crop(&area), now.crop(&area)), (Some(a), Some(b)) if a.share_changed(&b) > 0.5)
    })
}

/// Positions and element numbers belong to the view the model saw.
fn aims(call: &Call) -> bool {
    match call {
        Call::Click { .. } | Call::Move { .. } | Call::Drag { .. } | Call::SetValue { .. } => true,
        Call::Scroll { at, element, .. } => at.is_some() || element.is_some(),
        Call::TypeText { element, .. } => element.is_some(),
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

impl<D: Desktop> Tools<D> {
    /// Whether this step may run now. Err: why not.
    pub(super) async fn ready(
        &mut self,
        call: &Call,
        footing: &mut Footing,
        first: bool,
    ) -> Result<(), &'static str> {
        // The worker's single thread also runs the stop watcher; give it its turn.
        tokio::task::yield_now().await;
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
        let offered = self.offered();
        let steps: Vec<_> = match steps.iter().map(|s| step(offered, s)).collect() {
            Ok(steps) => steps,
            Err(reject) => return ToolResult::failed(id, reject.to_string()),
        };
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
            footing.seen = self.baseline().await;
        }
        let mut lines = Vec::with_capacity(total);
        let mut stopped = None;
        let mut untouched = true;
        for (i, (name, call)) in steps.iter().enumerate() {
            let n = i + 1;
            if let Err(why) = self.ready(call, &mut footing, untouched).await {
                stopped = Some(if why == STOPPED {
                    format!("Stopped before step {n}: {why}.")
                } else {
                    format!("Step {n} {name} skipped: {why}.")
                });
                break;
            }
            let last = n == total;
            let handoff = call.policy() == Policy::Handoff;
            let scrolls = matches!(call, Call::Scroll { .. });
            self.quiet = !last;
            self.asked = false;
            let result = self.run(id, call.clone()).await;
            self.quiet = false;
            lines.push(format!("{n} {name}: {}", result.text));
            if !result.ok || self.has_ended() || self.limited {
                stopped = Some(format!("Stopped at step {n} {name}."));
                break;
            }
            if last {
                break;
            }
            if note(call) {
                continue;
            }
            untouched = false;
            if self.asked {
                stopped = Some(format!(
                    "Stopped after step {n} {name}: it needed the user's approval, so look before going on."
                ));
                break;
            }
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
                    stopped = Some(format!("Stopped after step {n} {name}: {why}."));
                    break;
                }
            }
        }
        // The late-change note replaces a single click's text; it would erase this report.
        self.late_click = None;
        let ran = lines.len();
        let ok = stopped.is_none();
        let mut text = format!("Ran {ran} of {total} steps. {}", lines.join("; "));
        if let Some(why) = stopped {
            self.release_pointer().await;
            text.push_str(&format!(" {why}"));
            if ran < total {
                let skipped: Vec<_> = steps
                    .iter()
                    .enumerate()
                    .skip(ran)
                    .map(|(i, (name, _))| format!("{} {name}", i + 1))
                    .collect();
                text.push_str(&format!(" Not run: {}.", skipped.join(", ")));
            }
            text.push_str(" Steps that ran were not undone; do not repeat them blindly.");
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
            tokio::select! {
                biased;
                _ = self.supervisor.stopped() => {}
                _ = sleep_until(at + LATE) => {}
            }
        }
        self.baseline().await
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
    pub(super) async fn between_steps(
        &mut self,
        handoff: bool,
        seen: Option<&Image>,
        aimed_later: bool,
    ) -> Result<bool, String> {
        if handoff {
            self.look().await?;
            return Ok(true);
        }
        if let Some(want) = self.expected_focus()?.or(self.shown_window) {
            let now = self.focused_window_id().await?;
            if now != Some(want) {
                // A window the step itself opened or closed; anything else ends the group.
                if !self.follow_focus(want, now) {
                    self.invalidate_view();
                    return Err("the target window changed".into());
                }
                self.look().await?;
                return Ok(true);
            }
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

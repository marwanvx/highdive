//! Several actions from one reply, run in order with one view at the end. Each step is an ordinary
//! call through [`Tools::run`]: the same parsing, policy, approvals, focus and Stop checks.
use super::*;
use crate::tools::{GROUP, step};

/// A step changed more of the view than this: a new page, dialog or scroll position.
const NAVIGATED: f64 = 0.2;

/// Half the side of the box around an aimed point that must still look as it did.
const AIM: f64 = 24.;

/// The box a drag stays in. A shape it paints there is no new view: the next one may touch it.
pub(super) fn crossed(call: &Call) -> Option<Region> {
    let Call::Drag { from, to, path, .. } = call else {
        return None;
    };
    let points = || path.iter().flatten().chain([from, to]);
    let least = |of: fn(&Point) -> f64| points().map(of).fold(f64::MAX, f64::min) - AIM;
    let most = |of: fn(&Point) -> f64| points().map(of).fold(f64::MIN, f64::max) + AIM;
    let (x, y) = (least(|p| p.x), least(|p| p.y));
    Some(Region {
        x,
        y,
        w: most(|p| p.x) - x,
        h: most(|p| p.y) - y,
    })
}

/// Whether a step can no longer aim on the view the model saw. After a large change, such as a filled
/// canvas or a new page, a point still holds where something distinct looks just as it did.
fn moved_on(call: &Call, drawn: &[Region], seen: &Image, now: &Image) -> bool {
    // Only another drag goes on where one painted: a drop may also have opened a dialog there.
    let drawn = match call {
        Call::Drag { .. } => drawn,
        _ => &[],
    };
    let points = points(call);
    let holds = |p: &Point| {
        let area = around(p);
        matches!((seen.crop(&area), now.crop(&area)),
            (Some(a), Some(b)) if !a.plain() && a.share_changed(&b) < 0.02)
    };
    covered(&points, drawn, seen, now)
        || seen.share_changed_beside(now, drawn) > NAVIGATED && !points.iter().all(holds)
}

/// Where a step aims. None: at a control, by its number.
fn points(call: &Call) -> Vec<Point> {
    match call {
        Call::Click { at, .. } | Call::Move { at, .. } | Call::Scroll { at, .. } => {
            at.iter().copied().collect()
        }
        Call::Drag { from, to, path, .. } => {
            let mut points = vec![*from, *to];
            points.extend(path.iter().flatten());
            points
        }
        _ => vec![],
    }
}

fn around(p: &Point) -> Region {
    Region {
        x: p.x - AIM,
        y: p.y - AIM,
        w: 2. * AIM,
        h: 2. * AIM,
    }
}

/// Whether most of what is around any of these points has been replaced, other than by what a
/// drag painted.
fn covered(points: &[Point], drawn: &[Region], seen: &Image, now: &Image) -> bool {
    let painted = |p: &Point| {
        (drawn.iter()).any(|r| p.x >= r.x && p.y >= r.y && p.x <= r.x + r.w && p.y <= r.y + r.h)
    };
    points.iter().filter(|p| !painted(p)).any(|p| {
        let area = around(p);
        matches!((seen.crop(&area), now.crop(&area)), (Some(a), Some(b)) if a.share_changed(&b) > 0.5)
    })
}

/// Positions and element numbers belong to the view the model saw: a new one deals new numbers. Until
/// then a number is the control it was shown on, wherever that is now. A name is looked up when its step runs.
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
pub(crate) struct Footing {
    /// The view the model saw, to tell when its positions stop applying.
    pub(super) seen: Option<Image>,
    /// The controls that were in it.
    pub(super) controls: Vec<Element>,
    pub(super) stale: bool,
    /// Where drags went since.
    pub(super) drawn: Vec<Region>,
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
            } else if !points(call).is_empty() {
                let now = self.settled().await;
                let aimed = points(call);
                footing.stale = match now {
                    None => true,
                    Some(now) => {
                        moved_on(call, &footing.drawn, seen, &now)
                            && (covered(&aimed, &[], seen, &now)
                                || !self.still_there(&aimed, &footing.controls).await)
                    }
                };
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

    /// Whether each point is on a control that the app still reports as the same one in the same place,
    /// though it looks different, such as a tool that is no longer the chosen one.
    async fn still_there(&mut self, points: &[Point], before: &[Element]) -> bool {
        let mut aimed = Vec::new();
        for p in points {
            let Ok((x, y)) = self.desktop.locate(p.x, p.y).await else {
                return false;
            };
            // The pixel the pointer goes to.
            let (x, y) = (x.round() as i32, y.round() as i32);
            // A place in a text is not a place on a control.
            let on = before.iter().filter(|e| {
                let r = e.rect;
                e.handle.is_some()
                    && !TEXT.contains(&e.role)
                    && (r.x..r.x + r.width).contains(&x)
                    && (r.y..r.y + r.height).contains(&y)
            });
            let Some(on) = on.min_by_key(|e| i64::from(e.rect.width) * i64::from(e.rect.height))
            else {
                return false;
            };
            aimed.push(on.clone());
        }
        self.refresh().await.is_ok() && aimed.iter().all(|e| self.elements.items().contains(e))
    }

    pub(crate) async fn group(
        &mut self,
        id: &str,
        steps: &[serde_json::Map<String, serde_json::Value>],
    ) -> ToolResult {
        let expanded: Vec<(&str, Vec<_>)> = match steps.iter().map(step).collect() {
            Ok(steps) => steps,
            Err(reject) => {
                self.save_failure(GROUP, "bad arguments");
                return ToolResult::failed(id, reject.to_string());
            }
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
        let ops: Vec<_> = steps.iter().map(|(label, _)| label.as_str()).collect();
        self.log(GROUP, serde_json::json!({"steps": ops}));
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
            footing.controls = self.elements.items().to_vec();
        }
        let numbers = self.elements.numbers();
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
            let keys = |c: &Call| matches!(c, Call::PressKeys { .. });
            let pace = self.pace;
            if !last {
                let typing = keys(call) && steps.get(n).is_some_and(|(_, next)| keys(next));
                self.pace = if typing { Pace::Keys } else { Pace::Step };
            }
            if aims(call) {
                self.elements.renumber(numbers.clone());
            }
            let result = self.run(id, call.clone()).await;
            self.pace = pace;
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
            footing.drawn.extend(crossed(call));
            match self
                .between_steps(
                    handoff,
                    Some(&footing),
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
            // The steps that ran are saved; why the rest did not is said only here.
            self.save_failure(GROUP, &why);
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

    /// Before a replace after a step that was not waited for falls back to the pointer.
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
        footing: Option<&Footing>,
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
        // With one, `ready` compares them where the next step aims, once the screen is quiet.
        Ok(footing.is_none_or(|f| f.seen.is_none()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The door goes into the wall that was painted before it; the toolbox beside them is untouched.
    #[test]
    fn a_painted_shape_is_no_new_view_but_a_dialog_is() {
        let drag = |json: &str| {
            step(&serde_json::from_str(json).unwrap())
                .unwrap()
                .1
                .remove(0)
                .1
        };
        let wall = drag(r#"{"op":"drag","at":{"x":100,"y":100},"to":{"x":250,"y":250}}"#);
        let door = drag(r#"{"op":"drag","at":{"x":160,"y":180},"to":{"x":190,"y":250}}"#);
        let seen = Image {
            width: 300,
            height: 300,
            bgr: vec![255; 300 * 300 * 3],
        };
        let paint = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            let mut now = seen.clone();
            for y in y {
                now.bgr[(y * 300 + x.start) * 3..(y * 300 + x.end) * 3].fill(0);
            }
            now
        };
        let mut footing = Footing::default();
        let stale = |footing: &Footing, now: &Image| moved_on(&door, &footing.drawn, &seen, now);
        let painted = paint(100..250, 100..250);
        assert!(stale(&footing, &painted), "nothing of ours painted it");
        footing.drawn.extend(crossed(&wall));
        assert!(!stale(&footing, &painted));
        assert!(stale(&footing, &paint(0..300, 0..300)), "another page");
        let click = drag(r#"{"op":"click","at":{"x":175,"y":200}}"#);
        assert!(
            moved_on(&click, &footing.drawn, &seen, &painted),
            "a drop may have opened a dialog there"
        );
    }

    /// Filling a canvas changes most of the view and leaves its toolbox where it was.
    #[test]
    fn a_button_that_looks_the_same_is_still_there_after_a_large_change() {
        let mut seen = Image {
            width: 300,
            height: 300,
            bgr: vec![255; 300 * 300 * 3],
        };
        for y in 20..40 {
            seen.bgr[(y * 300 + 20) * 3..(y * 300 + 40) * 3].fill(90);
        }
        let mut now = seen.clone();
        now.bgr[100 * 300 * 3..].fill(0);
        let click = |x: f64, y: f64| Call::Click {
            at: Some(Point { x, y }),
            element: None,
            button: None,
            keys: None,
        };
        assert!(!moved_on(&click(30., 30.), &[], &seen, &now));
        assert!(
            moved_on(&click(200., 40.), &[], &seen, &now),
            "an empty spot tells nothing"
        );
        assert!(moved_on(&click(200., 200.), &[], &seen, &now));
    }
}

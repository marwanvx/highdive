//! The start shortcut is also a stop. Push-to-talk's key edges (true down, false up) pass through
//! here on their way to the recognizer: a press while the agent acts stops it and is swallowed with
//! its release, so the same key that starts listening ends a task. With nothing running, or with no
//! daemon to ask, the press goes on unchanged and starts an utterance as before.
use std::{
    sync::mpsc::{Receiver, channel},
    thread,
};

/// For the live hotkey: asks the running daemon, through the control socket's `stop`.
pub fn start_key(edges: Receiver<Option<bool>>) -> Receiver<Option<bool>> {
    guard(edges, || crate::stop().unwrap_or(false))
}

/// `stop` returns true when it stopped a running task.
pub fn guard(
    edges: Receiver<Option<bool>>,
    mut stop: impl FnMut() -> bool + Send + 'static,
) -> Receiver<Option<bool>> {
    let (out, guarded) = channel();
    thread::spawn(move || {
        let mut swallowing = false;
        // The adapter normalizes repeats. None is a lost session, never a release.
        for edge in edges {
            if edge == Some(true) {
                swallowing = stop();
            } else if std::mem::take(&mut swallowing) {
                continue;
            }
            if !swallowing && out.send(edge).is_err() {
                break;
            }
        }
    });
    guarded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A fake adapter's edges through the guard; `acting` says per press whether a task was running.
    fn run(edges: &[bool], acting: &'static [bool]) -> (Vec<bool>, usize) {
        let (tx, rx) = channel();
        let (mut acting, asked) = (acting.iter().copied(), Arc::new(Mutex::new(0)));
        let count = asked.clone();
        let guarded = guard(rx, move || {
            *count.lock().unwrap() += 1;
            acting.next().unwrap_or(false)
        });
        edges.iter().for_each(|e| tx.send(Some(*e)).unwrap());
        drop(tx);
        let seen = guarded.iter().flatten().collect();
        let asked = *asked.lock().unwrap();
        (seen, asked)
    }

    #[test]
    fn a_press_while_the_agent_acts_stops_it_and_never_starts_listening() {
        // Press and release while acting: nothing reaches the recognizer.
        assert_eq!(run(&[true, false], &[true]), (vec![], 1));
    }

    #[test]
    fn a_press_with_nothing_running_starts_listening_as_before() {
        assert_eq!(run(&[true, false], &[false]), (vec![true, false], 1));
    }

    #[test]
    fn disconnect_is_forwarded_without_submitting_a_release() {
        let (tx, rx) = channel();
        let guarded = guard(rx, || false);
        let edges = [Some(true), None, Some(true), Some(false)];
        for edge in edges {
            tx.send(edge).unwrap();
        }
        drop(tx);
        assert_eq!(guarded.iter().collect::<Vec<_>>(), edges);
    }

    #[test]
    fn each_press_decides_for_itself_and_a_release_is_asked_nothing() {
        // Stopped one task, then the next press talks; the release of a talking press passes.
        let (seen, asked) = run(
            &[true, false, true, false, true, false],
            &[true, false, true],
        );
        assert_eq!((seen, asked), (vec![true, false], 3));
    }
}

//! Scenes from the Linux window systems, and the guarded capture from a PipeWire stream.
use super::{ScreenStream, pixels};
use crate::capture::{
    Frame,
    filter::{ModelFrame, Rect, Rotation, Scene, Transform, denied, reason},
};
use ashpd::desktop::screencast::Stream;
use std::io;

pub mod accessibility;
pub mod gnome;
pub mod x11;

mod diagnostics;
use diagnostics::timed;
use highdive_core::capture_stats::record;
use tokio::time::Instant;

impl ScreenStream {
    /// `snapshot(false)` describes the screen before the frame and `snapshot(true)` after it; the two
    /// must be equal. `redraw` runs while the frame is awaited, to get one out of a still screen.
    pub async fn capture_for_model(
        &mut self,
        snapshot: impl AsyncFnMut(bool) -> io::Result<Scene>,
        redraw: impl AsyncFn(),
    ) -> io::Result<ModelFrame> {
        self.capture_with(snapshot, redraw, Scene::filter_fitting)
            .await
    }

    async fn capture_with(
        &mut self,
        mut snapshot: impl AsyncFnMut(bool) -> io::Result<Scene>,
        redraw: impl AsyncFn(),
        filter: fn(&Scene, &Frame) -> io::Result<ModelFrame>,
    ) -> io::Result<ModelFrame> {
        let deadline = Instant::now() + super::startup() * 2 + super::max_age();
        for attempt in 1..=3 {
            let result = async {
                let before = timed("before", deadline, "before_timeout", snapshot(false)).await?;
                let start = pixels::now().map_err(|_| denied("clock"))?;
                // The repaint is asked for after `start`, so the frame it makes passes the check.
                let wait = self.capture_matching(|f| f.timestamp >= start);
                let frame = timed("acquire", deadline, "acquisition_timeout", async {
                    tokio::join!(redraw(), wait).1
                })
                .await
                .map_err(|err| match err.kind() {
                    io::ErrorKind::BrokenPipe => denied("stream_closed"),
                    io::ErrorKind::TimedOut => denied("acquisition_timeout"),
                    _ => err,
                })?;
                let pts = frame.timestamp;
                record("age_acquired", pixels::now()?.saturating_sub(pts));
                // Filtering can outlast MAX_AGE. Keep it off the executor and measure age without
                // rejecting an already fresh acquisition for the time spent masking it.
                let (before, output) = timed("filter", deadline, "filter_timeout", async move {
                    tokio::task::spawn_blocking(move || {
                        filter(&before, &frame).map(|image| (before, image))
                    })
                    .await
                    .map_err(|_| denied("filter_worker"))?
                })
                .await?;
                record("age_filtered", pixels::now()?.saturating_sub(pts));
                let after = timed("after", deadline, "after_timeout", snapshot(true)).await?;
                if self.frames.has_changed().is_err() {
                    return Err(denied("stream_closed"));
                }
                before.validate(&after)?;
                record("age_handoff", pixels::now()?.saturating_sub(pts));
                Ok(output)
            }
            .await;
            if attempt == 3
                || !matches!(&result,Err(e) if reason(e).starts_with("changed_") || matches!(reason(e),"snapshot"|"focus_count"))
            {
                return result;
            }
            tokio::time::sleep_until(
                deadline.min(Instant::now() + std::time::Duration::from_millis(15)),
            )
            .await;
        }
        unreachable!()
    }
}

impl Transform {
    /// Monitor metadata describes the stream, never the focused window.
    pub fn from_portal(stream: &Stream, rotation: Rotation) -> io::Result<Self> {
        let (x, y) = stream.position().ok_or_else(|| denied("stream_position"))?;
        let (width, height) = stream.size().ok_or_else(|| denied("stream_size"))?;
        if width <= 0 || height <= 0 {
            return Err(denied("stream_dimensions"));
        }
        Ok(Self {
            logical: Rect {
                x,
                y,
                width,
                height,
            },
            rotation,
        })
    }
}

#[cfg(test)]
mod tests;

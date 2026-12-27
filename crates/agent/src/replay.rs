//! `do` steps with no model, for a live model's `act`: the same checks, approvals, focus guard and
//! Stop as a call of the chosen provider's, on its session's desktop.
use crate::{agent::Outcome, desktop::Desktop, run::Tools, stream::Batch};
use std::io;

pub(crate) async fn replay<D: Desktop>(tools: &mut Tools<D>, args: &str) -> io::Result<Outcome> {
    let settings = highdive_core::request_settings()?;
    tools.set_approvals(settings.approvals);
    tools.set_glide(settings.glide);
    steps(tools, args).await
}

pub(crate) async fn steps<D: Desktop>(tools: &mut Tools<D>, args: &str) -> io::Result<Outcome> {
    tools.begin_request(crate::tools::MAX_STEPS);
    tools.desktop_ready().await?;
    // Input is aimed at what is on screen now; a step that needs no view goes on without one.
    let _ = tools.frame().await;
    let result = Batch::default().dispatch(tools, "live", "do", args).await;
    tools.release_marks().await;
    Ok(tools.outcome().unwrap_or_else(|| Outcome::Done {
        success: result.ok,
        // Each step's own result went out as it ran.
        summary: if result.ok {
            "Done.".into()
        } else {
            result.text
        },
    }))
}

/// A fresh filtered view, published for `Supervisor::view` by taking it.
pub(crate) async fn view<D: Desktop>(tools: &mut Tools<D>) -> io::Result<()> {
    tools.begin_request(1);
    tools.desktop_ready().await?;
    tools.frame().await.map(drop).map_err(io::Error::other)
}

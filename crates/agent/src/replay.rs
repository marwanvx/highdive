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
    // The model hears the result when the last input is sent; what that paints is seen later.
    tools.unwaited = true;
    let mut args: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
    let picture = args.as_object_mut().and_then(|args| args.remove("view"));
    let positions = (args["steps"].as_array().into_iter().flatten())
        .any(|step| step.get("x").is_some() || step.get("y").is_some());
    // Input is aimed at what is on screen now. Keys and controls aim at no point, so they need
    // only the window: a screenshot would cost them the latency and prove nothing more.
    if aims(&args) {
        let _ = tools.frame().await;
    } else {
        tools.expect_focused().await?;
    }
    // Positions are the model's, on the picture it got rather than the frame just taken.
    let picture = picture.and_then(|number| number.as_u64());
    if positions && let Err(why) = tools.place(picture, &mut args["steps"]).await {
        tools.release_marks().await;
        return Ok(Outcome::Done {
            success: false,
            summary: why,
        });
    }
    let args = args.to_string();
    let result = Batch::default().dispatch(tools, "live", "do", &args).await;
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

fn aims(args: &serde_json::Value) -> bool {
    args["steps"].as_array().is_none_or(|steps| {
        steps.iter().any(|step| {
            !matches!(
                step["op"].as_str(),
                Some("key" | "media" | "volume" | "open" | "focus" | "wait")
            )
        })
    })
}

/// A fresh filtered view, published for `Supervisor::view` by taking it.
pub(crate) async fn view<D: Desktop>(tools: &mut Tools<D>) -> io::Result<()> {
    tools.begin_request(1);
    tools.desktop_ready().await?;
    tools.name_apps().await;
    tools.frame().await.map(drop).map_err(io::Error::other)
}

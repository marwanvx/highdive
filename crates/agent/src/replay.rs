//! Tool calls with no model of ours, for a live model: the same checks, approvals, focus guard and
//! Stop as a call of the chosen provider's, on its session's desktop.
use crate::{
    agent::Outcome,
    desktop::Desktop,
    run::{Pace, Tools},
    stream::Batch,
    tools::GROUP,
};
use highdive_core::task::ToolCall;
use serde_json::Value;
use std::io;

pub(crate) async fn replay<D: Desktop>(
    tools: &mut Tools<D>,
    call: ToolCall,
) -> io::Result<Outcome> {
    let settings = highdive_core::request_settings()?;
    tools.set_approvals(settings.approvals);
    tools.set_glide(settings.glide);
    run(tools, call).await
}

pub(crate) async fn run<D: Desktop>(tools: &mut Tools<D>, call: ToolCall) -> io::Result<Outcome> {
    let ToolCall {
        name,
        mut args,
        view,
    } = call;
    tools.begin_call();
    tools.desktop_ready().await?;
    let steps = name == GROUP;
    // The model hears the result when the last input is sent; what that paints is seen later.
    if steps {
        tools.pace = Pace::Unwatched;
    }
    tools.live = name != "script";
    // Input is aimed at what is on screen now. Keys and controls aim at no point, so they need
    // only the window: a screenshot would cost them the latency and prove nothing more.
    if steps && aims(&args) {
        let _ = tools.frame().await;
    } else if steps {
        tools.expect_focused().await?;
    }
    // Positions are the model's, on the picture it got rather than the frame just taken.
    if positioned(&args)
        && let Err(why) = tools.place(view, &mut args).await
    {
        return Ok(Outcome::Done {
            success: false,
            summary: why,
        });
    }
    let args = args.to_string();
    let result = Batch::default().dispatch(tools, "live", &name, &args).await;
    // The request goes on over more calls: ours stays on the screen until the last is done.
    tools.release_pointer().await;
    Ok(tools.outcome().unwrap_or_else(|| Outcome::Done {
        success: result.ok,
        // Its own result went out as it ran.
        summary: if result.ok {
            "Done.".into()
        } else {
            result.text
        },
    }))
}

/// Whether anything in it is aimed at a point.
fn positioned(args: &Value) -> bool {
    match args {
        Value::Object(map) => {
            map.contains_key("x") || map.contains_key("y") || map.values().any(positioned)
        }
        Value::Array(all) => all.iter().any(positioned),
        _ => false,
    }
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
    // One is taken between a live model's calls, which go on using the window handles.
    tools.begin_call();
    tools.desktop_ready().await?;
    tools.name_apps().await;
    tools.frame().await.map_err(io::Error::other)?;
    tools.name_view_controls();
    Ok(())
}

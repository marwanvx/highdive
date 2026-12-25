//! Coverage of the element map over every open window, for `highdive debug elements`.
use crate::capture::filter::{gnome::Shell, x11::toplevels as x11_toplevels};
use crate::elements::{Element, Toplevel, atspi};
use std::{
    io,
    time::{Duration, Instant},
};

/// Windows of the running session: the GNOME extension on Wayland, X11 geometry otherwise.
async fn toplevels() -> io::Result<Vec<Toplevel>> {
    if highdive_core::DesktopSession::current().wayland {
        return Shell::connect().await?.toplevels().await;
    }
    let (conn, screen) = x11rb::connect(None).map_err(io::Error::other)?;
    let root = x11rb::connection::Connection::setup(&conn).roots[screen].root;
    x11_toplevels(&conn, root)
}

/// One open window and what the walker found in it.
pub struct Surveyed {
    pub app: String,
    pub focused: bool,
    pub took: Duration,
    /// Elements and whether the walk finished in its time box, or why there are none.
    pub outcome: Result<(Vec<Element>, bool), String>,
}

/// Walk every open window. Counts and timings only unless the caller prints the elements.
pub async fn survey() -> io::Result<Vec<Surveyed>> {
    let tops = toplevels().await?;
    let bus = atspi::connect().await.map_err(io::Error::other)?;
    let windows = atspi::windows(&bus).await?;
    let mut rows = Vec::new();
    for top in tops {
        let start = Instant::now();
        let outcome = atspi::map(&bus, &windows, &top)
            .await
            .map_err(|e| e.to_string());
        let app = top
            .pid
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .map_or_else(|| "unknown".into(), |name| name.trim().to_owned());
        rows.push(Surveyed {
            app,
            focused: top.focused,
            took: start.elapsed(),
            outcome,
        });
    }
    Ok(rows)
}

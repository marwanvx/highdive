use std::{collections::HashMap, time::Duration};
use tokio::task::JoinSet;
use zbus::{Connection, OwnedObjectPath};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
type Objects = Vec<(String, OwnedObjectPath)>;

// Only a positive AT-SPI match may turn a page key into a selection shortcut.
pub async fn focused() -> bool {
    match highdive_core::budget::retried(Duration::from_millis(35), query).await {
        Some(answer) => matches!(answer, Ok(true)),
        None => {
            highdive_core::capture_stats::unverified("the terminal check");
            false
        }
    }
}

async fn children(bus: &Connection, name: &str) -> zbus::Result<Objects> {
    bus.call_method(Some(name), ROOT, Some(ACCESSIBLE), "GetChildren", &())
        .await?
        .body()
        .deserialize()
}

async fn query() -> zbus::Result<bool> {
    let bus = crate::elements::atspi::connect().await?;
    let mut apps = JoinSet::new();
    for (name, _) in children(&bus, "org.a11y.atspi.Registry").await? {
        let bus = bus.clone();
        apps.spawn(async move { active_terminal(&bus, &name).await });
    }
    while let Some(answer) = apps.join_next().await {
        if let Ok(Ok(Some(found))) = answer {
            return Ok(found);
        }
    }
    Ok(false)
}

async fn active_terminal(bus: &Connection, app: &str) -> zbus::Result<Option<bool>> {
    for (_, window) in children(bus, app).await? {
        let states: Vec<u32> = bus
            .call_method(
                Some(app),
                window.as_str(),
                Some(ACCESSIBLE),
                "GetState",
                &(),
            )
            .await?
            .body()
            .deserialize()?;
        if !active(&states) {
            continue;
        }
        // AT-SPI Collection match masks use 32-bit words. Ask for one focused
        // terminal, without reading window names, text or the widget tree.
        const ALL: i32 = 1;
        const FOCUSED: i32 = 12;
        const TERMINAL: i32 = 60;
        let rule = (
            vec![1i32 << FOCUSED, 0],
            ALL,
            HashMap::<String, String>::new(),
            ALL,
            vec![0, 1i32 << (TERMINAL - 32), 0, 0],
            ALL,
            Vec::<String>::new(),
            ALL,
            false,
        );
        let matches: Objects = bus
            .call_method(
                Some(app),
                window.as_str(),
                Some("org.a11y.atspi.Collection"),
                "GetMatches",
                &(rule, 1u32, 1i32, true),
            )
            .await?
            .body()
            .deserialize()?;
        return Ok(Some(!matches.is_empty()));
    }
    Ok(None)
}

fn active(states: &[u32]) -> bool {
    const ACTIVE: u32 = 1 << 1;
    states.first().is_some_and(|s| s & ACTIVE != 0)
}

#[test]
fn stale_focus_in_an_inactive_window_cannot_enable_shift() {
    assert!(!active(&[]));
    assert!(!active(&[1 << 12, 0]));
    assert!(!active(&[0, 2]));
    assert!(active(&[2, 0]));
}

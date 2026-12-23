//! AT-SPI queries for a window already matched to trusted desktop geometry.
use super::{Rect, Scene, denied, reason};
use crate::elements::{Toplevel, atspi};
use highdive_core::capture_stats::record;
use std::{collections::HashMap, io, time::Duration};
use zbus::{Connection, OwnedObjectPath};

const PASSWORD_TEXT: u32 = 40;
const NOTIFICATION: u32 = 101;
/// A big Chrome page can take ~100 ms to scan for a role it does not contain.
const BUDGET: Duration = Duration::from_millis(400);
const MAX_NODES: usize = 2000;

#[derive(Clone, Copy)]
pub enum Coordinates {
    Screen,
    Window { client_x: i32, client_y: i32 },
}

impl Coordinates {
    fn global(self, (x, y, width, height): (i32, i32, i32, i32)) -> io::Result<Rect> {
        if x == i32::MIN || y == i32::MIN || width <= 0 || height <= 0 {
            return Err(denied("mask_bounds"));
        }
        let (dx, dy) = match self {
            Self::Screen => (0, 0),
            Self::Window { client_x, client_y } => (client_x, client_y),
        };
        Ok(Rect {
            x: x.checked_add(dx).ok_or_else(|| denied("mask_x"))?,
            y: y.checked_add(dy).ok_or_else(|| denied("mask_y"))?,
            width,
            height,
        })
    }
}

/// Masks for the focused window `top`: its visible password fields and notifications.
/// An application that exposes no accessibility tree, a window that cannot be matched or a scan
/// that does not finish (after one longer retry; the next tool result then says "unverified")
/// shows no field we know of, so nothing is masked (counted as `mask_unknown`). A field that is
/// found and cannot be masked blocks the frame.
pub async fn protect(scene: &mut Scene, bus: &Connection, top: &Toplevel) -> io::Result<()> {
    // Another hung application must not hold the frame. The focused one gets the whole budget and a
    // retry, then the scan counts as unfinished.
    let found = match highdive_core::budget::retried(BUDGET, || async {
        atspi::listed(
            bus,
            highdive_core::budget::scaled(atspi::APP_BUDGET),
            top.pid,
        )
        .await
    })
    .await
    {
        Some(Ok((windows, silent))) => {
            let found = atspi::find(&windows, top).map(|(app, path, (client_x, client_y))| {
                (app.to_owned(), path.to_owned(), client_x, client_y)
            });
            // With the focused process unknown, a silent application may be the focused one.
            if found.is_none() && top.pid.is_none() && !silent.is_empty() {
                highdive_core::capture_stats::unverified("the password-field scan");
            }
            found
        }
        // A registry that answers with an error is a dead bus, not an app without a tree: say so,
        // so the caller connects again, and share nothing meanwhile.
        Some(Err(_)) => return Err(denied("mask_bus")),
        None => {
            record("mask_unknown", Duration::ZERO);
            highdive_core::capture_stats::unverified("the password-field scan");
            return Ok(());
        }
    };
    let Some((app, path, client_x, client_y)) = found else {
        record("mask_unknown", Duration::ZERO);
        return Ok(());
    };
    let space = Coordinates::Window { client_x, client_y };
    match add_masks(scene, bus, &app, &path, space).await {
        // GTK4 and Qt have no Collection: walk the tree instead.
        Err(e) if reason(&e) == "mask_collection" => walk(scene, bus, &app, &path, space).await,
        Err(e) if reason(&e) == "mask_timeout" => {
            record("mask_unknown", Duration::ZERO);
            highdive_core::capture_stats::unverified("the password-field scan");
            Ok(())
        }
        other => other,
    }
}

/// Use only with a probed coordinate space. Propagate failures to the snapshot
/// provider so a failed extent lookup never becomes an empty mask.
pub async fn add_masks(
    scene: &mut Scene,
    bus: &Connection,
    app: &str,
    window: &str,
    space: Coordinates,
) -> io::Result<()> {
    // A slow machine or a huge page gets one longer try before the scan counts as unfinished; a
    // repeated scan only adds the same masks again.
    use highdive_core::budget::{ceiling, scaled};
    let first = tokio::time::timeout(scaled(BUDGET), query(scene, bus, app, window, space)).await;
    match first {
        Ok(done) => done,
        Err(_) => tokio::time::timeout(ceiling(BUDGET), query(scene, bus, app, window, space))
            .await
            .map_err(|_| denied("mask_timeout"))?,
    }
}

async fn query(
    scene: &mut Scene,
    bus: &Connection,
    app: &str,
    window: &str,
    space: Coordinates,
) -> io::Result<()> {
    const ALL: i32 = 1;
    const ANY: i32 = 2;
    const LIMIT: i32 = 128;
    let mut roles = vec![0i32; 4];
    for role in [PASSWORD_TEXT, NOTIFICATION] {
        roles[(role / 32) as usize] |= 1 << (role % 32);
    }
    let rule = (
        vec![atspi::SHOWING_AND_VISIBLE as i32, 0],
        ALL,
        HashMap::<String, String>::new(),
        ALL,
        roles,
        ANY,
        Vec::<String>::new(),
        ALL,
        false,
    );
    let matches: Vec<(String, OwnedObjectPath)> = bus
        .call_method(
            Some(app),
            window,
            Some("org.a11y.atspi.Collection"),
            "GetMatches",
            &(rule, 1u32, LIMIT, true),
        )
        .await
        .map_err(|_| denied("mask_collection"))?
        .body()
        .deserialize()
        .map_err(|_| denied("mask_decode"))?;
    if matches.len() >= LIMIT as usize {
        return Err(denied("mask_limit"));
    }
    for (name, path) in matches {
        if name != app {
            return Err(denied("mask_foreign"));
        }
        let role: u32 = bus
            .call_method(
                Some(app),
                path.as_str(),
                Some("org.a11y.atspi.Accessible"),
                "GetRole",
                &(),
            )
            .await
            .map_err(|_| denied("mask_role"))?
            .body()
            .deserialize()
            .map_err(|_| denied("mask_role_decode"))?;
        mask(scene, bus, app, path.as_str(), role, space).await?;
    }
    Ok(())
}

async fn mask(
    scene: &mut Scene,
    bus: &Connection,
    app: &str,
    path: &str,
    role: u32,
    space: Coordinates,
) -> io::Result<()> {
    let coordinates = u32::from(matches!(space, Coordinates::Window { .. }));
    let bounds = bus
        .call_method(
            Some(app),
            path,
            Some("org.a11y.atspi.Component"),
            "GetExtents",
            &(coordinates,),
        )
        .await
        .map_err(|_| denied("mask_extent"))?
        .body()
        .deserialize()
        .map_err(|_| denied("mask_extent_decode"))?;
    let rect = space.global(bounds)?;
    match role {
        PASSWORD_TEXT => scene.passwords.push(rect),
        NOTIFICATION => scene.notifications.push(rect),
        _ => return Err(denied("mask_unexpected")),
    }
    Ok(())
}

/// Level by level from the window, for toolkits without Collection. Hidden subtrees are skipped.
/// Running out of nodes or time ends the walk with what it found: an unfinished walk knows of no
/// further field.
async fn walk(
    scene: &mut Scene,
    bus: &Connection,
    app: &str,
    window: &str,
    space: Coordinates,
) -> io::Result<()> {
    let deadline = tokio::time::Instant::now() + highdive_core::budget::scaled(BUDGET);
    let (mut level, mut seen, mut missed) = (vec![window.to_owned()], 0, false);
    while !level.is_empty() {
        seen += level.len();
        let step = futures_util::future::join_all(level.iter().map(|p| atspi::node(bus, app, p)));
        let Ok(nodes) = tokio::time::timeout_at(deadline, step).await else {
            record("mask_unknown", Duration::ZERO);
            highdive_core::capture_stats::unverified("the password-field scan");
            return Ok(());
        };
        let mut next = vec![];
        for (path, node) in level.into_iter().zip(nodes) {
            let node = match node {
                Ok(node) => node,
                Err(e) => {
                    missed |= !gone(e);
                    continue;
                }
            };
            if !node.shown {
                continue;
            }
            if matches!(node.role, PASSWORD_TEXT | NOTIFICATION) {
                mask(scene, bus, app, &path, node.role, space).await?;
            }
            next.extend(node.children);
        }
        if seen + next.len() > MAX_NODES {
            record("mask_unknown", Duration::ZERO);
            highdive_core::capture_stats::unverified("the password-field scan");
            return Ok(());
        }
        level = next;
    }
    if missed {
        record("mask_unknown", Duration::ZERO);
        highdive_core::capture_stats::unverified("part of the password-field scan");
    }
    Ok(())
}

/// The object left the tree since its parent named it, so it shows nothing. GLib says UnknownMethod.
fn gone(e: zbus::Error) -> bool {
    use zbus::fdo::Error::{UnknownMethod, UnknownObject};
    matches!(atspi::fdo(e), UnknownObject(_) | UnknownMethod(_))
}

#[test]
fn client_origin_applies_once_and_invalid_extents_block_sharing() {
    let local = Coordinates::Window {
        client_x: -400,
        client_y: 100,
    };
    let rect = local.global((10, 20, 30, 40)).unwrap();
    assert_eq!(
        rect,
        Coordinates::Screen.global((-390, 120, 30, 40)).unwrap()
    );
    assert!(local.global((i32::MIN, 0, 2, 2)).is_err());
    assert!(local.global((1, i32::MAX, 2, 2)).is_err());
    assert!(local.global((0, 0, 0, 1)).is_err());
}

#[cfg(test)]
mod fake_bus {
    use super::*;
    use std::os::unix::net::UnixStream;
    use zbus::{connection::Builder, interface};

    const APP: &str = ":1.7";
    const WINDOW: &str = "/win";

    struct Window(Vec<&'static str>, &'static str);
    #[interface(name = "org.a11y.atspi.Collection")]
    impl Window {
        #[allow(clippy::type_complexity)]
        fn get_matches(
            &self,
            _rule: (
                Vec<i32>,
                i32,
                HashMap<String, String>,
                i32,
                Vec<i32>,
                i32,
                Vec<String>,
                i32,
                bool,
            ),
            _sort: u32,
            _count: i32,
            _traverse: bool,
        ) -> Vec<(String, OwnedObjectPath)> {
            self.0
                .iter()
                .map(|p| (self.1.to_owned(), OwnedObjectPath::try_from(*p).unwrap()))
                .collect()
        }
    }

    struct Field(u32);
    #[interface(name = "org.a11y.atspi.Accessible")]
    impl Field {
        fn get_role(&self) -> u32 {
            self.0
        }
    }
    struct Extents((i32, i32, i32, i32));
    #[interface(name = "org.a11y.atspi.Component")]
    impl Extents {
        fn get_extents(&self, _coordinates: u32) -> (i32, i32, i32, i32) {
            self.0
        }
    }

    type Extent = (i32, i32, i32, i32);

    async fn bus(
        matches: Vec<&'static str>,
        sender: &'static str,
        fields: &[(&'static str, u32, Extent)],
    ) -> Connection {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(WINDOW, Window(matches, sender));
        let mut server = server;
        for &(path, role, extents) in fields {
            server = server
                .serve_at(path, Field(role))
                .serve_at(path, Extents(extents));
        }
        let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        std::mem::forget(server.unwrap());
        client.unwrap()
    }

    fn empty() -> Scene {
        use super::super::{Rotation, Transform};
        let r = Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        };
        Scene {
            generation: 1,
            window: 1,
            transform: Transform {
                logical: r,
                rotation: Rotation::Upright,
            },
            focused: r,
            overlays: vec![],
            notifications: vec![],
            passwords: vec![],
            marks: vec![],
            occluders: vec![],
        }
    }

    const WIN: Coordinates = Coordinates::Window {
        client_x: 100,
        client_y: 50,
    };

    #[tokio::test]
    async fn a_bus_whose_registry_does_not_answer_blocks_the_frame() {
        let r = Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        };
        let top = Toplevel {
            pid: Some(1),
            frame: r,
            client: r,
            focused: true,
        };
        let dead = bus(vec![], APP, &[]).await;
        let err = protect(&mut empty(), &dead, &top).await.unwrap_err();
        assert_eq!(reason(&err), "mask_bus");
    }

    /// A registry whose one application never lists its windows.
    struct Silent;
    #[interface(name = "org.a11y.atspi.Accessible")]
    impl Silent {
        async fn get_children(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> Vec<(String, OwnedObjectPath)> {
            if header.destination().is_some_and(|d| d.as_str() == APP) {
                std::future::pending::<()>().await;
            }
            let root = OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root").unwrap();
            vec![(APP.to_owned(), root)]
        }
    }

    struct Daemon;
    #[interface(name = "org.freedesktop.DBus")]
    impl Daemon {
        #[zbus(name = "GetConnectionUnixProcessID")]
        fn pid(&self, _name: &str) -> u32 {
            1
        }
    }

    #[tokio::test]
    async fn a_hung_focused_application_leaves_the_scan_unverified() {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at("/org/a11y/atspi/accessible/root", Silent)
            .serve_at("/org/freedesktop/DBus", Daemon);
        let (_server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        let r = Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        };
        let top = Toplevel {
            pid: Some(1),
            frame: r,
            client: r,
            focused: true,
        };
        highdive_core::capture_stats::take_unverified();
        protect(&mut empty(), &client.unwrap(), &top).await.unwrap();
        assert!(highdive_core::capture_stats::take_unverified().is_some());
    }

    #[tokio::test]
    async fn password_and_notification_extents_become_masks() {
        let bus = bus(
            vec!["/pw", "/note"],
            APP,
            &[
                ("/pw", PASSWORD_TEXT, (5, 6, 7, 8)),
                ("/note", NOTIFICATION, (0, 0, 3, 3)),
            ],
        )
        .await;
        let mut scene = empty();
        add_masks(&mut scene, &bus, APP, WINDOW, WIN).await.unwrap();
        assert_eq!(
            scene.passwords,
            [Rect {
                x: 105,
                y: 56,
                width: 7,
                height: 8
            }]
        );
        assert_eq!(
            scene.notifications,
            [Rect {
                x: 100,
                y: 50,
                width: 3,
                height: 3
            }]
        );
    }

    /// A toolkit with no Collection: the window has one child that is a password field.
    struct Node(u32, Vec<&'static str>);
    #[interface(name = "org.a11y.atspi.Accessible")]
    impl Node {
        fn get_role(&self) -> u32 {
            self.0
        }
        fn get_state(&self) -> Vec<u32> {
            vec![atspi::SHOWING_AND_VISIBLE, 0]
        }
        fn get_children(&self) -> Vec<(String, OwnedObjectPath)> {
            self.1
                .iter()
                .map(|p| (APP.to_owned(), OwnedObjectPath::try_from(*p).unwrap()))
                .collect()
        }
    }

    async fn tree(extents: Extent) -> Connection {
        tree_of(vec!["/pw"], extents).await
    }

    async fn tree_of(children: Vec<&'static str>, extents: Extent) -> Connection {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(WINDOW, Node(23, children))
            .serve_at("/pw", Node(PASSWORD_TEXT, vec![]))
            .serve_at("/pw", Extents(extents))
            .serve_at("/mute", Extents(extents));
        let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        std::mem::forget(server.unwrap());
        client.unwrap()
    }

    #[tokio::test]
    async fn without_collection_the_tree_is_walked_and_a_found_field_must_be_maskable() {
        let mut scene = empty();
        let bus = tree((5, 6, 7, 8)).await;
        assert_eq!(
            add_masks(&mut scene, &bus, APP, WINDOW, WIN)
                .await
                .map_err(|e| reason(&e)),
            Err("mask_collection")
        );
        walk(&mut scene, &bus, APP, WINDOW, WIN).await.unwrap();
        assert_eq!(scene.passwords.len(), 1);
        // More nodes than the walk reads: the frame goes on, and says the scan is unfinished.
        highdive_core::capture_stats::take_unverified();
        let huge = tree_of(vec!["/pw"; MAX_NODES + 1], (5, 6, 7, 8)).await;
        walk(&mut empty(), &huge, APP, WINDOW, WIN).await.unwrap();
        assert!(highdive_core::capture_stats::take_unverified().is_some());
        // So does a part that is there but does not answer; one that left the tree is nothing missed.
        let partly = tree_of(vec!["/mute"], (5, 6, 7, 8)).await;
        walk(&mut empty(), &partly, APP, WINDOW, WIN).await.unwrap();
        assert!(highdive_core::capture_stats::take_unverified().is_some());
        let left = tree_of(vec!["/gone"], (5, 6, 7, 8)).await;
        walk(&mut empty(), &left, APP, WINDOW, WIN).await.unwrap();
        assert!(highdive_core::capture_stats::take_unverified().is_none());
        // The field is found but its extent is unusable: the frame is refused, not shared unmasked.
        let mut scene = empty();
        let bus = tree((i32::MIN, 0, 1, 1)).await;
        let err = walk(&mut scene, &bus, APP, WINDOW, WIN).await.unwrap_err();
        assert_eq!(reason(&err), "mask_bounds");
    }

    #[tokio::test]
    async fn sentinel_password_pixels_never_reach_the_model_frame() {
        use super::super::ModelFrame;
        use crate::capture::Frame;
        let bus = bus(vec!["/pw"], APP, &[("/pw", PASSWORD_TEXT, (2, 2, 4, 3))]).await;
        let mut scene = empty();
        scene.focused = Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        };
        add_masks(
            &mut scene,
            &bus,
            APP,
            WINDOW,
            Coordinates::Window {
                client_x: 0,
                client_y: 0,
            },
        )
        .await
        .unwrap();
        let raw = Frame {
            width: 10,
            height: 10,
            pixels: [0xAB, 0xAB, 0xAB, 255].repeat(100).into(),
            timestamp: std::time::Duration::ZERO,
        };
        let ModelFrame { bgr, .. } = scene.filter(&raw).unwrap();
        let masked = |x: usize, y: usize| (2..6).contains(&x) && (2..5).contains(&y);
        for y in 0..10 {
            for x in 0..10 {
                let px = &bgr[(y * 10 + x) * 3..][..3];
                assert_eq!(px == [0xAB; 3], !masked(x, y), "pixel {x},{y}");
            }
        }
    }

    #[tokio::test]
    async fn unreadable_foreign_or_unbounded_results_block_sharing() {
        let bad = [
            // Extent lookup fails: the object was never registered.
            bus(vec!["/gone"], APP, &[]).await,
            // A result from another app is untrusted.
            bus(
                vec!["/pw"],
                ":1.99",
                &[("/pw", PASSWORD_TEXT, (0, 0, 1, 1))],
            )
            .await,
            // A role we did not ask for.
            bus(vec!["/pw"], APP, &[("/pw", 1, (0, 0, 1, 1))]).await,
            // Off-screen or empty extents.
            bus(
                vec!["/pw"],
                APP,
                &[("/pw", PASSWORD_TEXT, (i32::MIN, 0, 1, 1))],
            )
            .await,
            // The match limit may have hidden more fields.
            bus(
                vec!["/pw"; 128],
                APP,
                &[("/pw", PASSWORD_TEXT, (0, 0, 1, 1))],
            )
            .await,
        ];
        for bus in bad {
            let mut scene = empty();
            assert!(add_masks(&mut scene, &bus, APP, WINDOW, WIN).await.is_err());
        }
    }
}

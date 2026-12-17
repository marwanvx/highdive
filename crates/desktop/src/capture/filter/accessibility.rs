//! AT-SPI queries for a window already matched to trusted desktop geometry.
use super::{Rect, Scene, uncertain};
use std::{collections::HashMap, io};
use zbus::{Connection, OwnedObjectPath};

const PASSWORD_TEXT: u32 = 40;
const NOTIFICATION: u32 = 101;

#[derive(Clone, Copy)]
pub enum Coordinates {
    Screen,
    Window { client_x: i32, client_y: i32 },
}

impl Coordinates {
    fn global(self, (x, y, width, height): (i32, i32, i32, i32)) -> io::Result<Rect> {
        if x == i32::MIN || y == i32::MIN || width <= 0 || height <= 0 {
            return Err(uncertain());
        }
        let (dx, dy) = match self {
            Self::Screen => (0, 0),
            Self::Window { client_x, client_y } => (client_x, client_y),
        };
        Ok(Rect {
            x: x.checked_add(dx).ok_or_else(uncertain)?,
            y: y.checked_add(dy).ok_or_else(uncertain)?,
            width,
            height,
        })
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
    tokio::time::timeout(super::super::MAX_AGE, query(scene, bus, app, window, space))
        .await
        .map_err(|_| uncertain())?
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
        vec![crate::elements::atspi::SHOWING_AND_VISIBLE as i32, 0],
        ALL,
        HashMap::<String, String>::new(),
        ALL,
        roles,
        ANY,
        Vec::<String>::new(),
        ALL,
        false,
    );
    let matches: Vec<(String, OwnedObjectPath)> = match bus
        .call_method(
            Some(app),
            window,
            Some("org.a11y.atspi.Collection"),
            "GetMatches",
            &(rule, 1u32, LIMIT, true),
        )
        .await
    {
        Ok(reply) => reply.body().deserialize().map_err(|_| uncertain())?,
        Err(zbus::Error::FDO(e))
            if matches!(
                *e,
                zbus::fdo::Error::UnknownMethod(_) | zbus::fdo::Error::UnknownInterface(_)
            ) =>
        {
            crate::elements::atspi::mask_paths(bus, app, window, &[PASSWORD_TEXT, NOTIFICATION])
                .await?
        }
        Err(_) => return Err(uncertain()),
    };
    if matches.len() >= LIMIT as usize {
        return Err(uncertain());
    }
    for (name, path) in matches {
        if name != app {
            return Err(uncertain());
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
            .map_err(|_| uncertain())?
            .body()
            .deserialize()
            .map_err(|_| uncertain())?;
        let coordinates = u32::from(matches!(space, Coordinates::Window { .. }));
        let bounds = bus
            .call_method(
                Some(app),
                path.as_str(),
                Some("org.a11y.atspi.Component"),
                "GetExtents",
                &(coordinates,),
            )
            .await
            .map_err(|_| uncertain())?
            .body()
            .deserialize()
            .map_err(|_| uncertain())?;
        let rect = space.global(bounds)?;
        match role {
            PASSWORD_TEXT => scene.passwords.push(rect),
            NOTIFICATION => scene.notifications.push(rect),
            _ => return Err(uncertain()),
        }
    }
    Ok(())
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

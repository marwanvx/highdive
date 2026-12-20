//! GNOME Files exports each delegated chooser at the original portal request path.
//! Neither window titles nor switcher order identify the requesting application.
use super::{BRIDGE_BUDGET, Shell, Window};
use tokio::time::timeout;

const FILES: &str = "org.gnome.Nautilus";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const ROOT: &str = "/org/freedesktop/portal/desktop/request";
const DBUS: &str = "org.freedesktop.DBus";

// Accept only the unambiguous GDBus representation. Unknown formats fail closed.
fn only_child(xml: &str) -> Option<&str> {
    let mut nodes = xml
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("<node "));
    let child = nodes
        .next()?
        .strip_prefix("<node name=\"")?
        .strip_suffix("\"/>")?;
    (!child.is_empty()
        && child
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && nodes.next().is_none())
    .then_some(child)
}

fn matches_windows(rows: &[Window], parent: u64, dialog: u64, requester: u32, files: u32) -> bool {
    // Meta.WindowType.NORMAL and MODAL_DIALOG. A second possible parent or
    // chooser (including a nested confirmation) makes the relationship ambiguous.
    let mut parents = rows.iter().filter(|w| w.1 == requester && w.8 == 0);
    let mut modals = rows.iter().filter(|w| w.1 == files && matches!(w.8, 3 | 4));
    requester != files
        && requester != 0
        && files != 0
        && parents.next().is_some_and(|w| w.0 == parent)
        && parents.next().is_none()
        && modals
            .next()
            .is_some_and(|w| w.0 == dialog && w.6 && w.8 == 4)
        && modals.next().is_none()
}

impl Shell {
    async fn pid(&self, name: &str) -> Option<u32> {
        self.0
            .call_method(
                Some(DBUS),
                "/org/freedesktop/DBus",
                Some(DBUS),
                "GetConnectionUnixProcessID",
                &(name,),
            )
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()
    }

    async fn introspect(&self, service: &str, path: &str) -> Option<String> {
        self.0
            .call_method(
                Some(service),
                path,
                Some("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &(),
            )
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()
    }

    /// Don't adopt a pre-existing, possibly hidden chooser. A cold Files
    /// process has no requests. Query the bus first to avoid launching it.
    pub async fn chooser_ready(&self, parent: u64) -> bool {
        timeout(BRIDGE_BUDGET, async {
            let windows = self.windows().await.ok()?;
            let app = &windows.iter().find(|w| w.id == parent)?.app;
            if app.is_empty() || windows.iter().any(|w| w.id != parent && w.app == *app) {
                return None;
            }
            let running: bool = self
                .0
                .call_method(
                    Some(DBUS),
                    "/org/freedesktop/DBus",
                    Some(DBUS),
                    "NameHasOwner",
                    &(FILES,),
                )
                .await
                .ok()?
                .body()
                .deserialize()
                .ok()?;
            if running && self.introspect(FILES, ROOT).await?.contains("<node ") {
                return None;
            }
            Some(())
        })
        .await
        .is_ok_and(|r| r.is_some())
    }

    /// Require one live request in Files and the matching public portal object.
    /// Keep opaque handles local and never include them in errors or tool results.
    pub async fn owns_chooser(&self, parent: u64, dialog: u64) -> bool {
        timeout(BRIDGE_BUDGET, async {
            let files = self.pid(FILES).await?;
            let root = self.introspect(FILES, ROOT).await?;
            let sender = only_child(&root)?;
            let requester = self.pid(&format!(":{}", sender.replace('_', "."))).await?;
            let requests = self.introspect(FILES, &format!("{ROOT}/{sender}")).await?;
            let path = format!("{ROOT}/{sender}/{}", only_child(&requests)?);
            if !self
                .introspect(PORTAL, &path)
                .await?
                .contains("<interface name=\"org.freedesktop.portal.Request\">")
                || !self
                    .introspect(FILES, &path)
                    .await?
                    .contains("<interface name=\"org.freedesktop.impl.portal.Request\">")
            {
                return None;
            }
            let rows = self.reply().await.ok()?.4;
            matches_windows(&rows, parent, dialog, requester, files).then_some(())
        })
        .await
        .is_ok_and(|r| r.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_or_malformed_requests_do_not_identify_a_dialog() {
        assert_eq!(
            only_child("<node>\n  <node name=\"1_22\"/>\n</node>"),
            Some("1_22")
        );
        assert_eq!(
            only_child("<node name=\"one\"/>\n<node name=\"two\"/>"),
            None
        );
        assert_eq!(only_child("<node name=\"a/b\"/>"), None);
    }
    #[test]
    fn requires_both_processes_and_one_focused_modal() {
        let r = (0, 0, 20, 20);
        let parent = (1, 10, r, r, r, 0, false, 255, 0);
        let dialog = (2, 20, r, r, r, 0, true, 255, 4);
        assert!(matches_windows(&[parent, dialog], 1, 2, 10, 20));
        assert!(!matches_windows(&[parent, dialog], 1, 2, 11, 20));
        assert!(!matches_windows(&[parent, dialog], 1, 2, 10, 21));
        assert!(!matches_windows(&[parent, dialog, parent], 1, 2, 10, 20));
        assert!(!matches_windows(&[parent, dialog, dialog], 1, 2, 10, 20));
    }
}

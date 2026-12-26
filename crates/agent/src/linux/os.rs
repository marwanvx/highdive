//! The system and desktop by their own names: `os-release` and `XDG_CURRENT_DESKTOP`.

pub(crate) fn name() -> String {
    // The second is the standard place when the first is missing.
    let release = ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    read(&release, &desktop)
}

fn read(release: &str, desktop: &str) -> String {
    let get = |key| {
        let value = release
            .lines()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))?
            .trim_matches(['"', '\'']);
        (!value.is_empty()).then_some(value)
    };
    let mut name = get("NAME").unwrap_or("Linux").to_owned();
    if let Some(version) = get("VERSION_ID") {
        name = format!("{name} {version}");
    }
    // A distribution may put its own name first, as in `ubuntu:GNOME`.
    let desktop = desktop
        .split(':')
        .find(|d| !d.is_empty() && !get("ID").is_some_and(|id| d.eq_ignore_ascii_case(id)));
    if let Some(desktop) = desktop {
        name = format!("{name}, {}", desktop.strip_prefix("X-").unwrap_or(desktop));
    }
    name
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn the_system_and_desktop_are_named_and_unknown_parts_left_out() {
        let ubuntu =
            "PRETTY_NAME=\"Ubuntu 26.04 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"26.04\"\nID=ubuntu\n";
        assert_eq!(read(ubuntu, "ubuntu:GNOME"), "Ubuntu 26.04, GNOME");
        assert_eq!(read("NAME='Arch Linux'\nID=arch", "KDE"), "Arch Linux, KDE");
        assert_eq!(
            read(
                "NAME=\"Linux Mint\"\nVERSION_ID=22\nID=linuxmint",
                "X-Cinnamon"
            ),
            "Linux Mint 22, Cinnamon"
        );
        assert_eq!(read("", ""), "Linux");
    }
}

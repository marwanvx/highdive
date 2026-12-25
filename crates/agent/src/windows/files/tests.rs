use super::*;
use std::os::windows::fs::OpenOptionsExt as _;

/// Under the user's profile: the usual temporary folder is inside AppData, which is hidden, and on
/// the system disk, which has short names.
fn folder() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("hd-files-")
        .tempdir_in(std::env::home_dir().unwrap())
        .unwrap()
}

#[test]
fn nothing_is_overwritten_by_a_move_or_a_late_file() {
    let dir = folder();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    assert!(rename(&a, &b, false).is_err());
    assert_eq!(fs::read_to_string(&a).unwrap(), "a");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b");
    let temp = temp_in(dir.path()).unwrap();
    assert!(commit(temp, &b, false).is_err());
    assert_eq!(fs::read_to_string(&b).unwrap(), "b");
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        2,
        "a temporary file is left"
    );
    rename(&a, &b, true).unwrap();
    assert_eq!(fs::read_to_string(&b).unwrap(), "a");
}

#[test]
fn replacing_keeps_what_the_file_had_and_a_copy_keeps_where_it_came_from() {
    let dir = folder();
    let (file, copy) = (dir.path().join("file"), dir.path().join("copy"));
    fs::write(&file, "old").unwrap();
    let mark = |path: &Path| PathBuf::from(format!("{}:Zone.Identifier", path.display()));
    fs::write(mark(&file), "[ZoneTransfer]\r\nZoneId=3").unwrap();
    let temp = temp_in(dir.path()).unwrap();
    fs::write(temp.path(), "new").unwrap();
    commit(temp, &file, true).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    assert!(
        fs::read_to_string(mark(&file))
            .unwrap()
            .contains("ZoneId=3")
    );
    let mut temp = temp_in(dir.path()).unwrap();
    copy_into(&file, &mut temp).unwrap();
    commit(temp, &copy, false).unwrap();
    assert!(
        fs::read_to_string(mark(&copy))
            .unwrap()
            .contains("ZoneId=3")
    );
}

#[test]
fn what_the_recycle_bin_takes_can_be_got_back() {
    let dir = folder();
    let path = dir.path().join("Zoë خلدون.txt");
    let words = format!("recover me {}", dir.path().display());
    fs::write(&path, &words).unwrap();
    super::super::trash::trash(&path).unwrap();
    assert!(!path.exists());
    // The bin keeps the content as $R... and where it was as $I..., under the user's own folder.
    let root = path.ancestors().last().unwrap().join("$Recycle.Bin");
    let kept: Vec<PathBuf> = fs::read_dir(root)
        .unwrap()
        .filter_map(|user| fs::read_dir(user.ok()?.path()).ok())
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|p| fs::read_to_string(p).is_ok_and(|content| content == words))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    let name = kept[0].file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("$R"), "{name}");
    fs::remove_file(&kept[0]).unwrap();
    fs::remove_file(kept[0].with_file_name(name.replacen("$R", "$I", 1))).unwrap();
}

#[test]
fn a_file_another_program_holds_is_left_and_says_so() {
    let dir = folder();
    let path = dir.path().join("held");
    fs::write(&path, "x").unwrap();
    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let why = super::super::trash::trash(&path).unwrap_err();
    assert!(why.contains("Recycle Bin"), "{why}");
    assert!(path.exists());
}

#[test]
fn paths_longer_than_the_old_limit_work() {
    let dir = folder();
    let deep = dir.path().join("d".repeat(120)).join("e".repeat(120));
    fs::create_dir_all(&deep).unwrap();
    let (a, b) = (deep.join("a"), deep.join("b"));
    fs::write(&a, "x").unwrap();
    assert_eq!(resolve(&a).unwrap().file_name(), a.file_name());
    rename(&a, &b, false).unwrap();
    let temp = temp_in(&deep).unwrap();
    commit(temp, &b, true).unwrap();
    assert_eq!(fs::read_to_string(&b).unwrap(), "");
}

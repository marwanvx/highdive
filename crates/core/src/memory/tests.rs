use super::*;

fn store() -> (tempfile::TempDir, Store) {
    let home = tempfile::tempdir().unwrap();
    let store = Store::at(home.path().join("highdive/memory.json"));
    (home, store)
}

#[test]
fn any_language_is_kept_replaced_and_deleted_one_at_a_time_or_all() {
    let (_home, store) = store();
    assert_eq!(store.list().unwrap(), []);
    let texts = [
        "أفضّل الوضع الداكن",
        "家の住所は東京です",
        "Zoë likes 🚲 rides",
    ];
    for text in texts {
        store.add(text).unwrap();
    }
    assert_eq!(store.add(texts[0]).unwrap().id, 1, "the same text again");
    let kept: Vec<_> = store.list().unwrap().into_iter().map(|m| m.text).collect();
    assert_eq!(kept, texts);
    assert_eq!(
        store.replace(2, "  moved\nto Osaka ").unwrap().text,
        "moved to Osaka"
    );
    store.remove(3).unwrap();
    assert!(store.remove(3).is_err() && store.replace(3, "x").is_err());
    assert_eq!(
        store.add("new").unwrap().id,
        4,
        "an id is never given twice"
    );
    store.clear().unwrap();
    assert_eq!(store.list().unwrap(), []);
    assert!(!store.path().exists());
    store.clear().unwrap();
}

#[test]
fn length_and_count_are_bounded() {
    let (_home, store) = store();
    assert!(store.add("  \n ").is_err());
    assert!(store.add(&"é".repeat(MAX_CHARS)).is_ok());
    assert!(store.add(&"é".repeat(MAX_CHARS + 1)).is_err());
    for n in 1..MAX_ENTRIES {
        store.add(&format!("fact {n}")).unwrap();
    }
    assert!(
        store
            .add("one too many")
            .unwrap_err()
            .to_string()
            .contains("full")
    );
    assert_eq!(store.list().unwrap().len(), MAX_ENTRIES);
}

#[test]
fn keys_and_long_numbers_are_refused_and_ordinary_facts_are_not() {
    for secret in [
        "my card is 4111 1111 1111 1111",
        "IBAN DE89-3704-0044-0532-0130-00",
        "SSN 078-05-1120",
        "رقم الهوية ١٢٣٤٥٦٧٨٩",
        "use sk-proj-Ab3dEf6hIj9kLm2nOp5q",
        "the token is ghp_16C7e42F292c6912E7710c838347Ae178B4a",
    ] {
        assert!(check(secret).is_err(), "{secret}");
    }
    for fine in [
        "my birthday is 2001-04-23",
        "I work in room 4512, floor 3",
        "reports go to ~/Documents/reports-2026/final",
        "prefers internationalization examples",
    ] {
        assert!(check(fine).is_ok(), "{fine}");
    }
}

#[test]
fn a_damaged_file_is_reported_left_alone_and_removed_only_by_clear() {
    let (_home, store) = store();
    store.add("kept").unwrap();
    for broken in [
        "{\"last\": 1, \"memories\": [{\"id\": \"hunter2\"",
        "",
        "{\"last\":0,\"memories\":[{\"id\":7,\"text\":\"a\",\"saved\":0}]}",
    ] {
        fs::write(store.path(), broken).unwrap();
        for error in [
            store.list().unwrap_err(),
            store.add("x").unwrap_err(),
            store.remove(1).unwrap_err(),
        ] {
            let error = error.to_string();
            assert!(
                error.contains("damaged") && !error.contains("hunter2"),
                "{error}"
            );
        }
        assert_eq!(fs::read_to_string(store.path()).unwrap(), broken);
    }
    store.clear().unwrap();
    assert_eq!(store.list().unwrap(), []);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_file_and_its_new_folder() {
    use std::os::unix::fs::PermissionsExt;
    let (_home, store) = store();
    store.add("private").unwrap();
    store.replace(1, "still private").unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(store.path()), 0o600);
    assert_eq!(mode(store.path().parent().unwrap()), 0o700);
}

#[test]
fn concurrent_writers_lose_nothing() {
    let (_home, store) = store();
    std::thread::scope(|scope| {
        for writer in 0..4 {
            let store = &store;
            scope.spawn(move || {
                for n in 0..8 {
                    loop {
                        match store.add(&format!("writer {writer} fact {n}")) {
                            Ok(_) => break,
                            Err(e) => assert_eq!(e.kind(), io::ErrorKind::WouldBlock, "{e}"),
                        }
                    }
                }
            });
        }
    });
    let saved = store.list().unwrap();
    assert_eq!(saved.len(), 32);
    let ids: std::collections::HashSet<_> = saved.iter().map(|m| m.id).collect();
    assert_eq!(ids.len(), 32);
}

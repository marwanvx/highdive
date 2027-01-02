use super::*;

#[test]
fn every_row_is_usable_and_each_id_appears_once() {
    let mut ids: Vec<_> = PROVIDERS.iter().map(|p| p.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), PROVIDERS.len());
    for p in PROVIDERS.iter() {
        assert!(!p.name.is_empty() && !p.about.is_empty(), "{}", p.id);
        assert_eq!(p.env_key.is_empty(), p.program().is_some(), "{}", p.id);
        assert!(
            p.address.is_empty() || origin(p.address).is_some(),
            "{}",
            p.id
        );
        assert_eq!(mark(p.icon).is_null(), p.icon.is_empty(), "{}", p.id);
        // Nothing but the one path the settings page draws.
        assert!(p.icon.matches('<').count() <= 3, "{}", p.id);
    }
}

#[test]
fn the_shipped_list_reads_whole_and_every_address_is_safe_for_a_key() {
    let lines = LIST.lines().filter(|l| !l.starts_with('#'));
    let (providers, rows): (Vec<_>, Vec<_>) = lines.partition(|l| l.starts_with('@'));
    let mut read = 0;
    for line in &providers {
        let id = line[1..].split('\t').next().unwrap();
        let models = models(id);
        assert!(models.iter().any(|m| m.sees && m.calls), "{id}");
        assert!(PROVIDERS.iter().any(|p| p.list == id), "{id}");
        for (_, address) in models.iter().filter_map(|m| m.at) {
            assert!(
                origin(address).unwrap().starts_with("https://"),
                "{address}"
            );
        }
        read += models.len();
    }
    assert_eq!(read, rows.len());
    for p in PROVIDERS.iter().filter(|p| !p.address.is_empty()) {
        assert!(
            origin(p.address).unwrap().starts_with("https://"),
            "{}",
            p.id
        );
        assert!(p.key_page.starts_with("https://"), "{}", p.id);
        // A maker of a live model only lists no models: `models.tsv` is for turn-based ones.
        assert!(p.list.is_empty() || !models(p.list).is_empty(), "{}", p.id);
        assert!(p.model.is_empty() || p.known(p.model).is_some(), "{}", p.id);
    }
}

#[test]
fn an_origin_is_only_an_address_a_key_may_go_to() {
    let at_host = |url| origin(url).unwrap_or_default();
    assert_eq!(
        at_host("HTTPS://API.Example.com:443/v1/"),
        "https://api.example.com"
    );
    assert_eq!(
        at_host("https://api.example.com/other?q=1"),
        "https://api.example.com"
    );
    assert_eq!(
        at_host("https://api.example.com:8443/v1"),
        "https://api.example.com:8443"
    );
    assert_eq!(
        at_host("http://localhost:11434/v1"),
        "http://localhost:11434"
    );
    for refused in [
        "",
        "api.example.com",
        "http://api.example.com/v1",
        "ftp://api.example.com",
        "https://",
        "https://api.example.com@evil.example/v1",
        "http://localhost@evil.example",
        "https://api.example.com\\@evil.example",
        "https://api.example.com /v1",
    ] {
        assert_eq!(origin(refused), None, "{refused}");
    }
    assert_eq!(
        at("https://api.deepseek.com/v1").map(|p| p.id),
        Some("deepseek")
    );
    assert_eq!(at("https://api.deepseek.com.evil.example/v1"), None);
    assert_eq!(at("http://localhost:11434/v1"), None);
}

#[test]
fn a_saved_key_is_for_its_server_only() {
    let here = Some("https://one.example");
    let there = Some("https://two.example");
    let stored = stored_key("sk-1", here);
    assert_eq!(key_for(&stored, here), (Some("sk-1"), false));
    assert_eq!(key_for(&stored, there), (None, false));
    assert_eq!(
        key_for(&stored, None),
        (None, false),
        "not for a listed provider either"
    );
    // A key an older release saved stays usable, for the server configured when it is first read.
    assert_eq!(key_for("sk-old", here), (Some("sk-old"), true));
    assert_eq!(key_for("sk-named", None), (Some("sk-named"), false));
    assert_eq!(stored_key("sk-named", None), "sk-named");
}

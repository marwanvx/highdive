use super::*;

const LUNA: fn() -> Billing = || Billing::Paid {
    provider: "openai".into(),
    model: "gpt-6-luna".into(),
};

fn million_in() -> Tokens {
    Tokens {
        input: 1_000_000,
        ..Tokens::default()
    }
}

#[test]
fn cost_is_exact_in_every_token_kind() {
    let mut m = Meter::open(None, 1_000, 1).unwrap();
    // gpt-6-luna: $0.10 in, $0.01 cached, $0.50 out per million tokens.
    let used = Tokens {
        input: 1_000_000,
        cached_input: 2_000_000,
        output: 1_000_000,
        ..Tokens::default()
    };
    m.record(&LUNA(), used, 1).unwrap();
    assert_eq!(m.today().nano_usd, 100_000_000 + 20_000_000 + 500_000_000);
    assert_eq!(usd(m.today().nano_usd), "$0.62");
    assert_eq!(m.today().paid_requests, 1);
}

#[test]
fn a_cache_write_costs_a_quarter_more_than_input() {
    let used = Tokens {
        cache_written: 1_000_000,
        ..Tokens::default()
    };
    // Sonnet 5.5 is $2 in, so $2.50 written; an unlisted model takes the highest rate ($10).
    for (model, cost) in [
        ("claude-sonnet-5-5", 2_500_000_000),
        ("claude-new", 12_500_000_000),
    ] {
        let billing = Billing::Paid {
            provider: "anthropic".into(),
            model: model.into(),
        };
        let mut m = Meter::open(None, 1_000, 1).unwrap();
        m.record(&billing, used, 1).unwrap();
        assert_eq!(m.today().nano_usd, cost, "{model}");
    }
}

#[test]
fn requests_stop_at_the_cap_and_the_next_day_starts_empty() {
    // 25 cents; each million input tokens on luna is 10 cents.
    let mut m = Meter::open(None, 25, 7).unwrap();
    for _ in 0..3 {
        m.admit(&LUNA(), 7).unwrap();
        m.record(&LUNA(), million_in(), 7).unwrap();
    }
    let refused = m.admit(&LUNA(), 7).unwrap_err();
    assert_eq!(
        refused,
        Refusal::CapReached {
            spent: 300_000_000,
            cap_cents: 25,
            estimate: false,
        }
    );
    let text = refused.to_string();
    assert!(
        text.contains("$0.30 of $0.25") && text.contains("reflexes still work"),
        "{text}"
    );
    m.admit(&LUNA(), 8).unwrap();
    assert_eq!(m.today().nano_usd, 0);
}

#[test]
fn a_cap_of_zero_allows_no_paid_request_but_the_plan_still_counts() {
    let mut m = Meter::open(None, 0, 1).unwrap();
    assert!(matches!(
        m.admit(&LUNA(), 1),
        Err(Refusal::CapReached { .. })
    ));
    m.admit(&Billing::Plan, 1).unwrap();
    m.record(&Billing::Plan, Tokens::default(), 1).unwrap();
    m.record(&Billing::Plan, Tokens::default(), 1).unwrap();
    assert_eq!((m.today().plan_turns, m.today().nano_usd), (2, 0));
}

#[test]
fn a_model_without_a_price_is_metered_at_the_providers_highest_and_the_cap_stops_it() {
    let mut m = Meter::open(None, 800, 1).unwrap();
    let unknown = Billing::Paid {
        provider: "openai".into(),
        model: "my-new-model".into(),
    };
    m.admit(&unknown, 1).unwrap();
    m.record(&unknown, million_in(), 1).unwrap();
    let (most, _) = price("openai", "my-new-model").unwrap();
    assert_eq!(m.today().nano_usd, most.input * 1_000_000);
    assert!(m.today().nano_usd >= 8_000_000_000);
    let refused = m.admit(&unknown, 1).unwrap_err();
    assert!(matches!(
        refused,
        Refusal::CapReached { estimate: true, .. }
    ));
    assert!(
        refused.to_string().contains("an estimated $") && refused.to_string().contains(" of $8.00"),
        "{refused}"
    );
    let nobody = Billing::Paid {
        provider: "nobody".into(),
        model: "x".into(),
    };
    assert!(matches!(m.admit(&nobody, 1), Err(Refusal::NoPrice { .. })));
}

#[test]
fn totals_survive_a_restart_and_a_damaged_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state/spend.json");
    let mut m = Meter::open(Some(file.clone()), 100, 3).unwrap();
    m.record(&LUNA(), million_in(), 3).unwrap();
    let again = Meter::open(Some(file.clone()), 100, 3).unwrap();
    assert_eq!(again.today(), m.today());
    assert_eq!(
        Meter::open(Some(file.clone()), 100, 4)
            .unwrap()
            .today()
            .nano_usd,
        0
    );
    fs::write(&file, "{").unwrap();
    let Err(e) = Meter::open(Some(file.clone()), 100, 3) else {
        panic!("a damaged file is an error")
    };
    assert!(e.to_string().contains(file.to_str().unwrap()), "{e}");
}

#[test]
fn a_model_without_a_listed_price_costs_the_most_its_provider_asks() {
    let (listed, estimate) = price("anthropic", "claude-sonnet-5-6").unwrap();
    assert!(!estimate && listed.cached_input < listed.input && listed.input < listed.output);
    let (unlisted, estimate) = price("anthropic", "claude-of-tomorrow").unwrap();
    assert!(estimate && unlisted.input >= listed.input && unlisted.output >= listed.output);
    assert_eq!(price("nobody", "any"), None);
}

#[test]
fn independent_meters_add_their_settled_usage() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spend.json");
    let mut daemon = Meter::open(Some(path.clone()), 20, 1).unwrap();
    let mut bench = Meter::open(Some(path.clone()), 20, 1).unwrap();
    daemon.record(&LUNA(), million_in(), 1).unwrap();
    bench.record(&LUNA(), million_in(), 1).unwrap();
    let saved = Meter::open(Some(path), 20, 1).unwrap();
    assert_eq!(saved.today().paid_requests, 2);
    assert_eq!(saved.today().nano_usd, 200_000_000);
}

#[test]
fn another_meters_settled_spend_counts_towards_admission() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spend.json");
    let mut daemon = Meter::open(Some(path.clone()), 10, 1).unwrap();
    let mut bench = Meter::open(Some(path), 10, 1).unwrap();
    daemon.record(&LUNA(), million_in(), 1).unwrap();
    assert!(matches!(
        bench.admit(&LUNA(), 1),
        Err(Refusal::CapReached { .. })
    ));
}

#[test]
fn a_busy_writer_does_not_lose_charges_or_allow_more_paid_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spend.json");
    let mut meter = Meter::open(Some(path.clone()), 10, 1).unwrap();
    let lock = fs::File::create(path.with_added_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    assert_eq!(
        meter.record(&LUNA(), million_in(), 1).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert_eq!(meter.admit(&LUNA(), 1), Err(Refusal::LedgerUnavailable));
    drop(lock);
    assert!(matches!(
        meter.admit(&LUNA(), 1),
        Err(Refusal::CapReached { .. })
    ));
    assert_eq!(
        Meter::open(Some(path), 10, 1)
            .unwrap()
            .today()
            .paid_requests,
        1
    );
}

#[test]
fn a_ledger_damaged_after_open_is_not_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spend.json");
    let mut meter = Meter::open(Some(path.clone()), 10, 1).unwrap();
    fs::write(&path, b"{").unwrap();
    assert_eq!(meter.admit(&LUNA(), 1), Err(Refusal::LedgerUnavailable));
    assert!(meter.record(&LUNA(), million_in(), 1).is_err());
    assert_eq!(fs::read(path).unwrap(), b"{");
}

#[test]
fn a_previous_day_writer_does_not_replace_newer_settled_charges() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spend.json");
    let mut old = Meter::open(Some(path.clone()), 20, 1).unwrap();
    let mut next = Meter::open(Some(path.clone()), 20, 2).unwrap();
    next.record(&LUNA(), million_in(), 2).unwrap();
    old.record(&Billing::Plan, Tokens::default(), 1).unwrap();
    assert_eq!(
        Meter::open(Some(path), 20, 2).unwrap().today(),
        next.today()
    );
    assert_eq!(old.today(), next.today());
}

#[test]
fn a_previous_day_reader_never_admits_a_paid_round() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spend.json");
    let mut old = Meter::open(Some(path.clone()), 20, 1).unwrap();
    let mut next = Meter::open(Some(path.clone()), 20, 2).unwrap();
    next.record(&LUNA(), million_in(), 2).unwrap();
    assert_eq!(old.admit(&LUNA(), 1), Err(Refusal::LedgerUnavailable));
    assert!(old.admit(&LUNA(), 2).is_ok());
    assert_eq!(old.today(), next.today());
}

#[test]
fn without_a_limit_nothing_is_refused_even_with_a_damaged_ledger() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spend.json");
    fs::write(&path, "damaged").unwrap();
    let mut m = Meter::open(Some(path.clone()), u64::MAX, 7).unwrap();
    let unpriced = Billing::Paid {
        provider: "new".into(),
        model: "m".into(),
    };
    for billing in [LUNA(), unpriced] {
        m.admit(&billing, 7).unwrap();
        m.record(&billing, million_in(), 7).unwrap();
    }
    // A limit set later counts from then on, and needs a ledger it can read.
    m.cap_cents = 25;
    assert_eq!(m.admit(&LUNA(), 7), Err(Refusal::LedgerUnavailable));
    fs::remove_file(path).unwrap();
    m.admit(&LUNA(), 7).unwrap();
}

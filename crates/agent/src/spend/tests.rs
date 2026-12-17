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
            cap_cents: 25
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
fn a_model_without_a_price_is_refused_even_under_the_cap() {
    let mut m = Meter::open(None, 10_000, 1).unwrap();
    let unknown = Billing::Paid {
        provider: "openai".into(),
        model: "my-local-llama".into(),
    };
    assert!(matches!(m.admit(&unknown, 1), Err(Refusal::NoPrice { .. })));
    assert!(m.record(&unknown, million_in(), 1).is_err());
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
fn every_price_row_is_unique_and_cached_input_is_never_dearer() {
    for (i, a) in PRICES.iter().enumerate() {
        assert!(
            a.cached_input <= a.input && a.input <= a.output,
            "{}",
            a.model
        );
        assert!(
            PRICES[i + 1..]
                .iter()
                .all(|b| (a.provider, a.model) != (b.provider, b.model))
        );
    }
}

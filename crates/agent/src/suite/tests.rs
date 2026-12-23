use super::*;

#[test]
fn a_matching_check_cannot_hide_a_handoff_or_an_incomplete_run() {
    let done = |success| {
        Ok(Outcome::Done {
            summary: "finished".into(),
            success,
        })
    };
    let said = Ok(Outcome::Said("Everything is done".into()));
    assert_eq!(finish(Ok(()), &said), Status::Pass);
    assert_eq!(finish(Ok(()), &done(true)), Status::Pass);
    for outcome in [
        Ok(Outcome::Asked("Can you open the editor for me?".into())),
        Ok(Outcome::Said(String::new())),
        Ok(Outcome::Paused("waiting".into())),
        Ok(Outcome::Stopped),
        Ok(Outcome::Refused("not permitted".into())),
        Err(io::Error::other("connection closed")),
        done(false),
    ] {
        assert!(matches!(finish(Ok(()), &outcome), Status::Fail(_)));
    }
    assert!(matches!(
        finish(Err("nothing done".into()), &done(true)),
        Status::Fail(_)
    ));
}

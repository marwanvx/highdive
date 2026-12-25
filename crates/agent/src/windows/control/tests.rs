use super::*;

/// A build machine may have no sound device and no player: then the reason must say so.
#[tokio::test]
async fn volume_and_media_answer_or_say_why_not() {
    match read_volume().await {
        Ok((percent, muted)) => {
            // Put back what is changed.
            let up = endpoint(Some(Control::VolumeSet(30))).unwrap();
            assert_eq!(up.0, 30);
            assert_eq!(endpoint(Some(Control::VolumeUp)).unwrap().0, 40);
            assert_eq!(endpoint(Some(Control::ToggleMute)).unwrap().1, !up.1);
            assert_eq!(endpoint(Some(Control::ToggleMute)).unwrap().1, up.1);
            endpoint(Some(Control::VolumeSet(percent))).unwrap();
            assert_eq!(endpoint(None).unwrap(), (percent, muted));
            eprintln!("volume: checked on a real device");
        }
        Err(why) => {
            eprintln!("volume: {why}");
            assert_eq!(why.to_string(), "there is no audio output device");
        }
    }
    // The system's media session is there with or without a player.
    let players = read_media().await.unwrap();
    eprintln!("media players: {players:?}");
}

//! Keyboard dispatch.
use super::*;
use highdive_desktop::adapters::HeldButton;

impl<D: Desktop> Tools<D> {
    pub(super) async fn press_keys(
        &mut self,
        keys: Vec<String>,
        ms: Option<u32>,
    ) -> Result<(String, Option<Image>), String> {
        let before;
        if let Some(ms) = ms {
            before = self.baseline().await;
            let held = self.hold_keys(Some(keys)).await?;
            tokio::select! {
                _ = self.supervisor.stopped() => return Err("stopped by the user".into()),
                _ = tokio::time::sleep(Duration::from_millis(ms.into())) => {}
            }
            let_go(held)?;
        } else {
            let event = match (self.chord(&keys, keys.len() == 1), keys.as_slice()) {
                (Ok(codes), _) => InputEvent::Chord(codes),
                // A character that needs Shift or another level, such as "^", is typed.
                (Err(why), [key]) => {
                    let mut chars = key.chars();
                    let c = match (chars.next(), chars.next()) {
                        (Some(c), None) => Some(c),
                        _ => highdive_desktop::keys::key_char(&key.to_lowercase()),
                    };
                    let text = c.ok_or(why)?.into();
                    InputEvent::Text(Text {
                        text,
                        sensitive: false,
                    })
                }
                (Err(why), _) => return Err(why),
            };
            before = self.before_input().await;
            self.input(Target::Focused, event, None).await?;
        }
        self.settle(&before, &[], VerificationTime::now()).await?;
        Ok(("pressed".into(), None))
    }

    /// Keys that stay down until the guard is let go, or dropped by an error or a stop.
    pub(super) async fn hold_keys(
        &mut self,
        keys: Option<Vec<String>>,
    ) -> Result<Option<HeldButton>, String> {
        let Some(keys) = keys else {
            return Ok(None);
        };
        let codes = self.chord(&keys, false)?;
        self.input_on(Target::Focused, InputEvent::Hold(codes), None, None)
            .await
    }
}

pub(super) fn let_go(held: Option<HeldButton>) -> Result<(), String> {
    held.map_or(Ok(()), HeldButton::release)
        .map_err(|e| e.to_string())
}

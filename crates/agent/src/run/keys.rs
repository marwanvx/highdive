//! Keyboard dispatch.
use super::*;

impl<D: Desktop> Tools<D> {
    pub(super) async fn press_keys(
        &mut self,
        keys: Vec<String>,
    ) -> Result<(String, Option<Image>), String> {
        let codes = self.chord(&keys)?;
        let before = self.baseline().await;
        self.input(Target::Focused, InputEvent::Chord(codes), None)
            .await?;
        self.settle(&before, &[], VerificationTime::now()).await?;
        Ok(("pressed".into(), None))
    }
}

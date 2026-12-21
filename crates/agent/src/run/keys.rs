//! Keyboard dispatch.
use super::*;

impl<D: Desktop> Tools<D> {
    pub(super) async fn press_keys(
        &mut self,
        keys: Vec<String>,
    ) -> Result<(String, Option<Image>), String> {
        let said = |text: &str| Ok((text.to_string(), None));
        let codes = self.chord(&keys)?;
        let before = self.baseline().await;
        self.input(Target::Focused, InputEvent::Chord(codes), None)
            .await?;
        // Shortcuts often change nothing visible, so a missing change is a note, not a failure.
        match self
            .changed_since(&before, &[], VerificationTime::now())
            .await
        {
            VisualCheck::Changed => said("pressed"),
            VisualCheck::Changing => said(&format!("pressed{}", self.changing())),
            VisualCheck::Unchanged => {
                self.phase(Phase::VisualUnchanged);
                said("pressed (no visible change)")
            }
            VisualCheck::Unavailable => {
                self.phase(Phase::VisualUnavailable);
                said("pressed (not verified: no frame to compare)")
            }
            VisualCheck::TimedOut => Err(VERIFY_TIMEOUT.into()),
            VisualCheck::Interrupted => Err(VERIFY_INTERRUPTED.into()),
        }
    }
}

//! Keyboard dispatch and the bounded handoff to a delegated Save chooser.
use super::*;

impl<D: Desktop> Tools<D> {
    pub(super) async fn press_keys(
        &mut self,
        keys: Vec<String>,
    ) -> Result<(String, Option<Image>), String> {
        let said = |text: &str| Ok((text.to_string(), None));
        let codes = self.chord(&keys)?;
        let shortcut = |modifier, letter: &str| {
            matches!(keys.as_slice(),
                    [m,k] if fixed_key(&m.to_ascii_lowercase()) == Some(modifier) && k.eq_ignore_ascii_case(letter))
        };
        let navigating = codes == [28]
            && matches!(
                self.handoff,
                Some(FocusHandoff::Chooser {
                    step: ChooserStep::Directory,
                    ..
                })
            );
        if navigating {
            // A location edit may have failed or been interrupted. Never
            // treat Enter as navigation based on the requested text alone.
            let field = tokio::select! {
                biased;
                _ = self.supervisor.stopped() => return Err(VERIFY_INTERRUPTED.into()),
                field = self.desktop.field_text(FieldQuery::Before) => field.ok().flatten(),
            };
            if !field.is_some_and(|f| f.text.starts_with('/') && f.text.ends_with('/')) {
                return Err(
                    "Cannot verify a directory in the location field. No Enter was sent.".into(),
                );
            }
        }
        if let Some(FocusHandoff::Chooser { step, .. }) = &mut self.handoff {
            *step = if shortcut(29, "l") {
                ChooserStep::Location
            } else if shortcut(29, "a") || navigating {
                ChooserStep::Name
            } else if codes == [1] || codes == [28] || shortcut(56, "s") {
                ChooserStep::Submitted
            } else {
                return Err("Use Ctrl+A for the filename, Ctrl+L for a directory, then Enter or Alt+S to save once.".into());
            };
        }
        let closing = matches!(
            self.handoff,
            Some(FocusHandoff::Chooser {
                step: ChooserStep::Submitted,
                ..
            })
        );
        let before = if navigating || closing {
            None
        } else {
            self.baseline().await
        };
        let watch_save = if shortcut(29, "s")
            && let Some(FocusHandoff::Confirmed(parent)) = self.handoff
        {
            tokio::select! {
                biased;
                _ = self.supervisor.stopped() => return Err(VERIFY_INTERRUPTED.into()),
                ready = self.desktop.chooser_ready(parent) => ready,
            }
        } else {
            false
        };
        self.input(Target::Focused, InputEvent::Chord(codes), None)
            .await?;
        if let Some(FocusHandoff::Chooser {
            parent,
            dialog,
            step: ChooserStep::Submitted,
        }) = self.handoff
        {
            self.chooser_closed(parent, dialog).await?;
            return said(
                "Chooser closed and focus returned to the original window. Verify the result before reporting a save.",
            );
        }
        if navigating {
            self.invalidate_view();
            return said(
                "Directory navigation sent. Check the destination in a new screenshot before saving.",
            );
        }
        if watch_save
            && let Some(FocusHandoff::Confirmed(parent)) = self.handoff
            && self.follow_save(parent).await?
        {
            return said(
                "Verified the Save chooser. Check a fresh screenshot. Select the filename with Ctrl+A and type a new name. To navigate, use Ctrl+L, type an absolute directory ending in / and press Enter. Verify the destination before Alt+S. Never replace an existing file.",
            );
        }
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
    // A portal chooser is not necessarily switchable. Only follow the immediate
    // response to Save, never an arbitrary focus change or a nested confirmation.
    async fn follow_save(&mut self, parent: u64) -> Result<bool, String> {
        let until = VerificationTime::now() + FOCUS_VERIFY;
        loop {
            let focus = self.focused_window_id().await?;
            if let Some(dialog) = focus
                && dialog != parent
            {
                self.begin_handoff();
                let verified = tokio::select! {
                    biased;
                    _ = self.supervisor.stopped() => return Err(VERIFY_INTERRUPTED.into()),
                    verified = self.desktop.owns_chooser(parent, dialog) => verified,
                };
                if !verified || self.focused_window_id().await? != Some(dialog) {
                    return Err(HANDOFF_CHANGED.into());
                }
                self.handoff = Some(FocusHandoff::Chooser {
                    parent,
                    dialog,
                    step: ChooserStep::Name,
                });
                return Ok(true);
            }
            if VerificationTime::now() >= until {
                if focus.is_none() {
                    self.begin_handoff();
                    return Err(HANDOFF_CHANGED.into());
                }
                return Ok(false);
            }
            tokio::select! {
                _ = self.supervisor.stopped() => return Err(VERIFY_INTERRUPTED.into()),
                _ = tokio::time::sleep(POLL) => {}
            }
        }
    }

    /// A vanished modal changes the crop entirely. Never infer persistence from
    /// changed pixels or a focus return. Only the original parent may resume.
    async fn chooser_closed(&mut self, parent: u64, dialog: u64) -> Result<(), String> {
        self.invalidate_view();
        let until = VerificationTime::now() + SETTLE_MAX;
        loop {
            match self.focused_window_id().await? {
                Some(id) if id == parent => {
                    self.handoff = Some(FocusHandoff::Confirmed(parent));
                    return Ok(());
                }
                Some(id) if id != dialog => {
                    self.begin_handoff();
                    return Err(HANDOFF_CHANGED.into());
                }
                _ if VerificationTime::now() >= until => {
                    return Err(
                        "File chooser did not close. Do not retry or replace an existing file."
                            .into(),
                    );
                }
                _ => {}
            }
            tokio::select! {
                _ = self.supervisor.stopped() => return Err(VERIFY_INTERRUPTED.into()),
                _ = tokio::time::sleep(POLL) => {}
            }
        }
    }
}

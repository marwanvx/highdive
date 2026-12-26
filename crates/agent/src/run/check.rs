//! The `check` step: what the request asked for is there, seen by code rather than claimed by the
//! model. It fails like any step, so the `done` that comes with it does not count.
use super::*;
use crate::system::files;

impl<D: Desktop> Tools<D> {
    pub(super) async fn check(
        &mut self,
        path: Option<String>,
        element: Option<String>,
    ) -> Result<(String, Option<Image>), String> {
        let path = match path {
            Some(path) => Some(self.checked_path(&path).await?),
            None => {
                self.observe().await?;
                None
            }
        };
        // The input before may still be saving, or have the old view on screen.
        let now = VerificationTime::now();
        let late = self.input_at.map_or(now, |at| (at + LATE).max(now));
        let until = late + APPEAR;
        loop {
            let there = match (&path, &element) {
                (Some(path), _) => path.exists(),
                (None, Some(name)) => {
                    self.refresh().await?;
                    // Several of one name are there too.
                    let found = self.elements.named(name, false, true);
                    VerificationTime::now() >= late
                        && !matches!(found, Err(none) if none.is_empty())
                }
                (None, None) => false,
            };
            let what = || match (&path, &element) {
                (Some(path), _) => format!("{:?}", path.display().to_string()),
                (None, name) => format!("a control named {:?}", name.as_deref().unwrap_or("")),
            };
            if there {
                return Ok((format!("{} is there", what()), None));
            }
            if VerificationTime::now() >= until {
                return Err(format!("{} is not there", what()));
            }
            tokio::select! {
                biased;
                _ = self.supervisor.stopped() => return Err(group::STOPPED.into()),
                _ = tokio::time::sleep(POLL) => {}
            }
        }
    }

    /// Looked at under the same permission as a script's `info`.
    async fn checked_path(&mut self, path: &str) -> Result<PathBuf, String> {
        if open::network(path)?.is_some() {
            return Err("check looks only at files on this computer".into());
        }
        let path = files::resolve(&open::expand(path)?)?;
        let looked = Files {
            verb: "look at",
            paths: vec![path.display().to_string()],
            writes: false,
            destroys: 0,
            hidden: files::hidden(&path),
            program: false,
            protected: false,
        };
        self.gate(Target::Focused, Effect::Files(looked), Context::default())
            .await?;
        Ok(path)
    }
}

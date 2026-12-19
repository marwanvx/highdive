//! Developer-only capture probes. Ordinary desktop sessions always use the latest frame.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CaptureExperiment {
    #[default]
    Latest,
    Demand,
    Window,
}

impl CaptureExperiment {
    /// Validate explicit selection before starting a source or touching an existing grant.
    pub fn selected() -> std::io::Result<Self> {
        match std::env::var("HIGHDIVE_EXPERIMENT_CAPTURE") {
            Ok(value) => Self::parse(Some(&value)),
            Err(std::env::VarError::NotPresent) => Ok(Self::Latest),
            Err(std::env::VarError::NotUnicode(_)) => Err(Self::invalid_selection()),
        }
    }

    fn invalid_selection() -> std::io::Error {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "HIGHDIVE_EXPERIMENT_CAPTURE must be one of latest, demand, or window",
        )
    }

    pub fn require_live_desktop(self) -> std::io::Result<()> {
        let probe = match self {
            Self::Latest => return Ok(()),
            Self::Demand => "demand",
            Self::Window => "window",
        };
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!(
                "the {probe} experiment is capture-only; use debug capture-source or unset HIGHDIVE_EXPERIMENT_CAPTURE"
            ),
        ))
    }

    fn parse(value: Option<&str>) -> std::io::Result<Self> {
        Ok(match value {
            None | Some("latest") => Self::Latest,
            Some("demand") => Self::Demand,
            Some("window") => Self::Window,
            Some("event") => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "event verification is an offline-only experiment; run the verification_pacing test",
                ));
            }
            _ => return Err(Self::invalid_selection()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::CaptureExperiment as E;

    #[test]
    fn capture_experiments_are_single_and_default_unchanged() {
        for (value, expected) in [
            (None, E::Latest),
            (Some("latest"), E::Latest),
            (Some("demand"), E::Demand),
            (Some("window"), E::Window),
        ] {
            let mode = E::parse(value).unwrap();
            assert_eq!(mode, expected);
            assert_eq!(mode.require_live_desktop().is_ok(), mode == E::Latest);
        }
        for invalid in ["event", "event,demand", "unknown", " ", ""] {
            assert!(E::parse(Some(invalid)).is_err());
        }
    }
}

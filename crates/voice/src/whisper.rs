use crate::{Engine, Result, Utterance};
use std::{
    env,
    io::{Cursor, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

pub(super) struct Whisper {
    cli: PathBuf,
    model: PathBuf,
}

impl Whisper {
    pub fn load() -> Result<Self> {
        let path = |key: &str| -> Result<PathBuf> {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute() && p.is_file())
                .ok_or_else(|| format!("set {key} to an absolute file path").into())
        };
        Ok(Self {
            cli: path("HIGHDIVE_WHISPER_CLI")?,
            model: path("HIGHDIVE_WHISPER_MODEL")?,
        })
    }
}

struct Recording<'a> {
    engine: &'a Whisper,
    samples: Vec<i16>,
}

impl Engine for Whisper {
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        Ok(Box::new(Recording {
            engine: self,
            samples: Vec::new(),
        }))
    }
}

impl Utterance for Recording<'_> {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        if self.samples.len() + audio.len() > 16000 * 60 {
            return Err("Whisper command exceeds one minute".into());
        }
        self.samples
            .extend(audio.iter().map(|x| (x * 32768.) as i16));
        Ok(())
    }
    fn update(&mut self) -> Result<String> {
        Ok(String::new())
    }
    fn finish(self: Box<Self>) -> Result<String> {
        let mut wav = Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(
            &mut wav,
            hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for x in self.samples {
            writer.write_sample(x)?;
        }
        writer.finalize()?;
        // whisper.cpp reads WAV from stdin and writes plain text to stdout.
        let mut child = Command::new(&self.engine.cli)
            .arg("-m")
            .arg(&self.engine.model)
            .args([
                "-l", "en", "-t", "1", "-bs", "1", "-bo", "1", "-np", "-nt", "-otxt", "-of", "-",
                "-f", "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or("missing Whisper stdin")?
            .write_all(wav.get_ref());
        let result = child.wait_with_output()?;
        sent?;
        if !result.status.success() {
            return Err(format!("whisper-cli failed: {}", result.status).into());
        }
        Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
    }
}

#[cfg(all(test, unix))]
#[test]
fn whisper_receives_an_english_request_and_preserves_unicode_in_the_transcript() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("whisper-cli");
    fs::write(
        &cli,
        r#"#!/bin/sh
while [ "$#" -gt 0 ] && [ "$1" != -l ]; do shift; done
[ "$1" = -l ] && [ "$2" = en ] || exit 1
[ "$(head -c 4)" = RIFF ] || exit 1
cat >/dev/null
printf '%s\n' 'Open Café Studio'
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let mut whisper = Whisper {
        cli,
        model: dir.path().join("test-model"),
    };
    let mut stream = whisper.begin().unwrap();
    stream.feed(&[0.0; 256]).unwrap();
    assert_eq!(stream.finish().unwrap(), "Open Café Studio");
}

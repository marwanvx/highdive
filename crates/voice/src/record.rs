//! No transcription: the utterance itself is the request, for a model that hears.
use crate::{Engine, Result, Utterance};
use highdive_core::recording::Recording;

pub(crate) struct Recorder;

impl Engine for Recorder {
    /// The recording is for the model, so only a live microphone may feed it.
    fn cloud(&self) -> bool {
        true
    }

    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        Ok(Box::new(Heard(Vec::new())))
    }
}

struct Heard(Vec<i16>);

impl Utterance for Heard {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        self.0.extend(audio.iter().map(|s| (s * 32768.) as i16));
        Ok(())
    }

    fn update(&mut self) -> Result<String> {
        Ok(String::new())
    }

    fn finish(self: Box<Self>) -> Result<String> {
        Ok(String::new())
    }

    fn recording(&mut self) -> Option<Recording> {
        Recording::from_pcm(&std::mem::take(&mut self.0))
    }
}

//! What is said to an analyzer, and how its answers are read.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chilpa_library::store::mood::VECTOR_LENGTH;
use serde_json::{json, Value};
use std::time::Duration;

pub(crate) const CALL: Duration = Duration::from_secs(20);
const INFERENCE: Duration = Duration::from_secs(120);
const PCM_SAMPLES_PER_CHUNK: usize = 524_288;

/// Why the analyzer did not answer.
#[derive(Debug)]
pub enum Fault {
    /// It is not running: it ended and may be starting again, or it was
    /// turned off.
    Gone,
    /// It runs, and this is what it said, or that it said nothing in time.
    Said(String),
}

impl Fault {
    pub(crate) fn reason(self) -> String {
        match self {
            Fault::Gone => chilpa_i18n::t("the plugin is not running"),
            Fault::Said(reason) => reason,
        }
    }
}

impl From<&str> for Fault {
    fn from(reason: &str) -> Self {
        Fault::Said(reason.into())
    }
}

/// The way to an analyzer plugin.
pub trait Analyzer: Send {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault>;
}

/// What the analyzer heard in one track.
pub(crate) struct Heard {
    pub(crate) scores: [f32; 6],
    pub(crate) embedding: Vec<f32>,
}

/// Has the analyzer listen to one excerpt. `None` when `stop` said to leave
/// before it began to work on it.
pub(crate) fn listen(analyzer: &dyn Analyzer, pcm: &[f32], rate: u32, stop: &dyn Fn() -> bool) -> Result<Option<Heard>, Fault> {
    let Some(features) = send_audio(analyzer, pcm, rate, stop)? else { return Ok(None) };
    Ok(Some(Heard { scores: parse_scores(&features)?, embedding: parse_embedding(&features)? }))
}

fn send_audio(analyzer: &dyn Analyzer, pcm: &[f32], rate: u32, stop: &dyn Fn() -> bool) -> Result<Option<Value>, Fault> {
    let answer = analyzer.call("analysis.begin", json!({"sample_rate_hz": rate}), CALL)?;
    let stream = answer["stream"].as_str().ok_or("The analyzer did not open the audio stream.")?;
    let result = (|| {
        for samples in pcm.chunks(PCM_SAMPLES_PER_CHUNK) {
            let mut bytes = Vec::with_capacity(samples.len() * 2);
            for sample in samples {
                let integer = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                bytes.extend_from_slice(&integer.to_le_bytes());
            }
            if stop() {
                return Ok(None);
            }
            analyzer.call("analysis.append", json!({"stream": stream, "pcm_i16_le": STANDARD.encode(bytes)}), CALL)?;
        }
        if stop() {
            return Ok(None);
        }
        analyzer.call("analysis.finish", json!({"stream": stream}), INFERENCE).map(Some)
    })();
    if !matches!(result, Ok(Some(_))) {
        let _ = analyzer.call("analysis.abort", json!({"stream": stream}), CALL);
    }
    result
}

fn parse_scores(value: &Value) -> Result<[f32; 6], Fault> {
    let keys = ["mood_happy", "mood_sad", "mood_relaxed", "mood_aggressive", "mood_party", "danceability"];
    let mut scores = [0.0; 6];
    for (score, key) in scores.iter_mut().zip(keys) {
        *score = value["scores"][key]
            .as_f64()
            .filter(|number| number.is_finite() && (0.0..=1.0).contains(number))
            .ok_or("The analyzer returned an invalid mood score.")? as f32;
    }
    Ok(scores)
}

fn parse_embedding(value: &Value) -> Result<Vec<f32>, Fault> {
    let invalid = || Fault::from("The analyzer returned an invalid similarity vector.");
    let values = value["embedding"].as_array().filter(|values| values.len() == VECTOR_LENGTH).ok_or_else(invalid)?;
    values
        .iter()
        .map(|value| value.as_f64().filter(|number| number.is_finite()).map(|number| number as f32).ok_or_else(invalid))
        .collect()
}

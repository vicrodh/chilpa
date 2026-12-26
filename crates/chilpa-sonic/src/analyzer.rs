//! What is said to an analyzer, and how its answers are read.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chilpa_library::store::sonic::{Model, ANALYZER, VECTOR_LENGTH};
use serde_json::{json, Value};
use std::time::Duration;

pub(crate) const CALL: Duration = Duration::from_secs(20);
const INFERENCE: Duration = Duration::from_secs(120);
const PCM_SAMPLES_PER_CHUNK: usize = 524_288;

/// Why the analyzer did not answer.
#[derive(Debug)]
pub enum Fault {
    /// It is not running: it ended, and its host may be starting it again.
    Gone,
    /// It was turned off or removed, and nothing will start it again.
    Off,
    /// It runs, and this is what it said, or that it said nothing in time.
    Said(String),
}

impl Fault {
    pub(crate) fn reason(self) -> String {
        match self {
            Fault::Gone => chilpa_i18n::t("the plugin is not running"),
            Fault::Off => chilpa_i18n::t("Mood was turned off or removed."),
            Fault::Said(reason) => reason,
        }
    }
}

impl From<&str> for Fault {
    fn from(reason: &str) -> Self {
        Fault::Said(reason.into())
    }
}

/// The way to an analyzer plugin. Several tracks may be on their way through
/// it at once, when it says it takes them.
pub trait Analyzer: Send + Sync {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault>;
}

/// What the analyzer heard in one track.
pub(crate) struct Heard {
    /// Who heard it. A plugin from before answers said it leaves one or both
    /// out.
    pub(crate) name: Option<String>,
    pub(crate) version: Option<i64>,
    pub(crate) scores: [f32; 6],
    pub(crate) embedding: Vec<f32>,
}

/// What an analyzer says of itself.
pub(crate) struct Status {
    pub(crate) enabled: bool,
    /// Whether its models are there.
    pub(crate) ready: bool,
    pub(crate) name: Option<String>,
    pub(crate) version: Option<i64>,
    /// Tracks it takes at a time.
    pub(crate) concurrency: usize,
}

impl Status {
    pub(crate) fn read(answer: &Value) -> Self {
        Self {
            enabled: answer["enabled"] == true,
            ready: answer["ready"] == true,
            name: name(answer),
            version: version(answer),
            concurrency: answer["concurrency"].as_u64().map_or(1, |tracks| tracks.clamp(1, 64) as usize),
        }
    }

    /// The model it answers with. One that does not name it is known by the
    /// plugin's own id, the name its results had before.
    pub(crate) fn model(&self) -> Option<Model> {
        Some(Model::new(self.name.as_deref().unwrap_or(ANALYZER), self.version?))
    }
}

fn name(answer: &Value) -> Option<String> {
    answer["model"].as_str().map(str::trim).filter(|name| !name.is_empty() && name.len() <= 128).map(str::to_owned)
}

fn version(answer: &Value) -> Option<i64> {
    answer["version"].as_i64().filter(|version| *version > 0)
}

/// Has the analyzer listen to one excerpt. `None` when `stop` said to leave
/// before it began to work on it.
pub(crate) fn listen(analyzer: &dyn Analyzer, pcm: &[f32], rate: u32, stop: &dyn Fn() -> bool) -> Result<Option<Heard>, Fault> {
    let Some(features) = send_audio(analyzer, pcm, rate, stop)? else { return Ok(None) };
    Ok(Some(Heard { name: name(&features), version: version(&features), scores: parse_scores(&features)?, embedding: parse_embedding(&features)? }))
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

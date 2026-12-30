//! Offline TinyASR. Shared by microphone and replay benchmark.
//! The microphone never crosses this module's local PCM boundary.
use flate2::read::GzDecoder;
use std::{collections::VecDeque, io::Read};
use tinyasr::{Event as AsrEvent, Files, Models, Session, Transcription, Vad, VadState, Word};

pub const RATE: u32 = 16_000;
pub const FRAME: usize = 512; // Silero VAD's native 32 ms frames.
const PRE: usize = 10;
const ONSET: usize = 2;
const OFF: usize = 19; // 608 ms of silence, independently of punctuation/EOU.
const MAX_FRAMES: usize = 500; // 16 s of audio; a bounded utterance, not a grammar.
const MIN_VOICED: usize = 3;
const MODEL_LIMIT: usize = 36_923_569;
const VAD_LIMIT: usize = 2_204_103;
const MODEL: &[u8] = include_bytes!("../models/en-es-it-pt.tzf.gz");
const VAD: &[u8] = include_bytes!("../models/silero_vad.onnx.gz");

fn unpack(bytes: &[u8], expected: usize) -> Result<Vec<u8>, &'static str> {
    let mut result = Vec::with_capacity(expected);
    GzDecoder::new(bytes)
        .take((expected + 1) as u64)
        .read_to_end(&mut result)
        .map_err(|_| "Modelo TinyASR no válido")?;
    if result.len() != expected {
        return Err("Modelo TinyASR de tamaño inesperado");
    }
    Ok(result)
}

pub struct Engine {
    model: Models,
    vad: Vad,
    state: VadState,
    segmenter: Segmenter,
}
impl Engine {
    pub fn load() -> Result<Self, &'static str> {
        let mut model = unpack(MODEL, MODEL_LIMIT)?;
        let vad_bytes = unpack(VAD, VAD_LIMIT)?;
        let mut loaded = Models::load(Files {
            asr: &model,
            vad: &vad_bytes,
        })
        .map_err(|_| "TinyASR no pudo cargar el modelo")?;
        // The upstream parser owns its packed weights; release the raw decompression buffer.
        model.clear();
        drop(model);
        let vad = Vad::from_onnx(&vad_bytes).map_err(|_| "No se pudo cargar Silero VAD")?;
        drop(vad_bytes);
        if !loaded.langs().contains(&"es") {
            return Err("El modelo no incluye español");
        }
        let workers = std::thread::available_parallelism()
            .map(|x| x.get().min(2))
            .unwrap_or(1);
        loaded.set_threads(workers);
        Ok(Self {
            model: loaded,
            vad,
            state: VadState::new(),
            segmenter: Segmenter::default(),
        })
    }
    pub fn frame(&mut self, p: &[f32; FRAME]) -> SegmentEvent {
        let probability = self.vad.chunk(&mut self.state, p);
        self.segmenter.frame(*p, probability)
    }
    pub fn reset(&mut self) {
        self.state = VadState::new();
        self.segmenter = Segmenter::default();
    }
    pub fn decode(&self, pcm: &[f32], names: &[String]) -> Result<String, &'static str> {
        let mut decoder =
            Transcription::new(&self.model, "es", 4).map_err(|_| "No hay modelo de español")?;
        // Context is discovered, not a closed grammar. It cannot authorize an action.
        let contexts: Vec<&str> = names.iter().take(96).map(String::as_str).collect();
        if !contexts.is_empty() {
            decoder.set_context_phrases(&contexts, 1.0);
        }
        decoder.push(pcm);
        decoder.finish();
        let text = join_words(decoder.flatten())?;
        if !text.is_empty() {
            return Ok(text);
        }
        // Some very short utterances are rejected by the full-recording pass.
        // Try the independent streaming finalization, but never use partial words
        // to launch anything. Bounded by the same utterance limit.
        let mut session = Session::new(&self.model, "es", Default::default())
            .map_err(|_| "No hay modelo de español")?;
        if !contexts.is_empty() {
            session.set_context_phrases(&contexts, 1.0);
        }
        let mut final_words = Vec::new();
        for chunk in pcm.chunks(5120) {
            collect_final(session.push(chunk), &mut final_words);
        }
        collect_final(session.finish(), &mut final_words);
        join_words(final_words.into_iter())
    }
}

fn collect_final(events: Vec<AsrEvent>, out: &mut Vec<Word>) {
    for event in events {
        match event {
            AsrEvent::Commit(words) => out.extend(words),
            AsrEvent::Replace(words) => *out = words,
            _ => {}
        }
    }
}
fn join_words(words: impl Iterator<Item = Word>) -> Result<String, &'static str> {
    let mut text = String::new();
    for word in words {
        if !word.join && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&word.text);
        if text.encode_utf16().count() > 512 {
            return Err("Dictado demasiado largo");
        }
    }
    Ok(text.trim().to_owned())
}

#[derive(Debug)]
pub struct Utterance {
    pub pcm: Vec<f32>,
    pub last_voice_at: u64,
    pub closed_at: u64,
    pub forced: bool,
}
#[derive(Debug)]
pub enum SegmentEvent {
    None,
    Speech,
    Quiet,
    Closed(Utterance),
}
#[derive(Default)]
struct Segmenter {
    pre: VecDeque<[f32; FRAME]>,
    audio: Vec<f32>,
    onset: usize,
    voice_frames: usize,
    quiet: usize,
    total: u64,
    last_voice_at: u64,
}
impl Segmenter {
    fn frame(&mut self, frame: [f32; FRAME], p: f32) -> SegmentEvent {
        self.total += FRAME as u64;
        let speech = p >= 0.55 || (!self.audio.is_empty() && p >= 0.35);
        if self.audio.is_empty() {
            self.pre.push_back(frame);
            if self.pre.len() > PRE {
                self.pre.pop_front();
            }
            self.onset = if speech { self.onset + 1 } else { 0 };
            if self.onset < ONSET {
                return SegmentEvent::None;
            }
            self.audio = Vec::with_capacity(MAX_FRAMES * FRAME);
            self.audio.resize((PRE - self.pre.len()) * FRAME, 0.0);
            for f in self.pre.drain(..) {
                self.audio.extend_from_slice(&f);
            }
            self.voice_frames = self.onset;
            self.quiet = 0;
            self.last_voice_at = self.total;
            return SegmentEvent::Speech;
        }
        self.audio.extend_from_slice(&frame);
        if speech {
            self.voice_frames += 1;
            self.quiet = 0;
            self.last_voice_at = self.total;
        } else {
            self.quiet += 1;
        }
        let forced = self.audio.len() >= MAX_FRAMES * FRAME;
        if self.quiet < OFF && !forced {
            return SegmentEvent::None;
        }
        let pcm = std::mem::take(&mut self.audio);
        // Retain the bounded end-of-utterance pause for the second pass.
        let valid = self.voice_frames >= MIN_VOICED;
        let last_voice_at = self.last_voice_at;
        self.onset = 0;
        self.voice_frames = 0;
        self.quiet = 0;
        if valid {
            SegmentEvent::Closed(Utterance {
                pcm,
                last_voice_at,
                closed_at: self.total,
                forced,
            })
        } else {
            SegmentEvent::Quiet
        }
    }
}

/// Streaming mono resampling. Each sample covers one source interval, area-averaged
/// into the target interval. Bounded state, exact rational timing (44.1/48 kHz included).
/// Downmixing happens before this converter; no device-specific hard-coded rate.
pub struct Resampler {
    source: u32,
    filled: u32,
    sum: f64,
}
impl Resampler {
    pub fn new(source: u32) -> Option<Self> {
        (8_000..=192_000).contains(&source).then_some(Self {
            source,
            filled: 0,
            sum: 0.0,
        })
    }
    pub fn push(&mut self, sample: f32, mut emit: impl FnMut(f32)) {
        let mut left = RATE;
        let value = if sample.is_finite() {
            sample.clamp(-1., 1.) as f64
        } else {
            0.0
        };
        while left > 0 {
            let n = left.min(self.source - self.filled);
            self.filled += n;
            self.sum += value * n as f64;
            left -= n;
            if self.filled == self.source {
                emit((self.sum / self.source as f64) as f32);
                self.filled = 0;
                self.sum = 0.0;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_orders_with_silence_never_merge() {
        let mut s = Segmenter::default();
        let mut ends = vec![];
        for _ in 0..2 {
            for _ in 0..12 {
                s.frame([0.1; FRAME], 0.9);
            }
            for _ in 0..63 {
                if let SegmentEvent::Closed(u) = s.frame([0.; FRAME], 0.01) {
                    ends.push(u);
                }
            }
        }
        assert_eq!(ends.len(), 2);
        assert!(ends
            .iter()
            .all(|u| u.closed_at - u.last_voice_at == OFF as u64 * FRAME as u64 && !u.forced));
    }
    #[test]
    fn silence_and_single_spike_do_not_emit() {
        let mut s = Segmenter::default();
        for p in [0.01, 0.01, 0.95, 0.02, 0.01] {
            assert!(matches!(s.frame([0.; FRAME], p), SegmentEvent::None));
        }
        for _ in 0..100 {
            assert!(matches!(s.frame([0.; FRAME], 0.01), SegmentEvent::None));
        }
    }
    #[test]
    fn sustained_talk_is_bounded() {
        let mut s = Segmenter::default();
        let mut ends = 0;
        for _ in 0..1200 {
            if let SegmentEvent::Closed(u) = s.frame([0.1; FRAME], 0.95) {
                assert!(u.forced);
                assert!(u.pcm.len() <= MAX_FRAMES * FRAME);
                ends += 1;
            }
        }
        assert_eq!(ends, 2);
    }
    #[test]
    fn resampling_has_no_clock_drift() {
        for rate in [8_000, 16_000, 44_100, 48_000, 96_000] {
            let mut r = Resampler::new(rate).unwrap();
            let mut n = 0;
            for _ in 0..rate {
                r.push(0.25, |v| {
                    assert!((v - 0.25).abs() < 1e-5);
                    n += 1;
                })
            }
            assert_eq!(n, RATE);
        }
    }
    #[test]
    fn reset_drops_unfinished_audio() {
        let mut s = Segmenter::default();
        for _ in 0..10 {
            s.frame([0.1; FRAME], 0.9);
        }
        s = Segmenter::default();
        for _ in 0..40 {
            assert!(matches!(s.frame([0.; FRAME], 0.01), SegmentEvent::None));
        }
    }
}

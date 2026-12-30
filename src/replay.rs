//! Explicit offline replay of the production VAD and decoder. No microphone,
//! no network, no UI automation, no API keys, no application launch.
use crate::asr::{Engine, SegmentEvent, FRAME, RATE};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Deserialize)]
struct Sample {
    label: String,
    path: PathBuf,
    #[serde(default)]
    names: Vec<String>,
}
fn pcm(path: &Path) -> Result<Vec<i16>, String> {
    const MAX: usize = 16_000 * 2 * 120;
    let input = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    if path.extension().is_some_and(|e| e == "gz") {
        flate2::read::GzDecoder::new(input)
            .take((MAX + 1) as u64)
            .read_to_end(&mut bytes)
    } else {
        input.take((MAX + 1) as u64).read_to_end(&mut bytes)
    }
    .map_err(|e| e.to_string())?;
    if bytes.len() > MAX || bytes.len() % 2 != 0 {
        return Err("PCM inválido (máx. 120 s)".into());
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect())
}

#[cfg(windows)]
fn memory() -> Value {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    unsafe {
        let mut s = PROCESS_MEMORY_COUNTERS_EX::default();
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut s as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as _,
        ) != 0
        {
            json!({"working_set_bytes":s.WorkingSetSize,"peak_working_set_bytes":s.PeakWorkingSetSize,
              "private_bytes":s.PrivateUsage,"peak_pagefile_usage_bytes":s.PeakPagefileUsage})
        } else {
            Value::Null
        }
    }
}
#[cfg(not(windows))]
fn memory() -> Value {
    fn kb(path: &str, key: &str) -> Option<u64> {
        fs::read_to_string(path)
            .ok()?
            .lines()
            .find_map(|l| l.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
            .map(|n| n * 1024)
    }
    let p = "/proc/self/smaps_rollup";
    json!({"rss_bytes":kb("/proc/self/status","VmRSS:"),
      "peak_rss_bytes":kb("/proc/self/status","VmHWM:"),
      "private_resident_bytes":kb(p,"Private_Clean:").zip(kb(p,"Private_Dirty:")).map(|(a,b)|a+b)})
}
fn stress_frames() -> Result<(), String> {
    let pixels: Vec<u8> = (0..40_000_000u32)
        .map(|i| i.wrapping_mul(2654435761).rotate_left(i % 13) as u8)
        .collect();
    let mut conversation = crate::brain::Conversation::new("prueba", crate::brain::MODEL, true)
        .map_err(str::to_owned)?;
    for n in 0..crate::brain::STEPS {
        let (image, _) = crate::frame::encode(&pixels, 4000, 2500).map_err(str::to_owned)?;
        let body =
            crate::frame::mock_frame_round(&mut conversation, n, &image).map_err(str::to_owned)?;
        if body.len() > crate::brain::REQUEST_LIMIT {
            return Err("Solicitud sintética fuera de límite".into());
        }
    }
    Ok(())
}
pub fn run(manifest: &Path, out: &Path, frames: bool) -> Result<(), String> {
    let start = Instant::now();
    let reader = fs::File::open(manifest).map_err(|e| e.to_string())?;
    let samples: Vec<Sample> =
        serde_json::from_reader(reader.take(512 * 1024)).map_err(|e| e.to_string())?;
    if samples.is_empty() || samples.len() > 100 {
        return Err("Manifiesto vacío o demasiado grande".into());
    }
    let mut engine = Engine::load().map_err(str::to_owned)?;
    let load_ms = start.elapsed().as_secs_f64() * 1000.;
    let loaded_memory = memory();
    // Synthetic in-memory SQLite in the same process as ASR and frame stress.
    // Never opens the real user database, even in GUI replay.
    let mut synthetic_db =
        crate::memory::Store::open(Path::new(":memory:")).map_err(str::to_owned)?;
    synthetic_db.set_enabled(true).map_err(str::to_owned)?;
    for i in 0..64 {
        synthetic_db
            .save_turn(
                &format!("Proyecto sintético {i}"),
                "Estado de prueba local, sin contenido real.",
            )
            .map_err(str::to_owned)?;
    }
    for i in 0..24 {
        synthetic_db
            .remember(
                crate::memory::FactKind::Project,
                &format!("Proyecto de banco de pruebas {i}"),
            )
            .map_err(str::to_owned)?;
    }
    let _ = synthetic_db
        .selective("proyecto sintético")
        .map_err(str::to_owned)?;

    // Intentionally keep the ASR and a synthetic worst-case graphical workload
    // resident together. This does not read the screen or send requests.
    let stress = frames.then(|| std::thread::spawn(stress_frames));
    let mut report = vec![];
    for sample in samples {
        let path = if sample.path.is_absolute() {
            sample.path
        } else {
            manifest
                .parent()
                .unwrap_or(Path::new("."))
                .join(sample.path)
        };
        let input = pcm(&path)?;
        let duration = input.len() as f64 / RATE as f64;
        engine.reset();
        let began = Instant::now();
        let mut output = vec![];
        let padding = RATE as usize * 2;
        let total = (input.len() + padding).div_ceil(FRAME);
        for i in 0..total {
            let mut frame = [0f32; FRAME];
            for (j, v) in frame.iter_mut().enumerate() {
                if let Some(s) = input.get(i * FRAME + j) {
                    *v = *s as f32 / 32768.;
                }
            }
            if let SegmentEvent::Closed(utterance) = engine.frame(&frame) {
                let before = Instant::now();
                let text = engine
                    .decode(&utterance.pcm, &sample.names)
                    .map_err(str::to_owned)?;
                let decode_ms = before.elapsed().as_secs_f64() * 1000.;
                let _ = synthetic_db
                    .selective("proyecto sintético")
                    .map_err(str::to_owned)?;
                let endpoint_ms =
                    (utterance.closed_at - utterance.last_voice_at) as f64 / RATE as f64 * 1000.;
                output.push(json!({"text":text,"decode_ms":decode_ms,
                    "vad_silence_ms":endpoint_ms,"estimated_vad_to_final_ms":endpoint_ms+decode_ms,
                    "closed_at_ms":utterance.closed_at as f64/RATE as f64*1000.,
                    "last_vad_voice_ms":utterance.last_voice_at as f64/RATE as f64*1000.,
                    "forced":utterance.forced,"memory":memory()}));
            }
        }
        let elapsed = began.elapsed().as_secs_f64();
        report.push(
            json!({"label":sample.label,"duration_s":duration,"processing_s":elapsed,
            "rtf":if duration>0.{elapsed/duration}else{0.},"segments":output,"memory":memory()}),
        );
    }
    if let Some(t) = stress {
        t.join().map_err(|_| "Error en prueba gráfica")??;
    }
    let report = json!({"platform":std::env::consts::OS,"model_load_ms":load_ms,
        "model_memory":loaded_memory,"memory":memory(),"concurrent_synthetic_frames":frames,"synthetic_sqlite":true,"samples":report});
    fs::write(
        out,
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(windows)]
pub fn gui_arguments() -> Option<(PathBuf, PathBuf, bool)> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_none_or(|v| v != "--asr-replay-gui") {
        return None;
    }
    if args.len() < 4 || args.len() > 5 {
        std::process::exit(2);
    }
    Some((
        PathBuf::from(&args[2]),
        PathBuf::from(&args[3]),
        args.get(4).is_some_and(|v| v == "--with-frames"),
    ))
}

pub fn command_line() -> Option<i32> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_none_or(|v| v != "--asr-replay") {
        return None;
    }
    if args.len() < 4 || args.len() > 5 {
        return Some(2);
    }
    let frames = args.get(4).is_some_and(|v| v == "--with-frames");
    match run(Path::new(&args[2]), Path::new(&args[3]), frames) {
        Ok(()) => Some(0),
        Err(e) => {
            eprintln!("{e}");
            Some(1)
        }
    }
}

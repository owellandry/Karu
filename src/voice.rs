//! WASAPI through CPAL; TinyASR/Silero entirely on-device.
//! Bounded callback queue; a discontinuity stops capture instead of splicing speech.
use crate::asr::{Engine, Resampler, SegmentEvent, FRAME};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample, StreamConfig,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender, TrySendError},
        Arc,
    },
    time::Duration,
};
pub enum Event {
    Ready,
    Speech,
    Command(String),
    Quiet,
    Error(&'static str),
}

fn capture<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    tx: SyncSender<[f32; FRAME]>,
    broken: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
) -> Result<cpal::Stream, &'static str>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    if channels == 0 || channels > 32 {
        return Err("Configuración de canales no compatible");
    }
    let mut resampler = Resampler::new(config.sample_rate.0).ok_or("Frecuencia no compatible")?;
    let mut frame = [0f32; FRAME];
    let mut pos = 0usize;
    let mut sum = 0f32;
    let mut channel = 0usize;
    let failed = broken.clone();
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                if cancelled.load(Ordering::Acquire) || broken.load(Ordering::Acquire) {
                    return;
                }
                for sample in data {
                    sum += sample.to_sample::<f32>();
                    channel += 1;
                    if channel == channels {
                        let mono = sum / channels as f32;
                        sum = 0.;
                        channel = 0;
                        resampler.push(mono, |value| {
                            frame[pos] = value;
                            pos += 1;
                            if pos == FRAME {
                                // Never block the system audio callback or grow a buffer without bound.
                                match tx.try_send(frame) {
                                    Ok(()) => {}
                                    Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                                        broken.store(true, Ordering::Release);
                                    }
                                }
                                pos = 0;
                            }
                        });
                        if broken.load(Ordering::Acquire) {
                            break;
                        }
                    }
                }
            },
            move |_| {
                failed.store(true, Ordering::Release);
            },
            None,
        )
        .map_err(|_| "No se pudo abrir el micrófono predeterminado")
}

pub fn listen(tx: SyncSender<Event>, cancel: Arc<AtomicBool>, names: Vec<String>) {
    let result = recognize(&tx, &cancel, &names);
    if !cancel.load(Ordering::Acquire) {
        let _ = tx.send(Event::Error(result.err().unwrap_or("Micrófono apagado")));
    }
}
fn recognize(
    tx: &SyncSender<Event>,
    cancel: &Arc<AtomicBool>,
    names: &[String],
) -> Result<(), &'static str> {
    let mut engine = Engine::load()?;
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("No hay micrófono predeterminado")?;
    let supported = device
        .default_input_config()
        .map_err(|_| "No se pudo consultar el micrófono")?;
    let config = StreamConfig::from(supported.clone());
    let (audio_tx, rx) = mpsc::sync_channel(64); // ~2 s / 128 KiB at 16 kHz mono.
    let broken = Arc::new(AtomicBool::new(false));
    macro_rules! build {
        ($kind:ty) => {
            capture::<$kind>(&device, &config, audio_tx, broken.clone(), cancel.clone())
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build!(f32),
        SampleFormat::F64 => build!(f64),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I8 => build!(i8),
        SampleFormat::I64 => build!(i64),
        SampleFormat::U8 => build!(u8),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U32 => build!(u32),
        SampleFormat::U64 => build!(u64),
        _ => Err("Formato de micrófono no compatible"),
    }?;
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    stream
        .play()
        .map_err(|_| "Revisa el micrófono y sus permisos")?;
    if tx.send(Event::Ready).is_err() {
        return Ok(());
    }
    while !cancel.load(Ordering::Acquire) {
        if broken.load(Ordering::Acquire) {
            return Err("Audio interrumpido · vuelve a activar Voz");
        }
        let frame = match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(frame) => frame,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Err("Entrada de audio cerrada"),
        };
        match engine.frame(&frame) {
            SegmentEvent::Speech => {
                let _ = tx.try_send(Event::Speech);
            }
            SegmentEvent::Quiet => {
                let _ = tx.try_send(Event::Quiet);
            }
            SegmentEvent::Closed(utt) => {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                let recognized = engine.decode(&utt.pcm, names);
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                if broken.load(Ordering::Acquire) {
                    return Err("Audio interrumpido · vuelve a activar Voz");
                }
                match recognized {
                    Ok(text) if !text.trim().is_empty() => {
                        // Deliver final text only. This is a draft, never an executable action.
                        if tx.send(Event::Command(text)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {
                        let _ = tx.try_send(Event::Quiet);
                    }
                    Err(msg) => return Err(msg),
                }
            }
            SegmentEvent::None => {}
        }
    }
    drop(stream);
    Ok(())
}

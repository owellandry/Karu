//! Native local TTS only. No SAPI recognition, no speech service, no XML or file
//! interpretation. The UI gates the microphone before invoking this worker.
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::PCWSTR,
    Win32::{Media::Speech::*, System::Com::*},
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::WaitForSingleObject,
};
pub static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static RESULT: Mutex<Option<Result<(), &'static str>>> = Mutex::new(None);
pub fn cancel() {
    STOP.store(true, Ordering::Release);
}
pub fn take() -> Option<Result<(), &'static str>> {
    RESULT.lock().unwrap_or_else(|e| e.into_inner()).take()
}
pub fn start(text: String) -> Result<(), &'static str> {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err("Ya hay respuesta hablada");
    }
    STOP.store(false, Ordering::Release);
    *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if std::thread::Builder::new()
        .name("karu-tts".into())
        .spawn(move || {
            let result = unsafe { play(&text) };
            *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            RUNNING.store(false, Ordering::Release);
        })
        .is_err()
    {
        RUNNING.store(false, Ordering::Release);
        return Err("No se pudo iniciar la voz de respuesta");
    }
    Ok(())
}
fn stopped() -> bool {
    STOP.load(Ordering::Acquire)
}
unsafe fn select_voice(voice: &ISpVoice) -> Result<(), &'static str> {
    let category: ISpObjectTokenCategory =
        CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| "No hay voces de Windows disponibles")?;
    category
        .SetId(SPCAT_VOICES, false)
        .map_err(|_| "No hay voces de Windows disponibles")?;
    // Microsoft classic installed voice; give Colombia, Mexico and Spain
    // priority, then any installed Microsoft voice. No custom/cloud provider.
    for attrs in [
        "Vendor=Microsoft;Language=240a",
        "Vendor=Microsoft;Language=80a",
        "Vendor=Microsoft;Language=c0a",
        "Vendor=Microsoft;Language=40a",
        "Vendor=Microsoft",
    ] {
        let req: Vec<u16> = attrs.encode_utf16().chain([0]).collect();
        if let Ok(tokens) = category.EnumTokens(PCWSTR(req.as_ptr()), PCWSTR::null()) {
            if let Ok(token) = tokens.Item(0) {
                if voice.SetVoice(&token).is_ok() {
                    return Ok(());
                }
            }
        }
    }
    Err("No hay una voz Microsoft instalada; instala una voz de Windows")
}
unsafe fn play(text: &str) -> Result<(), &'static str> {
    if stopped() {
        return Err("Respuesta hablada cancelada");
    }
    CoInitializeEx(None, COINIT_MULTITHREADED)
        .ok()
        .map_err(|_| "No se pudo inicializar TTS")?;
    let result = (|| {
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| "TTS de Windows no disponible")?;
        select_voice(&voice)?;
        if stopped() {
            return Err("Respuesta hablada cancelada");
        }
        let safe: Vec<u16> = text
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(380)
            .collect::<String>()
            .encode_utf16()
            .chain([0])
            .collect();
        if safe.len() <= 1 {
            return Ok(());
        }
        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
        voice
            .Speak(PCWSTR(safe.as_ptr()), flags, None)
            .map_err(|_| "No se pudo reproducir la respuesta")?;
        let event = voice.SpeakCompleteEvent();
        if event.is_invalid() {
            let _ = voice.Speak(PCWSTR::null(), flags, None);
            return Err("No se pudo comprobar el final de la voz");
        }
        let start = Instant::now();
        loop {
            if stopped() || start.elapsed() > Duration::from_secs(40) {
                // Purge asynchronously; wait for the completion signal before
                // letting UI re-open the mic. On failed purge, return error;
                // releasing the voice object also releases this output session.
                let _ = voice.Speak(PCWSTR::null(), flags, None);
                if WaitForSingleObject(event.0, 2000) != WAIT_OBJECT_0 {
                    return Err("No se pudo confirmar que terminó la reproducción; reactiva Voz manualmente");
                };
                return Err(if stopped() {
                    "Respuesta hablada cancelada"
                } else {
                    "Respuesta hablada agotó su tiempo"
                });
            }
            match WaitForSingleObject(event.0, 80) {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_TIMEOUT => {}
                _ => {
                    let _ = voice.Speak(PCWSTR::null(), flags, None);
                    return Err("No se pudo comprobar el final de la voz");
                }
            }
        }
    })();
    CoUninitialize();
    result
}

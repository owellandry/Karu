// SAPI runs inside Karu, on a separate COM apartment. No audio leaves this apartment.
use crate::bar::spanish;
use std::{
    sync::mpsc::SyncSender,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Interface, Result, PCWSTR},
    Win32::{Media::Speech::*, System::Com::*},
};

pub enum Event {
    Ready,
    Speech,
    Command(String),
    Quiet,
    Error(&'static str),
}

pub fn listen(tx: SyncSender<Event>, cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            let _ = tx.send(Event::Error("Error al iniciar voz"));
            return;
        }
        let result = recognize(&tx, &cancel);
        CoUninitialize();
        let _ = tx.send(result.unwrap_or(Event::Error("Revisa el micrófono y sus permisos")));
    }
}

unsafe fn recognize(
    tx: &SyncSender<Event>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Event> {
    let cat: ISpObjectTokenCategory =
        CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER)?;
    cat.SetId(SPCAT_RECOGNIZERS, false)?;
    let tokens = cat.EnumTokens(PCWSTR::null(), PCWSTR::null())?;
    let mut count = 0;
    tokens.GetCount(&mut count)?;
    let mut selected = None;
    for i in 0..count {
        let token = tokens.Item(i)?;
        let Ok(value) = token
            .OpenKey(w!("Attributes"))
            .and_then(|k| k.GetStringValue(w!("Language")))
        else {
            continue;
        };
        let lang = spanish(&value.to_string().unwrap_or_default());
        CoTaskMemFree(Some(value.0.cast()));
        if let Some(id) = lang {
            selected = Some((token, id));
            break;
        }
    }
    let Some((token, lang)) = selected else {
        return Ok(Event::Error("Falta voz SAPI en español"));
    };
    let recognizer: ISpRecognizer =
        CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
    recognizer.SetRecognizer(&token)?;
    recognizer.SetRecoState(SPRST_INACTIVE)?;
    let audio: ISpMMSysAudio = CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER)?;
    audio.SetDeviceId(u32::MAX)?;
    recognizer.SetInput(&audio, true)?;
    let context = recognizer.CreateRecoContext()?;
    context.SetNotifyWin32Event()?;
    // SAPI's SPFEI flag includes the two reserved bits.
    let mask = [
        SPEI_RESERVED1,
        SPEI_RESERVED2,
        SPEI_RECOGNITION,
        SPEI_FALSE_RECOGNITION,
        SPEI_SOUND_START,
        SPEI_PHRASE_START,
        SPEI_END_SR_STREAM,
        SPEI_START_SR_STREAM,
    ]
    .iter()
    .fold(0u64, |mask, id| mask | (1u64 << id.0));
    context.SetInterest(mask, mask)?;
    let grammar = context.CreateGrammar(1)?;
    grammar.ResetGrammar(lang)?;
    if grammar
        .LoadDictation(PCWSTR::null(), SPLO_STATIC)
        .and_then(|_| grammar.SetDictationState(SPRS_ACTIVE))
        .is_err()
    {
        return Ok(Event::Error("Dictado SAPI no disponible"));
    }
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Ok(Event::Error("Cancelado"));
    }
    recognizer.SetRecoState(SPRST_ACTIVE_ALWAYS)?;
    let started = Instant::now();
    let mut ready = false;
    let mut last = None;
    while !cancel.load(std::sync::atomic::Ordering::Acquire) {
        let mut event = SPEVENT::default();
        let mut fetched = 0;
        context.GetEvents(1, &mut event, &mut fetched)?;
        if fetched == 0 {
            if !ready && started.elapsed() > Duration::from_secs(5) {
                return Ok(Event::Error("Sin señal del micrófono"));
            }
            context.WaitForNotifyEvent(150)?;
            continue;
        }
        let kind = SPEVENTENUM(event._bitfield & 65535);
        if !ready {
            let _ = tx.try_send(Event::Ready);
            ready = true;
        }
        match kind {
            SPEI_END_SR_STREAM => return Ok(Event::Error("Entrada de audio cerrada")),
            SPEI_PHRASE_START => {
                let _ = tx.try_send(Event::Speech);
            }
            SPEI_RECOGNITION | SPEI_FALSE_RECOGNITION => {
                let mut action = None;
                if event.lParam.0 != 0 {
                    let result = ISpRecoResult::from_raw(event.lParam.0 as _);
                    if kind == SPEI_RECOGNITION {
                        let mut text = windows::core::PWSTR::null();
                        result.GetText(0, u32::MAX, true, &mut text, None)?;
                        if !text.is_null() {
                            action = text.to_string().ok().filter(|s| {
                                !s.trim().is_empty() && s.encode_utf16().count() <= 512
                            });
                            CoTaskMemFree(Some(text.0.cast()));
                        }
                    }
                }
                let key = (event.ulStreamNum, event.ullAudioStreamOffset);
                if let Some(a) = action.filter(|_| last != Some(key) || key.1 == 0) {
                    last = Some(key);
                    if tx.send(Event::Command(a)).is_err() {
                        break;
                    }
                } else {
                    let _ = tx.try_send(Event::Quiet);
                }
            }
            _ => {}
        }
    }
    Ok(Event::Error("Micrófono apagado"))
}

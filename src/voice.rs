// SAPI runs inside Karu, on a separate COM apartment. Only the UI may launch Chrome.
use crate::bar::spanish;
use std::{
    ptr::{null, null_mut},
    sync::mpsc::SyncSender,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Interface, Result, PCWSTR},
    Win32::{Media::Speech::*, System::Com::*},
};

pub enum Event {
    Ready,
    Chrome,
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
    let mask = (1u64 << 30) | (1u64 << 33) | (1u64 << 38) | (1u64 << 43);
    context.SetInterest(mask, mask)?;
    let grammar = context.CreateGrammar(1)?;
    grammar.ResetGrammar(lang)?;
    // Include explicit rejection alternatives to reduce forced matches.
    for (id, phrases) in [
        (
            1,
            &[
                "abre chrome",
                "abre google chrome",
                "abre crom",
                "abre crome",
                "abre gúgol crom",
            ][..],
        ),
        (
            2,
            &[
                "no abras chrome",
                "abre chrome en incógnito",
                "abre notas",
                "cancelar",
                "detente",
            ][..],
        ),
    ] {
        let mut rule = SPSTATEHANDLE::default();
        let name = if id == 1 { w!("chrome") } else { w!("reject") };
        grammar.GetRule(
            name,
            id,
            (SPRAF_TopLevel.0 | SPRAF_Dynamic.0) as u32,
            true,
            &mut rule,
        )?;
        for phrase in phrases {
            let text: Vec<_> = phrase.encode_utf16().chain([0]).collect();
            grammar.AddWordTransition(
                rule,
                SPSTATEHANDLE::default(),
                PCWSTR(text.as_ptr()),
                w!(" "),
                SPWT_LEXICAL,
                1.,
                null(),
            )?;
        }
    }
    grammar.Commit(0)?;
    grammar.SetRuleState(PCWSTR::null(), null_mut(), SPRS_ACTIVE)?;
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Ok(Event::Error("Cancelado"));
    }
    recognizer.SetRecoState(SPRST_ACTIVE)?;
    if tx.send(Event::Ready).is_err() {
        return Ok(Event::Error("Cancelado"));
    }
    let deadline = Instant::now() + Duration::from_secs(7);
    while Instant::now() < deadline && !cancel.load(std::sync::atomic::Ordering::Acquire) {
        context.WaitForNotifyEvent(40)?;
        let mut event = SPEVENT::default();
        let mut fetched = 0;
        context.GetEvents(1, &mut event, &mut fetched)?;
        if fetched == 0 {
            continue;
        }
        // Both selected event types transfer one COM reference to the caller.
        if event.lParam.0 == 0 {
            return Ok(Event::Error("No entendí la orden"));
        }
        let result = ISpRecoResult::from_raw(event.lParam.0 as _);
        if event._bitfield & 65535 == SPEI_RECOGNITION.0 {
            let p = result.GetPhrase()?;
            if !p.is_null() {
                let rule = &(*p).Base.Rule;
                let accept = crate::bar::accepted(rule.ulId, rule.Confidence);
                CoTaskMemFree(Some(p.cast()));
                if accept {
                    return Ok(Event::Chrome);
                }
            }
        }
        return Ok(Event::Error("No entendí · Di «abre Chrome»"));
    }
    Ok(Event::Error("Tiempo de escucha agotado"))
}

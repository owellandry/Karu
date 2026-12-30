use crate::bar::*;
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

thread_local! {
 static PHASE:Cell<Phase>=Cell::new(Phase::Idle);
 static HOVER:Cell<Hit>=Cell::new(Hit::None);
 static HOT:Cell<bool>=const{Cell::new(false)};
 static FONT:Cell<HFONT>=const{Cell::new(null_mut())};
 static TIMER:Cell<usize>=const{Cell::new(10)};
 static TASK_ID:Cell<u64>=const{Cell::new(0)};
 static AUTO:std::cell::RefCell<crate::voice_state::AutoSend>=std::cell::RefCell::new(crate::voice_state::AutoSend::default());
 static HELD_VOICE:Cell<bool>=const{Cell::new(false)};
 // Exclusive to --voice-auto-smoke.
 static AUTO_SMOKE:Cell<bool>=const{Cell::new(false)};
 static MOCK_BUSY:Cell<bool>=const{Cell::new(false)};
 static MOCK_FAIL:Cell<bool>=const{Cell::new(false)};
 static MOCK_SENDS:std::cell::RefCell<Vec<String>>=const{std::cell::RefCell::new(Vec::new())};

 static TASK_META:std::cell::RefCell<Option<TaskMeta>>=const{std::cell::RefCell::new(None)};
 static SPEECH_GATE:std::cell::RefCell<crate::session::SpeechGate>=std::cell::RefCell::new(crate::session::SpeechGate::default());
 static SPEECH_TEXT:std::cell::RefCell<Option<String>>=const{std::cell::RefCell::new(None)};
 static SPEECH_AT:Cell<Option<std::time::Instant>>=const{Cell::new(None)};

 static TASK_PROGRESS:std::cell::RefCell<Option<String>>=const{std::cell::RefCell::new(None)};
 static RESPONSE_OPEN:Cell<bool>=const{Cell::new(false)};
 static REMINDER_OPEN:Cell<bool>=const{Cell::new(false)};
 static RESPONSE_PAGE:Cell<usize>=const{Cell::new(0)};
 static RESPONSE:std::cell::RefCell<Vec<String>>=const{std::cell::RefCell::new(Vec::new())};
}
const PANEL_H: i32 = 142;
fn panel_offset() -> i32 {
    if RESPONSE_OPEN.get() {
        PANEL_H
    } else {
        0
    }
}
fn response_pages(text: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let mut page = String::new();
    for word in text.split_whitespace() {
        // Native drawing is bounded and pages are short enough for the panel.
        for ch in word.chars() {
            if page.chars().count() >= 180 {
                pages.push(std::mem::take(&mut page));
            }
            page.push(ch);
        }
        if page.chars().count() >= 179 {
            pages.push(std::mem::take(&mut page));
        } else {
            page.push(' ');
        }
    }
    if !page.trim().is_empty() {
        pages.push(page.trim().to_owned());
    }
    if pages.is_empty() {
        pages.push("Sin respuesta disponible.".into());
    }
    pages
}
unsafe fn resize_panel(h: HWND, open: bool) {
    let old = panel_offset();
    RESPONSE_OPEN.set(open);
    let new = panel_offset();
    if old != new {
        let s = scale(h);
        let px = |v: i32| (v as f32 * s).round() as i32;
        let mut r = RECT::default();
        GetWindowRect(h, &mut r);
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let mut y = r.top + px(old - new);
        if GetMonitorInfoW(monitor, &mut m) != 0 {
            y = y.max(m.rcWork.top);
        }
        SetWindowPos(
            h,
            HWND_TOPMOST,
            r.left,
            y,
            px(W),
            px(H + new),
            SWP_NOACTIVATE,
        );
        layout(h);
    }
    paint(h);
}
unsafe fn show_response(h: HWND, text: String) {
    REMINDER_OPEN.set(false);
    RESPONSE.with_borrow_mut(|p| *p = response_pages(&text));
    RESPONSE_PAGE.set(0);
    PHASE.set(Phase::Result("Respuesta disponible"));
    resize_panel(h, true);
}
unsafe fn clear_response(h: HWND) {
    RESPONSE.with_borrow_mut(|p| p.clear());
    RESPONSE_PAGE.set(0);
    resize_panel(h, false);
}
unsafe fn result_body(dc: HDC, s: f32, text: &str) {
    let px = |v: i32| (v as f32 * s).round() as i32;
    let font = font(px(13), false);
    let old = SelectObject(dc, font);
    SetTextColor(dc, 0xf3f3f3);
    SetBkMode(dc, TRANSPARENT as _);
    let mut rect = RECT {
        left: px(34),
        top: px(35),
        right: px(398),
        bottom: px(PANEL_H - 17),
    };
    let mut b = wide(text);
    DrawTextW(
        dc,
        b.as_mut_ptr(),
        -1,
        &mut rect,
        DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn scale(h: HWND) -> f32 {
    GetDpiForWindow(h).max(96) as f32 / 96.
}
unsafe fn font(size: i32, icons: bool) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        ANTIALIASED_QUALITY as _,
        0,
        if icons {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Segoe UI")
        },
    )
}
unsafe fn label(
    dc: HDC,
    s: f32,
    x: i32,
    y: i32,
    width: i32,
    size: i32,
    text: &str,
    color: u32,
    icon: bool,
    center: bool,
) {
    let px = |v: i32| (v as f32 * s).round() as i32;
    let f = font(px(size), icon);
    let old = SelectObject(dc, f);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as _);
    let mut r = RECT {
        left: px(x),
        top: px(y - 10),
        right: px(x + width),
        bottom: px(y + 10),
    };
    let mut buf = wide(text);
    DrawTextW(
        dc,
        buf.as_mut_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | if center { DT_CENTER } else { DT_LEFT },
    );
    SelectObject(dc, old);
    DeleteObject(f);
}
unsafe fn input(e: HWND) -> String {
    let mut buf = [0u16; 513];
    let n = GetWindowTextW(e, buf.as_mut_ptr(), 513);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

// One top-down, premultiplied BGRA surface. GDI text clears the alpha byte,
// so restore it only in the fully opaque content rectangles.
unsafe fn paint(h: HWND) {
    let e = GetDlgItem(h, 1);
    if e.is_null() || IsWindowVisible(h) == 0 {
        return;
    }
    let s = scale(h);
    let px = |v: i32| (v as f32 * s).round() as i32;
    let off = panel_offset();
    let row_offset = px(off) as usize;
    let (width, height) = (px(W), px(H) + px(off));
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as _,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return;
    }
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() {
        DeleteDC(dc);
        return;
    }
    let old = SelectObject(dc, bitmap);
    let phase = PHASE.get();
    let len = (width * height) as usize;
    let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), len);
    if off > 0 {
        for (i, pixel) in pixels[..row_offset * width as usize].iter_mut().enumerate() {
            let x = (i % width as usize) as f32 / s;
            let y = (i / width as usize) as f32 / s;
            let dx = x - x.clamp(36., W as f32 - 36.);
            let dy = y - y.clamp(24., off as f32 - 24.);
            if dx * dx + dy * dy <= 16. * 16. {
                *pixel = if dx * dx + dy * dy > 15. * 15. {
                    0xff45464a
                } else {
                    0xff222326
                };
            } else {
                *pixel = 0;
            }
        }
        RESPONSE.with_borrow(|pages| {
            if let Some(text) = pages.get(RESPONSE_PAGE.get().min(pages.len().saturating_sub(1))) {
                let header = format!(
                    "Respuesta {}/{} · siguiente",
                    RESPONSE_PAGE.get() + 1,
                    pages.len()
                );
                label(dc, s, 34, 22, 270, 12, &header, 0xbbc9e0, false, false);
                label(dc, s, 330, 22, 65, 12, "Cerrar ×", 0xbbc9e0, false, true);
                result_body(dc, s, text);
            }
        });
        SetViewportOrgEx(dc, 0, px(off), null_mut());
    }
    background(
        &mut pixels[row_offset * width as usize..],
        width as usize,
        s,
        phase.label().is_some()
            || TASK_PROGRESS.with_borrow(|p| p.is_some())
            || speech_active()
            || HELD_VOICE.get(),
        GetFocus() == e,
        HOVER.get(),
        listening(),
    );
    let status = TASK_PROGRESS
        .with_borrow(|p| p.clone())
        .or_else(|| speech_label().map(str::to_owned))
        .or_else(|| {
            HELD_VOICE
                .get()
                .then_some("Borrador retenido · Enter para enviar".to_owned())
        })
        .or_else(|| match phase {
            Phase::Listening if AUTO.with_borrow(|a| a.automatic()) => {
                Some("Voz de órdenes · autoenvío activo".into())
            }
            Phase::Listening => Some("Dictado manual · micrófono activo".into()),
            Phase::Hearing if AUTO.with_borrow(|a| a.automatic()) => Some("Dictando orden…".into()),
            _ => phase.label().map(str::to_owned),
        });
    if let Some(status) = status.as_ref() {
        label(dc, s, 104, 29, 224, 13, status, 0xeeeeee, false, true);
    }
    label(dc, s, 22, 29, 56, 11, "Ajustes", 0xe5e5e5, false, true);
    if input(e).is_empty() {
        label(
            dc,
            s,
            35,
            70,
            307,
            13,
            if agent::configured() {
                if settings::continuation() {
                    "¿Qué quieres hacer? · sesión Go"
                } else {
                    "¿Qué quieres hacer? · local/Go"
                }
            } else {
                "¿Qué quieres hacer? · local"
            },
            0xbebbb9,
            false,
            false,
        );
    } else {
        let save = SaveDC(dc);
        SetViewportOrgEx(dc, px(33), px(off + 60), null_mut());
        IntersectClipRect(dc, 0, 0, px(310), px(20));
        SendMessageW(e, WM_PRINTCLIENT, dc as _, PRF_CLIENT as _);
        RestoreDC(dc, save);
    }
    if GetFocus() == e {
        let mut pt = POINT::default();
        let (mut a, mut b) = (0u32, 0u32);
        SendMessageW(
            e,
            EM_GETSEL,
            &mut a as *mut _ as usize,
            &mut b as *mut _ as isize,
        );
        if a == b && GetCaretPos(&mut pt) != 0 {
            let x = px(33) + pt.x.clamp(0, px(308));
            let r = RECT {
                left: x,
                top: px(62),
                right: x + px(1),
                bottom: px(78),
            };
            FillRect(dc, &r, GetStockObject(WHITE_BRUSH).cast());
        }
    }
    {
        label(
            dc,
            s,
            MIC - 10,
            70,
            20,
            15,
            if listening() { "\u{e720}" } else { "\u{ec54}" },
            if listening() { 0xbdf597 } else { 0xf5f5f5 },
            true,
            true,
        );
    }
    label(
        dc,
        s,
        SEND - 9,
        70,
        18,
        14,
        "\u{e74a}",
        0x202020,
        true,
        true,
    );
    GdiFlush();
    let data = std::slice::from_raw_parts_mut(bits.cast::<u32>(), len);
    if off > 0 {
        for row in data
            .chunks_exact_mut(width as usize)
            .take(px(off - 12) as usize)
            .skip(px(14) as usize)
        {
            for p in &mut row[px(30) as usize..px(402) as usize] {
                *p |= 0xff000000;
            }
        }
    }
    for (x, y, r, b) in [(32, 59, 406, 81), (103, 19, 329, 39), (22, 20, 78, 39)] {
        if y == 19 && status.is_none() {
            continue;
        }
        for row in data
            .chunks_exact_mut(width as usize)
            .take(row_offset + px(b) as usize)
            .skip(row_offset + px(y) as usize)
        {
            for p in &mut row[px(x) as usize..px(r) as usize] {
                *p |= 0xff000000;
            }
        }
    }
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as _,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as _,
    };
    UpdateLayeredWindow(
        h,
        null_mut(),
        null(),
        &SIZE {
            cx: width,
            cy: height,
        },
        dc,
        &POINT::default(),
        0,
        &blend,
        ULW_ALPHA,
    );
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
unsafe fn layout(h: HWND) {
    let e = GetDlgItem(h, 1);
    let s = scale(h);
    let px = |v: i32| (v as f32 * s).round() as i32;
    let f = font(px(13), false);
    SendMessageW(e, WM_SETFONT, f as _, 0);
    let old = FONT.replace(f);
    if !old.is_null() {
        DeleteObject(old);
    }
    MoveWindow(e, px(33), px(panel_offset() + 60), px(310), px(20), 0);
}
use crate::voice_state::{
    control_for, AutoDecision, AutoToken, Control, Decision, Draft, Mailbox, Snapshot, Status,
    Transcript, VoicePermission,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};
struct Session {
    id: u64,
    bus: Arc<Mailbox>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
thread_local! {
    static SESSION:std::cell::RefCell<Option<Session>>=const{std::cell::RefCell::new(None)};
    static LIMITED:Cell<bool>=const{Cell::new(false)};
    static DRAFT:std::cell::RefCell<Draft>=std::cell::RefCell::new(Draft::default());
    static PROGRAM_EDIT:Cell<bool>=const{Cell::new(false)};
    static SUBMITTING:Cell<bool>=const{Cell::new(false)};
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
use crate::{
    agent, commands, discovery,
    session::{self, Mode, Route},
    settings, tts,
};
struct TaskMeta {
    goal: String,
    visual: bool,
}
fn task_busy() -> bool {
    TASK_ID.get() != 0
        || agent::BUSY.load(Ordering::Acquire)
        || (AUTO_SMOKE.get() && MOCK_BUSY.get())
}
unsafe fn auto_current(h: HWND, token: AutoToken, text: &str, go: bool) -> bool {
    IsWindowVisible(h) != 0
        && !task_busy()
        && input(GetDlgItem(h, 1)) == text
        && DRAFT.with_borrow(|d| d.matches_displayed(token.session, token.turn, text))
        && AUTO.with_borrow(|a| a.permits(token, go))
        && SESSION.with_borrow(|slot| {
            slot.as_ref()
                .is_some_and(|s| s.id == token.session && s.bus.can_submit(token.turn))
        })
}
unsafe fn cancel_task(h: HWND) {
    agent::STOP.store(true, Ordering::Release);
    if let Some((session, turn)) =
        SESSION.with_borrow(|s| s.as_ref().map(|s| (s.id, s.bus.discard_pending())))
    {
        AUTO.with_borrow_mut(|a| a.cancel_through(session, turn));
        DRAFT.with_borrow_mut(|d| d.discard(session, turn));
    }
    if DRAFT.with_borrow(|d| d.is_voice()) {
        clear_draft(h);
    }
    phase(h, Phase::Result("Cancelando tarea…"));
}
unsafe fn hold_busy_turns() {
    if let Some((session, turn)) =
        SESSION.with_borrow(|s| s.as_ref().map(|s| (s.id, s.bus.latest_started())))
    {
        AUTO.with_borrow_mut(|a| a.task_finished(session, turn, Instant::now()));
    }
}

fn speech_active() -> bool {
    SPEECH_GATE.with_borrow(|g| g.active())
}
fn speech_label() -> Option<&'static str> {
    SPEECH_GATE.with_borrow(|g| {
        if g.waiting() {
            Some("Preparando voz · micrófono cerrado")
        } else if g.speaking() {
            Some("Karu hablando · F8/Esc para parar")
        } else if g.cooling() {
            Some(if g.resume {
                "Reanudando escucha…"
            } else {
                "Finalizando voz…"
            })
        } else {
            None
        }
    })
}
unsafe fn queue_speech(h: HWND, text: String) {
    if !settings::tts_enabled()
        || !session::safe_context(&text)
        || IsWindowVisible(h) == 0
        || speech_active()
    {
        return;
    }
    if !SPEECH_GATE.with_borrow_mut(|g| g.begin(listening())) {
        return;
    }
    if SetTimer(h, 7, 60, None) == 0 {
        SPEECH_GATE.with_borrow_mut(|g| {
            g.finished();
            g.release(false);
        });
        return;
    }
    SPEECH_TEXT.replace(Some(session::truncate(&text, 700)));
    SPEECH_AT.set(Some(Instant::now()));
    if listening() {
        close_capture(h, "Micrófono cerrado para respuesta hablada", true);
    }
    // The task's hotkey was released before entering this cycle.
    RegisterHotKey(h, 4, MOD_NOREPEAT, VK_F8 as _);
    paint(h);
}
unsafe fn stop_speech(h: HWND, resume: bool) {
    if !speech_active() {
        return;
    }
    if !resume {
        SPEECH_GATE.with_borrow_mut(|g| g.resume = false);
    }
    tts::cancel();
    if SPEECH_GATE.with_borrow(|g| g.waiting()) {
        SPEECH_TEXT.take();
        SPEECH_GATE.with_borrow_mut(|g| g.finished());
        SPEECH_AT.set(Some(Instant::now()));
    }
    paint(h);
}
unsafe fn speech_tick(h: HWND) {
    if SUBMITTING.get() {
        return;
    }
    if SPEECH_GATE.with_borrow(|g| g.waiting()) {
        if SPEECH_AT
            .get()
            .is_some_and(|t| t.elapsed() > std::time::Duration::from_secs(6))
        {
            SPEECH_GATE.with_borrow_mut(|g| {
                g.resume = false;
                g.finished();
            });
            SPEECH_TEXT.take();
            SPEECH_AT.set(Some(Instant::now()));
            phase(h, Phase::Result("No se cerró la captura · reactiva Voz"));
            return;
        }
        if SPEECH_GATE.with_borrow_mut(|g| g.may_speak(ACTIVE.load(Ordering::Acquire))) {
            let text = SPEECH_TEXT.take().unwrap_or_default();
            if let Err(e) = tts::start(text) {
                SPEECH_GATE.with_borrow_mut(|g| g.finished());
                SPEECH_AT.set(Some(Instant::now()));
                phase(h, Phase::Result(e));
            } else {
                paint(h);
            }
        }
    } else if SPEECH_GATE.with_borrow(|g| g.speaking()) && !tts::RUNNING.load(Ordering::Acquire) {
        if let Some(result) = tts::take() {
            if let Err(e) = result {
                if e.contains("No se pudo confirmar") || e.contains("comprobar el final") {
                    SPEECH_GATE.with_borrow_mut(|g| g.resume = false);
                }
                phase(h, Phase::Result(e));
            }
        }
        SPEECH_GATE.with_borrow_mut(|g| g.finished());
        SPEECH_AT.set(Some(Instant::now()));
        paint(h);
    } else if SPEECH_GATE.with_borrow(|g| g.cooling())
        && SPEECH_AT
            .get()
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(350))
    {
        let resume = SPEECH_GATE.with_borrow_mut(|g| g.release(IsWindowVisible(h) != 0));
        SPEECH_AT.set(None);
        KillTimer(h, 7);
        if TASK_ID.get() == 0 {
            UnregisterHotKey(h, 4);
        }
        if resume && !listening() {
            listen(h);
        } else {
            paint(h);
        }
    }
}
unsafe fn open_settings(h: HWND) {
    if task_busy() || SUBMITTING.replace(true) {
        return;
    }
    let _guard = SubmitGuard;
    // Settings is not a spoken command. Close the generation without losing
    // the visible draft (e.g. memory/reminder text).
    if speech_active() {
        stop_speech(h, false);
    }
    let was_listening = listening();
    if was_listening {
        close_capture(h, "Ajustes · micrófono cerrado", true);
    }
    let current = input(GetDlgItem(h, 1));
    let previous = settings::current_voice_mode();
    if let Some(mut result) = settings::menu(h, &current) {
        if settings::current_voice_mode() != previous && DRAFT.with_borrow(|d| d.is_voice()) {
            clear_draft(h);
        }
        if result.clear_input {
            clear_draft(h);
        }
        if !settings::tts_enabled() {
            stop_speech(h, false);
        }
        if was_listening {
            result
                .text
                .push_str(" Voz apagada; vuelve a activarla cuando quieras.");
        }
        show_response(h, result.text);
    } else if was_listening {
        phase(h, Phase::Result("Ajustes cerrados · reactiva Voz"));
    }
}
unsafe fn due_reminder(h: HWND) {
    if SUBMITTING.get()
        || TASK_ID.get() != 0
        || agent::BUSY.load(Ordering::Acquire)
        || speech_active()
    {
        return;
    }
    if let Ok(Some(task)) = settings::claim_due() {
        ShowWindow(h, SW_SHOWNOACTIVATE);
        let text = format!("Recordatorio local r{}: {}", task.id, task.label);
        if REMINDER_OPEN.get() && RESPONSE_OPEN.get() {
            RESPONSE.with_borrow_mut(|pages| pages.extend(response_pages(&text)));
            paint(h);
        } else {
            show_response(h, text);
            REMINDER_OPEN.set(true);
        }
        if IsWindowVisible(h) != 0 {
            let _ = settings::complete_due(&task);
        }
    }
}

fn listening() -> bool {
    SESSION.with_borrow(|s| s.is_some())
}
unsafe fn phase(h: HWND, next: Phase) {
    PHASE.set(next);
    KillTimer(h, 3);
    if matches!(next, Phase::Result(_)) && listening() && !agent::BUSY.load(Ordering::Acquire) {
        SetTimer(h, 3, 2200, None);
    }
    paint(h);
}
unsafe fn close_capture(h: HWND, msg: &'static str, preserve_draft: bool) {
    KillTimer(h, TIMER.get());
    SESSION.take();
    AUTO.with_borrow_mut(|a| a.stop());
    if !preserve_draft && DRAFT.with_borrow(|d| d.is_voice()) {
        clear_draft(h);
    }
    DRAFT.with_borrow_mut(|d| d.stop());
    phase(h, Phase::Result(msg));
}
unsafe fn mute(h: HWND, msg: &'static str) {
    close_capture(h, msg, false);
}
unsafe fn listen(h: HWND) {
    if SUBMITTING.get() {
        return;
    }
    if speech_active() {
        let resume = SPEECH_GATE.with_borrow_mut(|g| {
            g.resume = !g.resume;
            g.resume
        });
        stop_speech(h, resume);
        return;
    }
    if listening() {
        mute(h, "Micrófono apagado");
        return;
    }
    if !LIMITED.get() {
        phase(h, Phase::Result("No se pudo limitar la memoria"));
        return;
    }
    if ACTIVE.swap(true, Ordering::AcqRel) {
        phase(h, Phase::Result("Cerrando micrófono…"));
        return;
    }
    let mode = {
        SUBMITTING.set(true);
        let _guard = SubmitGuard;
        settings::resolve_voice_mode(h)
    };
    if IsWindow(h) == 0 || IsWindowVisible(h) == 0 {
        ACTIVE.store(false, Ordering::Release);
        return;
    }
    let vocabulary = commands::voice_context(&catalog());
    let bus = Arc::new(Mailbox::default());
    let cancel = Arc::new(AtomicBool::new(false));
    let id = TIMER.get().wrapping_add(1);
    TIMER.set(id);
    SESSION.replace(Some(Session {
        id: id as u64,
        bus: bus.clone(),
        cancel: cancel.clone(),
    }));
    DRAFT.with_borrow_mut(|d| d.start(id as u64));
    AUTO.with_borrow_mut(|a| a.start(id as u64, mode));
    if SetTimer(h, id, 40, None) == 0
        || std::thread::Builder::new()
            .name("voz".into())
            .spawn(move || {
                crate::voice::listen(bus, cancel, vocabulary);
                ACTIVE.store(false, Ordering::Release);
            })
            .is_err()
    {
        ACTIVE.store(false, Ordering::Release);
        mute(h, "No se pudo iniciar la voz");
        return;
    }
    phase(h, Phase::Starting);
}
unsafe fn poll(h: HWND) {
    // A modal confirmation can pump WM_TIMER. Keep only the worker's latest
    // result until the dialog returns: never replace the text being confirmed.
    if SUBMITTING.get() {
        return;
    }
    let snapshot = SESSION.with_borrow(|slot| {
        let session = slot.as_ref()?;
        Some((session.id, session.bus.take()?))
    });
    let Some((
        session,
        Snapshot {
            status,
            latest_started,
            transcript,
            control,
        },
    )) = snapshot
    else {
        return;
    };
    if control.is_some_and(|c| c.kind == Control::Mute) {
        mute(h, "Micrófono apagado");
        return;
    }
    let busy = task_busy();
    if let Some(c) = control.filter(|c| c.kind == Control::Cancel) {
        AUTO.with_borrow_mut(|a| a.cancel_through(session, c.turn));
        DRAFT.with_borrow_mut(|d| d.discard(session, c.turn));
        if busy {
            agent::STOP.store(true, Ordering::Release);
        }
        if DRAFT.with_borrow(|d| d.is_voice()) {
            clear_draft(h);
        }
        phase(h, Phase::Result("Orden de voz cancelada"));
    }
    if let Status::Error(msg) = status {
        mute(h, msg);
        return;
    }

    if let Some(t) = transcript {
        dictate(h, session, latest_started, t);
        return;
    }
    if control.is_none() {
        match status {
            Status::Ready => phase(h, Phase::Listening),
            Status::Hearing => phase(h, Phase::Hearing),
            _ => {}
        }
    }
}
static APPS: std::sync::OnceLock<Arc<commands::Catalog>> = std::sync::OnceLock::new();
fn catalog() -> Arc<commands::Catalog> {
    APPS.get().cloned().unwrap_or_default()
}
unsafe fn set_editor(h: HWND, text: &str) {
    // SetWindowTextW synchronously triggers EN_CHANGE; distinguish our own
    // updates from actual typing, paste, undo, or deletion by the user.
    PROGRAM_EDIT.set(true);
    SetWindowTextW(GetDlgItem(h, 1), wide(text).as_ptr());
    PROGRAM_EDIT.set(false);
}
unsafe fn clear_draft(h: HWND) {
    HELD_VOICE.set(false);
    DRAFT.with_borrow_mut(|d| d.clear());
    set_editor(h, "");
}
unsafe fn dictate(h: HWND, session: u64, latest_started: u64, t: Transcript) {
    let e = GetDlgItem(h, 1);
    let current = input(e);
    let onset = t.started_at;
    let decision = DRAFT.with_borrow_mut(|d| d.receive(session, latest_started, t, &current));
    match decision {
        Decision::Replace { turn, text } => {
            HELD_VOICE.set(false);
            set_editor(h, &text);
            SendMessageW(e, EM_SETSEL, usize::MAX, -1);
            let visible = input(e) == text && IsWindowVisible(h) != 0;
            if visible {
                DRAFT.with_borrow_mut(|d| d.displayed(session, turn, text.clone(), Instant::now()));
                let decision = AUTO.with_borrow_mut(|a| {
                    a.displayed_final(
                        session,
                        turn,
                        latest_started,
                        onset,
                        &text,
                        true,
                        task_busy(),
                    )
                });
                match decision {
                    AutoDecision::Send(token) => {
                        phase(h, Phase::Result("Orden final · enviando…"));
                        submit_mode(h, false, Mode::Auto, Some(token));
                    }
                    AutoDecision::HeldBusy => {
                        HELD_VOICE.set(true);
                        phase(h, Phase::Result("Tarea ocupada · borrador retenido"));
                    }
                    AutoDecision::Superseded => {
                        phase(h, Phase::Result("Nueva voz detectada · esperando final"))
                    }
                    _ => phase(h, Phase::Result("Dictado actualizado · Enter para enviar")),
                }
            } else {
                let _ = AUTO.with_borrow_mut(|a| {
                    a.displayed_final(
                        session,
                        turn,
                        latest_started,
                        onset,
                        &text,
                        false,
                        task_busy(),
                    )
                });
                DRAFT.with_borrow_mut(|d| d.manual(&input(e)));
            }
        }
        Decision::Confirm { draft } => {
            if IsWindowVisible(h) != 0 && input(e) == draft {
                submit(h, false);
            } else {
                phase(h, Phase::Result("Revisa la orden antes de enviar"));
            }
        }
        Decision::RefuseConfirmation => {
            phase(h, Phase::Result("Revisa la frase actual · Enter o redicta"))
        }
        Decision::KeepManual => phase(
            h,
            Phase::Result("Texto manual protegido · borra para dictar"),
        ),
        Decision::Ignore => {}
    }
}
unsafe fn escape(h: HWND) {
    if speech_active() {
        stop_speech(h, true);
        if task_busy() {
            cancel_task(h);
        }
        return;
    }
    if task_busy() {
        cancel_task(h);
        return;
    }
    if listening() {
        mute(h, "Micrófono apagado");
    } else if HOT.get() {
        ShowWindow(h, SW_HIDE);
    } else {
        DestroyWindow(h);
    }
}
struct SubmitGuard;
impl Drop for SubmitGuard {
    fn drop(&mut self) {
        SUBMITTING.set(false);
    }
}
unsafe fn submit(h: HWND, visual: bool) {
    submit_mode(h, visual, Mode::Auto, None);
}
unsafe fn submit_mode(h: HWND, visual: bool, mode: Mode, automatic: Option<AutoToken>) {
    if SUBMITTING.replace(true) {
        return;
    }
    let _guard = SubmitGuard;
    let text = input(GetDlgItem(h, 1));
    if text.trim().is_empty() {
        phase(h, Phase::Result("Escribe o dicta una petición"));
        return;
    }
    if automatic.is_none() {
        if let Some(control) = control_for(&text) {
            match control {
                Control::Mute => mute(h, "Micrófono apagado"),
                Control::Cancel => cancel_task(h),
            }
            clear_draft(h);
            return;
        }
    }
    if task_busy() {
        if automatic.is_some() {
            HELD_VOICE.set(true);
        }
        phase(h, Phase::Result("Tarea en curso · conserva tu borrador"));
        return;
    }
    if automatic.is_some_and(|token| !auto_current(h, token, &text, false)) {
        HELD_VOICE.set(true);
        phase(h, Phase::Result("Orden retenida · revisa el texto"));
        return;
    }
    let normalized = commands::normalize(&text);
    if let Some(control) = control_for(&text) {
        match control {
            Control::Mute => mute(h, "Micrófono apagado"),
            Control::Cancel => cancel_task(h),
        }
        clear_draft(h);
        return;
    }
    if normalized == "confirma esta orden" {
        phase(h, Phase::Result("No hay orden nueva que enviar"));
        return;
    }
    if AUTO_SMOKE.get() {
        if let Some(token) = automatic {
            if AUTO.with_borrow_mut(|a| a.claim(token, false)) {
                MOCK_SENDS.with_borrow_mut(|s| s.push(text));
                if !MOCK_FAIL.get() {
                    clear_draft(h);
                } else {
                    show_response(h, "Fallo de transporte simulado · sin reintento".into());
                }
            }
        }
        return;
    }
    let apps = catalog();
    let route = session::route(&apps, &text, mode, visual, agent::configured());
    if route == Route::NeedGo {
        if automatic.is_some() {
            HELD_VOICE.set(true);
        }
        phase(h, Phase::Result("Configura Go para esta tarea"));
        return;
    }
    if route == Route::Ambiguous {
        if automatic.is_some() {
            HELD_VOICE.set(true);
        }
        phase(h, Phase::Result("Nombre ambiguo · revisa la petición"));
        return;
    }
    if !LIMITED.get() {
        phase(h, Phase::Result("Sin límite de memoria"));
        return;
    }
    let use_go = route == Route::Go;
    if automatic.is_some_and(|token| !auto_current(h, token, &text, use_go)) {
        HELD_VOICE.set(true);
        phase(h, Phase::Result("Go no autorizado para autoenvío · Enter"));
        return;
    }
    let selected = if visual {
        match crate::vision::Window::current() {
            Ok(win) => Some(win.token),
            Err(e) => {
                show_response(h, e.into());
                return;
            }
        }
    } else {
        None
    };
    let basic = if use_go {
        if automatic.is_some() {
            settings::cached_basic_scope()
        } else {
            settings::basic_scope(h)
        }
    } else {
        false
    };
    // If playback is active, stop it before registering F8 for the new task.
    if speech_active() {
        stop_speech(h, true);
        UnregisterHotKey(h, 4);
    }
    // Retrieve only before a Go task; visual tasks never use conversation/memory.
    let context = if use_go && automatic.is_some() {
        settings::automatic_context()
    } else if use_go {
        match settings::context(h, &text, visual) {
            Ok(v) => v,
            Err(e) => {
                show_response(h, e.into());
                return;
            }
        }
    } else {
        String::new()
    };
    let selection = match route {
        Route::Local(target) => Some((normalized.clone(), target)),
        Route::LocalLookup => {
            if automatic.is_some() {
                HELD_VOICE.set(true);
                phase(h, Phase::Result("Revisa coincidencia local · Enter"));
                return;
            }
            if let Some((name, target)) = commands::suggest(&apps, &text) {
                let question = format!("Texto: {text}\n\n¿Querías abrir {name} localmente?");
                if MessageBoxW(
                    h,
                    wide(&question).as_ptr(),
                    w!("Confirmar aplicación descubierta"),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                ) == IDYES
                {
                    Some((name.to_owned(), target.clone()))
                } else {
                    None
                }
            } else {
                phase(h, Phase::Result("Sin coincidencia local · configura Go"));
                None
            }
        }
        _ => None,
    };
    if !use_go && selection.is_none() {
        return;
    }
    if let Some((name, target)) = &selection {
        if crate::scope::risky_app(target) {
            if automatic.is_some() {
                HELD_VOICE.set(true);
                phase(h, Phase::Result("Apertura sensible · Enter para revisar"));
                return;
            }
            let question = format!(
                "¿Confirmas abrir esta aplicación o perfil que requiere revisión?\n\n{name}\n{}",
                target.exe.display()
            );
            if MessageBoxW(
                h,
                wide(&question).as_ptr(),
                w!("Karu · Apertura revisada"),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            ) != IDYES
            {
                return;
            }
        }
    }
    if RegisterHotKey(h, 4, MOD_NOREPEAT, VK_F8 as _) == 0 {
        phase(h, Phase::Result("F8 ocupado. No se inició la tarea"));
        return;
    }
    if SetTimer(h, 6, 80, None) == 0 {
        UnregisterHotKey(h, 4);
        phase(h, Phase::Result("No se pudo iniciar el monitor de tarea"));
        return;
    }
    if let Some(token) = automatic {
        if !auto_current(h, token, &text, use_go)
            || !AUTO.with_borrow_mut(|a| a.claim(token, use_go))
        {
            KillTimer(h, 6);
            UnregisterHotKey(h, 4);
            HELD_VOICE.set(true);
            phase(
                h,
                Phase::Result("Orden retenida · llegó voz nueva o cancelación"),
            );
            return;
        }
    }
    let result = if use_go {
        agent::start(
            text.clone(),
            visual,
            apps,
            context,
            settings::enabled(),
            basic,
            selected,
        )
    } else if let Some((name, target)) = selection {
        agent::start_local(name, target, settings::enabled())
    } else {
        Err("No hay destino local")
    };
    match result {
        Ok(id) => {
            TASK_ID.set(id);
            TASK_META.replace(Some(TaskMeta { goal: text, visual }));
            TASK_PROGRESS.with_borrow_mut(|p| *p = Some("Preparando tarea…".into()));
            clear_response(h);
            clear_draft(h);
            phase(
                h,
                Phase::Result(if use_go {
                    "Go · F8 para detener"
                } else {
                    "Local · F8 para detener"
                }),
            );
        }
        Err(msg) => {
            if automatic.is_some() {
                HELD_VOICE.set(true);
            }
            KillTimer(h, 6);
            UnregisterHotKey(h, 4);
            show_response(h, msg.into());
        }
    }
}
unsafe fn target(h: HWND, l: LPARAM) -> Hit {
    let s = scale(h);
    hit(
        ((l as i16) as f32 / s).floor() as i32,
        ((l >> 16) as i16 as f32 / s).floor() as i32 - panel_offset(),
    )
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            SetTextColor(w as _, 0xf6f6f6);
            SetBkColor(w as _, 0x262322);
            SetDCBrushColor(w as _, 0x262322);
            return GetStockObject(DC_BRUSH) as _;
        }
        WM_HOTKEY if w == 4 => {
            if speech_active() {
                stop_speech(h, true);
            }
            if task_busy() {
                cancel_task(h);
            }
        }
        WM_HOTKEY if w == 5 => {
            submit(h, true);
        }
        WM_HOTKEY if w == 2 => {
            ShowWindow(h, SW_SHOW);
            SetForegroundWindow(h);
            SetFocus(GetDlgItem(h, 1));
            listen(h);
        }
        WM_HOTKEY => {
            if IsWindowVisible(h) != 0 {
                stop_speech(h, false);
                if listening() {
                    mute(h, "Micrófono apagado");
                }
                ShowWindow(h, SW_HIDE);
            } else {
                ShowWindow(h, SW_SHOW);
                SetForegroundWindow(h);
                SetFocus(GetDlgItem(h, 1));
                paint(h);
            }
        }
        WM_LBUTTONDOWN => {
            let s = scale(h);
            let x = (l as i16 as f32 / s).floor() as i32;
            let y = ((l >> 16) as i16 as f32 / s).floor() as i32;
            if RESPONSE_OPEN.get() && y < panel_offset() {
                if y < 36 && x >= 315 {
                    resize_panel(h, false);
                } else {
                    let len = RESPONSE.with_borrow(|p| p.len().max(1));
                    RESPONSE_PAGE.set((RESPONSE_PAGE.get() + 1) % len);
                    paint(h);
                }
            } else if !RESPONSE_OPEN.get()
                && (91..342).contains(&x)
                && (15..44).contains(&y)
                && RESPONSE.with_borrow(|p| !p.is_empty())
            {
                resize_panel(h, true);
            } else {
                match target(h, l) {
                    Hit::None => {
                        SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as _, 0);
                    }
                    Hit::Mic => listen(h),
                    Hit::Action => submit(h, false),
                    Hit::Settings => open_settings(h),
                }
            }
        }
        WM_RBUTTONUP => open_settings(h),
        WM_MOUSEMOVE => {
            let t = target(h, l);
            if t != HOVER.replace(t) {
                paint(h);
            }
            SetCursor(LoadCursorW(
                null_mut(),
                if t == Hit::None { IDC_ARROW } else { IDC_HAND },
            ));
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
        }
        0x02a3 => {
            HOVER.set(Hit::None);
            paint(h);
        }
        WM_TIMER if w == 6 => {
            if let Some(update) = agent::take_update(TASK_ID.get()) {
                match update {
                    agent::Update::Progress(msg) => {
                        TASK_PROGRESS.with_borrow_mut(|p| *p = Some(msg));
                        paint(h);
                    }
                    agent::Update::Finished(done) => {
                        hold_busy_turns();
                        TASK_PROGRESS.with_borrow_mut(|p| *p = None);
                        KillTimer(h, 6);
                        UnregisterHotKey(h, 4);
                        TASK_ID.set(0);
                        let mut display = done.display;
                        if let Some(meta) = TASK_META.take() {
                            if done.completed {
                                if settings::record(&meta.goal, &display, meta.visual).is_err() {
                                    display.push_str(" · No se pudo guardar el turno local.");
                                }
                            }
                        }
                        show_response(h, display);
                        if let Some(text) = done.speech {
                            queue_speech(h, text);
                        }
                    }
                }
            }
        }
        WM_TIMER if w == 7 => speech_tick(h),
        WM_TIMER if w == 8 => due_reminder(h),
        WM_TIMER if w == 3 => {
            KillTimer(h, 3);
            if listening() {
                phase(h, Phase::Listening);
            }
        }
        WM_TIMER if w == TIMER.get() => poll(h),
        WM_DPICHANGED => {
            let rect = &*(l as *const RECT);
            let s = scale(h);
            SetWindowPos(
                h,
                HWND_TOPMOST,
                rect.left,
                rect.top,
                (W as f32 * s).round() as _,
                ((H + panel_offset()) as f32 * s).round() as _,
                SWP_NOACTIVATE,
            );
            layout(h);
            paint(h);
        }
        WM_COMMAND if w & 65535 == 1 => {
            if (w >> 16) == EN_CHANGE as usize && !PROGRAM_EDIT.get() {
                HELD_VOICE.set(false);
                DRAFT.with_borrow_mut(|d| d.manual(&input(GetDlgItem(h, 1))));
                PHASE.set(if listening() {
                    Phase::Listening
                } else {
                    Phase::Idle
                });
            }
            PostMessageW(h, WM_APP, 0, 0);
        }
        WM_APP => paint(h),
        WM_DESTROY => {
            tts::cancel();
            KillTimer(h, 7);
            KillTimer(h, 8);
            agent::STOP.store(true, Ordering::Release);
            UnregisterHotKey(h, 4);
            UnregisterHotKey(h, 5);
            SESSION.take();
            DRAFT.with_borrow_mut(|d| d.stop());
            AUTO.with_borrow_mut(|a| a.stop());
            UnregisterHotKey(h, 2);
            UnregisterHotKey(h, 1);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

unsafe fn draft_smoke(h: HWND) -> bool {
    let e = GetDlgItem(h, 1);
    let session = 42;
    DRAFT.with_borrow_mut(|d| d.start(session));
    for (turn, text) in [
        (1, "primera frase"),
        (2, "segunda frase"),
        (3, "tercera frase"),
    ] {
        dictate(
            h,
            session,
            turn,
            Transcript {
                turn,
                started_at: Some(Instant::now()),
                text: text.into(),
            },
        );
        if input(e) != text {
            return false;
        }
    }
    // Assert the confirmation is bound to the actual displayed third phrase.
    // Do not call the launcher in this smoke.
    let confirmed = DRAFT.with_borrow_mut(|d| {
        d.receive(
            session,
            4,
            Transcript {
                turn: 4,
                started_at: Some(Instant::now()),
                text: "confirma esta orden".into(),
            },
            &input(e),
        )
    });
    if confirmed
        != (Decision::Confirm {
            draft: "tercera frase".into(),
        })
    {
        return false;
    }
    // This is deliberately NOT set_editor: Win32 must notify a manual edit.
    SetWindowTextW(e, w!("texto manual"));
    dictate(
        h,
        session,
        5,
        Transcript {
            turn: 5,
            started_at: Some(Instant::now()),
            text: "cuarta frase".into(),
        },
    );
    if input(e) != "texto manual" {
        return false;
    }
    SetWindowTextW(e, w!(""));
    dictate(
        h,
        session,
        6,
        Transcript {
            turn: 6,
            started_at: Some(Instant::now()),
            text: "quinta frase".into(),
        },
    );
    if input(e) != "quinta frase" {
        return false;
    }
    DRAFT.with_borrow_mut(|d| d.stop());
    dictate(
        h,
        session,
        7,
        Transcript {
            turn: 7,
            started_at: Some(Instant::now()),
            text: "resultado viejo".into(),
        },
    );
    input(e) == "quinta frase"
}

/// Native editor + actual auto-submit entrypoint, injected mailbox and fake
/// transport. No microphone, third-party app or Go/network request.
unsafe fn auto_smoke(h: HWND) -> bool {
    AUTO_SMOKE.set(true);
    let mut bus = Arc::new(Mailbox::default());
    let install = |id, permission, mailbox: Arc<Mailbox>| {
        SESSION.replace(Some(Session {
            id,
            bus: mailbox,
            cancel: Arc::new(AtomicBool::new(false)),
        }));
        DRAFT.with_borrow_mut(|d| d.start(id));
        AUTO.with_borrow_mut(|a| a.start(id, permission));
    };
    install(100, VoicePermission::orders(true), bus.clone());
    let e = GetDlgItem(h, 1);
    let finish = |bus: &Mailbox, text: &str| {
        let turn = bus.speech();
        bus.finish(Transcript {
            turn,
            started_at: Some(Instant::now()),
            text: text.into(),
        });
        poll(h);
        turn
    };
    let count = || MOCK_SENDS.with_borrow(Vec::len);
    let turn = bus.speech();
    poll(h);
    if count() != 0 {
        return false;
    }
    bus.finish(Transcript {
        turn,
        started_at: Some(Instant::now()),
        text: "primera final".into(),
    });
    poll(h);
    if count() != 1 || !input(e).is_empty() {
        return false;
    }
    bus.finish(Transcript {
        turn,
        started_at: Some(Instant::now()),
        text: "primera final".into(),
    });
    poll(h);
    if count() != 1 {
        return false;
    }
    finish(&bus, "segunda final");
    if count() != 2 || !input(e).is_empty() {
        return false;
    }
    MOCK_BUSY.set(true);
    finish(&bus, "borrador ocupado 1");
    finish(&bus, "borrador ocupado 2");
    if count() != 2 || input(e) != "borrador ocupado 2" || !HELD_VOICE.get() {
        return false;
    }
    let late = bus.speech();
    hold_busy_turns();
    MOCK_BUSY.set(false);
    poll(h);
    if count() != 2 {
        return false;
    }
    bus.finish(Transcript {
        turn: late,
        started_at: None,
        text: "final tardía".into(),
    });
    poll(h);
    if count() != 2 || input(e) != "final tardía" {
        return false;
    }
    mute(h, "Prueba");
    bus = Arc::new(Mailbox::default());
    install(101, VoicePermission::orders(true), bus.clone());
    finish(&bus, "tercera nueva");
    if count() != 3 || !input(e).is_empty() {
        return false;
    }
    SetWindowTextW(e, w!("edición manual"));
    finish(&bus, "no sustituir manual");
    if count() != 3 || input(e) != "edición manual" {
        return false;
    }
    SetWindowTextW(e, w!(""));
    MOCK_BUSY.set(true);
    finish(&bus, "pendiente cancelada");
    bus.control(Control::Cancel);
    poll(h);
    MOCK_BUSY.set(false);
    if count() != 3 || !input(e).is_empty() {
        return false;
    }
    bus.control(Control::Mute);
    poll(h);
    if listening() {
        return false;
    }
    bus.finish(Transcript {
        turn: bus.latest_started(),
        started_at: None,
        text: "resultado tras mute".into(),
    });
    poll(h);
    if count() != 3 {
        return false;
    }
    bus = Arc::new(Mailbox::default());
    install(102, VoicePermission::DICTATION, bus.clone());
    finish(&bus, "dictado manual");
    if count() != 3 || input(e) != "dictado manual" {
        return false;
    }
    mute(h, "Prueba");
    bus = Arc::new(Mailbox::default());
    install(103, VoicePermission::orders(true), bus.clone());
    MOCK_FAIL.set(true);
    let failed = finish(&bus, "fallo Go");
    if count() != 4 || input(e) != "fallo Go" {
        return false;
    }
    bus.finish(Transcript {
        turn: failed,
        started_at: None,
        text: "fallo Go".into(),
    });
    poll(h);
    poll(h);
    if count() != 4 {
        return false;
    }
    MOCK_FAIL.set(false);
    mute(h, "Fin de prueba");
    MOCK_SENDS.with_borrow(|s| {
        s.as_slice()
            == [
                "primera final",
                "segunda final",
                "tercera nueva",
                "fallo Go",
            ]
    })
}
pub fn run() {
    let replay = crate::replay::gui_arguments();
    let draft_test = std::env::args_os().any(|a| a == "--voice-draft-smoke");
    let auto_test = std::env::args_os().any(|a| a == "--voice-auto-smoke");
    let replay_mode = replay.is_some() || draft_test || auto_test;
    let replay_exit = Arc::new(std::sync::atomic::AtomicI32::new(1));
    unsafe {
        use windows_sys::Win32::System::{Memory::*, Threading::*};
        // Resident-set guard only; private bytes are measured separately in CI.
        LIMITED.set(
            SetProcessWorkingSetSizeEx(
                GetCurrentProcess(),
                1024 * 1024,
                280_000_000,
                QUOTA_LIMITS_HARDWS_MAX_ENABLE,
            ) != 0,
        );
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: w!("Karu.FloatingBar"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            if replay_mode {
                std::process::exit(1);
            }
            return;
        }
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let s = GetDpiForSystem() as f32 / 96.;
        let width = (W as f32 * s).round() as i32;
        let height = (H as f32 * s).round() as i32;
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST,
            class.lpszClassName,
            w!("Karu"),
            WS_POPUP,
            (work.left + work.right - width) / 2,
            work.bottom - height - 20,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            if replay_mode {
                std::process::exit(1);
            }
            return;
        }
        let e = CreateWindowExW(
            0,
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            0,
            0,
            1,
            1,
            h,
            1 as HMENU,
            instance,
            null(),
        );
        if e.is_null() {
            if replay_mode {
                std::process::exit(1);
            }
            return;
        }
        SendMessageW(e, EM_SETLIMITTEXT, 512, 0);
        layout(h);
        RegisterHotKey(h, 2, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_SPACE as _);
        HOT.set(RegisterHotKey(h, 1, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE as _) != 0);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(e);
        paint(h);

        RegisterHotKey(h, 5, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE as _);
        if draft_test || auto_test {
            let ok = if auto_test {
                auto_smoke(h)
            } else {
                draft_smoke(h)
            };
            DestroyWindow(h);
            DeleteObject(FONT.get());
            std::process::exit(if ok { 0 } else { 1 });
        }
        if !replay_mode {
            settings::init();
            SetTimer(h, 8, 3000, None);
        }
        std::thread::spawn(|| {
            let _ = APPS.set(Arc::new(discovery::discover()));
        });
        if let Some((manifest, out, frames)) = replay {
            let target = h as usize;
            let code = replay_exit.clone();
            std::thread::spawn(move || {
                let result = crate::replay::run(&manifest, &out, frames);
                code.store(if result.is_ok() { 0 } else { 1 }, Ordering::Release);
                // No capture or external actions; close the actual UI after offline replay.
                PostMessageW(target as HWND, WM_CLOSE, 0, 0);
            });
        }
        // Listening is opt-in and visible; no microphone at launch.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN {
                let key = msg.wParam as u16;
                if key == VK_ESCAPE || key == VK_RETURN {
                    if msg.lParam & (1 << 30) == 0 {
                        if key == VK_ESCAPE {
                            escape(h)
                        } else {
                            let mode = if GetKeyState(VK_CONTROL as _) < 0 {
                                Mode::Local
                            } else if GetKeyState(VK_SHIFT as _) < 0 {
                                Mode::Go
                            } else {
                                Mode::Auto
                            };
                            submit_mode(h, false, mode, None)
                        }
                    }
                    continue;
                }
                if key == VK_F2 {
                    if msg.lParam & (1 << 30) == 0 {
                        open_settings(h);
                    }
                    continue;
                }
                if key == VK_A && GetKeyState(VK_CONTROL as _) < 0 {
                    SendMessageW(e, EM_SETSEL, 0, -1);
                    paint(h);
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.hwnd == e
                && matches!(
                    msg.message,
                    WM_KEYUP | WM_LBUTTONUP | WM_LBUTTONDOWN | WM_CHAR
                )
            {
                paint(h);
            }
        }
        DeleteObject(FONT.get());
        if replay_mode {
            std::process::exit(replay_exit.load(Ordering::Acquire));
        }
    }
}

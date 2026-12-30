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
    let (width, height) = (px(W), px(H));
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
    background(
        std::slice::from_raw_parts_mut(bits.cast(), len),
        width as usize,
        s,
        phase.label().is_some(),
        GetFocus() == e,
        HOVER.get(),
        listening(),
    );
    if let Some(status) = phase.label() {
        label(dc, s, 104, 29, 224, 13, status, 0xeeeeee, false, true);
    }
    if input(e).is_empty() {
        label(
            dc,
            s,
            35,
            70,
            307,
            13,
            "¿Qué quieres hacer?",
            0xbebbb9,
            false,
            false,
        );
    } else {
        let save = SaveDC(dc);
        SetViewportOrgEx(dc, px(33), px(60), null_mut());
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
    for (x, y, r, b) in [(32, 59, 406, 81), (103, 19, 329, 39)] {
        if y == 19 && phase.label().is_none() {
            continue;
        }
        for row in data
            .chunks_exact_mut(width as usize)
            .take(px(b) as usize)
            .skip(px(y) as usize)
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
    MoveWindow(e, px(33), px(60), px(310), px(20), 0);
}
use crate::voice::Event;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};
struct Session {
    rx: Receiver<Event>,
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
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
use crate::{agent, commands, discovery};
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
unsafe fn mute(h: HWND, msg: &'static str) {
    KillTimer(h, TIMER.get());
    SESSION.take();
    phase(h, Phase::Result(msg));
}
unsafe fn listen(h: HWND) {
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
    let (tx, rx) = mpsc::sync_channel(4);
    let cancel = Arc::new(AtomicBool::new(false));
    SESSION.replace(Some(Session {
        rx,
        cancel: cancel.clone(),
    }));
    let id = TIMER.get().wrapping_add(1);
    TIMER.set(id);
    if SetTimer(h, id, 40, None) == 0
        || std::thread::Builder::new()
            .name("voz".into())
            .spawn(move || {
                crate::voice::listen(tx, cancel);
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
    let event = SESSION.with_borrow(|slot| {
        let session = slot.as_ref()?;
        match session.rx.try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Empty) => None,
            Err(_) => Some(Event::Error("Voz no disponible")),
        }
    });
    match event {
        Some(Event::Ready | Event::Speech | Event::Quiet)
            if agent::BUSY.load(Ordering::Acquire) => {}
        Some(Event::Ready) => phase(h, Phase::Listening),
        Some(Event::Speech) => phase(h, Phase::Hearing),
        Some(Event::Error(msg)) => mute(h, msg),
        Some(Event::Command(a)) => dictate(h, a),
        Some(Event::Quiet) => phase(h, Phase::Listening),
        None => {}
    }
}
static APPS: std::sync::OnceLock<Arc<commands::Catalog>> = std::sync::OnceLock::new();
fn catalog() -> Arc<commands::Catalog> {
    APPS.get().cloned().unwrap_or_default()
}
unsafe fn local(h: HWND, text: &str) -> bool {
    let normalized = commands::normalize(text);
    if matches!(
        normalized.as_str(),
        "silencia el micrófono" | "deja de escuchar"
    ) {
        mute(h, "Micrófono apagado");
        return true;
    }
    if agent::BUSY.load(Ordering::Acquire) {
        return false;
    }
    let apps = catalog();
    if let Some(entry) = commands::local(&apps, text) {
        let msg = match entry {
            None => "Nombre ambiguo",
            Some(target) => discovery::launch(target)
                .err()
                .unwrap_or("Inicio solicitado"),
        };
        phase(h, Phase::Result(msg));
        return true;
    }
    false
}
unsafe fn dictate(h: HWND, text: String) {
    let e = GetDlgItem(h, 1);
    if agent::BUSY.load(Ordering::Acquire) {
        match commands::normalize(&text).as_str() {
            "cancelar" | "detente" => agent::STOP.store(true, Ordering::Release),
            "deja de escuchar" | "silencia el micrófono" => mute(h, "Micrófono apagado"),
            _ => {}
        }
        return;
    }
    if local(h, &text) {
        return;
    }
    let old = input(e);
    let draft = if old.is_empty() {
        text
    } else {
        format!("{old} {text}")
    };
    if draft.encode_utf16().count() > 512 {
        phase(h, Phase::Result("Borrador lleno"));
        return;
    }
    SetWindowTextW(e, wide(&draft).as_ptr());
    SendMessageW(e, EM_SETSEL, usize::MAX, -1);
    phase(h, Phase::Result("Borrador · Enter para revisar"));
}
unsafe fn escape(h: HWND) {
    if agent::BUSY.load(Ordering::Acquire) {
        agent::STOP.store(true, Ordering::Release);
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
unsafe fn submit(h: HWND, visual: bool) {
    let e = GetDlgItem(h, 1);
    let text = input(e);
    if text.trim().is_empty() {
        phase(h, Phase::Result("Escribe o dicta una petición"));
        return;
    }
    if !visual && local(h, &text) {
        SetWindowTextW(e, w!(""));
        return;
    }
    if !LIMITED.get() {
        phase(h, Phase::Result("Sin límite de memoria"));
        return;
    }
    if agent::BUSY.load(Ordering::Acquire) {
        return;
    }
    if RegisterHotKey(h, 4, MOD_NOREPEAT, VK_F8 as _) == 0 {
        phase(h, Phase::Result("F8 ocupado. No se inició Go"));
        return;
    }
    match agent::start(text, visual, catalog()) {
        Ok(()) => {
            SetWindowTextW(e, w!(""));
            SetTimer(h, 6, 150, None);
            phase(h, Phase::Result("DeepSeek · F8 para detener"))
        }
        Err(msg) => {
            UnregisterHotKey(h, 4);
            phase(h, Phase::Result(msg))
        }
    }
}
unsafe fn target(h: HWND, l: LPARAM) -> Hit {
    let s = scale(h);
    hit(
        ((l as i16) as f32 / s).floor() as i32,
        ((l >> 16) as i16 as f32 / s).floor() as i32,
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
            agent::STOP.store(true, Ordering::Release);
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
                ShowWindow(h, SW_HIDE);
            } else {
                ShowWindow(h, SW_SHOW);
                SetForegroundWindow(h);
                SetFocus(GetDlgItem(h, 1));
                paint(h);
            }
        }
        WM_LBUTTONDOWN => match target(h, l) {
            Hit::None => {
                SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as _, 0);
            }
            Hit::Mic => listen(h),
            Hit::Action => submit(h, false),
        },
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
            if !agent::BUSY.load(Ordering::Acquire) {
                KillTimer(h, 6);
                UnregisterHotKey(h, 4);
                phase(
                    h,
                    if listening() {
                        Phase::Listening
                    } else {
                        Phase::Idle
                    },
                );
            }
        }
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
                (H as f32 * s).round() as _,
                SWP_NOACTIVATE,
            );
            layout(h);
            paint(h);
        }
        WM_COMMAND if w & 65535 == 1 => {
            if (w >> 16) == EN_CHANGE as usize {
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
            agent::STOP.store(true, Ordering::Release);
            UnregisterHotKey(h, 4);
            UnregisterHotKey(h, 5);
            SESSION.take();
            UnregisterHotKey(h, 2);
            UnregisterHotKey(h, 1);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

pub fn run() {
    unsafe {
        use windows_sys::Win32::System::{Memory::*, Threading::*};
        // Leave headroom below 300 decimal MB, counting the in-process SAPI engine.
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
        std::thread::spawn(|| {
            let _ = APPS.set(Arc::new(discovery::discover()));
        });
        listen(h);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN {
                let key = msg.wParam as u16;
                if key == VK_ESCAPE || key == VK_RETURN {
                    if msg.lParam & (1 << 30) == 0 {
                        if key == VK_ESCAPE {
                            escape(h)
                        } else {
                            submit(h, false)
                        }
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
    }
}

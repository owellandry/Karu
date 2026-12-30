use crate::{
    brain::{self, Step},
    commands::Catalog,
    discovery, go,
    vision::{Frame, Window},
};
use std::{
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime},
};
use windows::Win32::System::Com::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
type R<T> = Result<T, &'static str>;
pub static BUSY: AtomicBool = AtomicBool::new(false);
pub static STOP: AtomicBool = AtomicBool::new(false);
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn dialog(text: &str, question: bool) -> bool {
    let style = MB_TOPMOST
        | MB_SETFOREGROUND
        | if question {
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION
        } else {
            MB_OK
        };
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("Karu · OpenCode Go").as_ptr(),
            style,
        ) == IDYES
    }
}
fn check() -> R<()> {
    if STOP.load(Ordering::Acquire) {
        Err("Tarea cancelada")
    } else {
        Ok(())
    }
}
fn confirm(msg: &str) -> R<()> {
    check()?;
    if !dialog(msg, true) {
        return Err("Tarea cancelada");
    }
    check()
}
pub fn start(goal: String, visual: bool, apps: Arc<Catalog>) -> R<()> {
    let key = std::env::var("OPENCODE_GO_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .ok_or("Falta OPENCODE_GO_API_KEY")?;
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("Ya hay una tarea en curso");
    }
    STOP.store(false, Ordering::Release);
    if std::thread::Builder::new()
        .name("karu-go".into())
        .spawn(move || unsafe {
            let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let answer = if init {
                run(goal, visual, &key, &apps)
            } else {
                Err("No se pudo iniciar COM")
            };
            if init {
                CoUninitialize()
            }
            if !STOP.load(Ordering::Acquire) {
                match answer {
                    Ok(text) => {
                        dialog(&text, false);
                    }
                    Err("Tarea cancelada") => {}
                    Err(msg) => {
                        dialog(msg, false);
                    }
                }
            }
            BUSY.store(false, Ordering::Release);
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
        return Err("No se pudo iniciar Go");
    }
    Ok(())
}
unsafe fn run(goal: String, visual: bool, key: &str, apps: &Catalog) -> R<String> {
    let session = format!(
        "karu-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let resources: Vec<_> = apps
        .iter()
        .filter_map(|(name, t)| t.as_ref().map(|v| (name.clone(), v)))
        .collect();
    let names: Vec<_> = resources.iter().map(|(name, _)| name.clone()).collect();
    let mut win = if visual {
        Some(Window::current()?)
    } else {
        None
    };
    let notice = if let Some(w) = &win {
        format!("También se enviarán capturas y etiquetas de controles de «{}» durante esta tarea. Pueden incluir información privada.",w.title)
    } else {
        "Sin captura de pantalla.".into()
    };
    confirm(&format!("¿Enviar a DeepSeek mediante OpenCode Go esta petición y los nombres de aplicaciones y perfiles disponibles?\n\n{goal}\n\n{notice}\nMáximo {} pasos. F8 cancela.",brain::STEPS))?;
    let mut history = vec![];
    let start = Instant::now();
    for _ in 0..brain::STEPS {
        check()?;
        if start.elapsed() > Duration::from_secs(180) {
            return Err("Se agotó el tiempo de tarea");
        }
        if let Some(previous) = win.as_ref() {
            let next = Window::current()?;
            if previous.h != next.h || previous.title != next.title {
                confirm(&format!(
                    "Cambió la vista. ¿Compartir capturas y controles de «{}» con DeepSeek?",
                    next.title
                ))?;
                win = Some(next);
            }
        }
        let frame = if let Some(w) = &win {
            Some(Frame::capture(w)?)
        } else {
            None
        };
        let controls = frame
            .as_ref()
            .map(|f| f.names.as_slice())
            .unwrap_or_default();
        let body = brain::request(
            &goal,
            &names,
            controls,
            &history,
            frame.as_ref().map(|f| f.image.as_str()),
        );
        check()?;
        let reply = go::send(key, &session, &body)?;
        drop(body);
        if start.elapsed() > Duration::from_secs(180) {
            return Err("Se agotó el tiempo de tarea");
        }
        check()?;
        let step = brain::parse(
            &reply,
            names.len(),
            controls.len(),
            frame.as_ref().map(|f| f.size),
        )?;
        let description = match &step {
            Step::Finish { message } => return Ok(message.clone()),
            Step::Open { index } => format!("Abrir {}", names[*index]),
            Step::Invoke { index } => format!("Activar «{}»", controls[*index]),
            Step::Fill { index, text } => {
                format!("Reemplazar «{}» por «{}»", controls[*index], text)
            }
            Step::Click { x, y } => format!("Clic en ({x}, {y}) de la captura"),
            Step::Scroll { down } => {
                format!("Desplazar hacia {}", if *down { "abajo" } else { "arriba" })
            }
            Step::Observe {} => "Volver a observar".into(),
        };
        if history.last() == Some(&description) && !matches!(step, Step::Scroll { .. }) {
            return Err("Acción repetida. Tarea detenida");
        }
        match step {
            Step::Open { index } => {
                let target = resources[index].1;
                confirm(&format!("¿{description}?\n{}", target.exe.display()))?;
                discovery::launch(target)?;
            }
            Step::Observe {} => {}
            _ => {
                let w = win.as_ref().ok_or("Falta ventana")?;
                w.check()?;
                let title = Window::current()?.title;
                confirm(&format!(
                    "¿Permitir esta acción en «{title}»?\n\n{description}"
                ))?;
                if Window::current()?.title != title {
                    return Err("Cambió la ventana");
                }
                check()?;
                frame.as_ref().ok_or("Falta captura")?.act(w, &step)?;
            }
        }
        history.push(description);
        std::thread::sleep(Duration::from_millis(450));
    }
    Err("Límite de pasos alcanzado")
}

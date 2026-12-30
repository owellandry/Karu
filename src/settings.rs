//! Native, local settings/consent and SQLite lifecycle. No memory data leaves
//! this module except the exact snippets approved by the user for a Go turn.
use crate::{
    memory::{self, AuditAction, AuditOutcome, FactKind, MemoryHit, Store},
    session::{self, Session},
    tasks::Task,
};
use std::{
    cell::{Cell, RefCell},
    ptr::null,
};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
type R<T> = Result<T, &'static str>;
thread_local! {
    static DB:RefCell<Option<Store>>=const{RefCell::new(None)};
    static ENABLED:Cell<bool>=const{Cell::new(false)};
    static CONVERSATION:RefCell<Session>=RefCell::new(Session::default());
    static TTS:Cell<bool>=const{Cell::new(false)};
    static GO_BASIC:Cell<Option<bool>>=const{Cell::new(None)};
    static VOICE_MODE:Cell<Option<crate::voice_state::VoicePermission>>=const{Cell::new(None)};
}
pub fn init() {
    if let Ok(mut db) = Store::open_default() {
        let on = db.enabled().unwrap_or(false);
        if on {
            let _ = db.recover_tasks(memory::now());
        }
        ENABLED.set(on);
        DB.replace(Some(db));
    }
}
fn with_db<T>(f: impl FnOnce(&mut Store) -> R<T>) -> R<T> {
    DB.with_borrow_mut(|db| {
        if db.is_none() {
            *db = Some(Store::open_default()?);
        }
        f(db.as_mut().ok_or("Memoria local no disponible")?)
    })
}
pub fn enabled() -> bool {
    ENABLED.get()
}
pub fn tts_enabled() -> bool {
    TTS.get()
}
pub fn continuation() -> bool {
    CONVERSATION.with_borrow(Session::enabled)
}
pub fn record(user: &str, assistant: &str, private: bool) -> R<()> {
    CONVERSATION.with_borrow_mut(|s| s.record(user, assistant, private));
    if enabled() && !private && session::safe_context(user) && session::safe_context(assistant) {
        with_db(|db| db.save_turn(user, assistant).map(|_| ()))?;
    }
    Ok(())
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn ask(h: HWND, title: &str, text: &str) -> bool {
    MessageBoxW(
        h,
        wide(text).as_ptr(),
        wide(title).as_ptr(),
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST,
    ) == IDYES
}
const BASIC_NOTICE:&str="¿Permitir durante esta sesión el acceso básico de Go a nombres de aplicaciones instaladas y ventanas (sin rutas, títulos, perfiles personales ni capturas) y acciones locales normales en el objetivo que tú envíes? Los cambios sensibles, ventanas ajenas al objetivo, datos privados y capturas requieren permisos específicos. Puedes revocar en Ajustes. Si eliges No, se envía el texto, pero Go no recibe ese catálogo ni puede actuar con él.";
pub unsafe fn basic_scope(h: HWND) -> bool {
    if let Some(on) = GO_BASIC.get() {
        return on;
    }
    let on = ask(h, "Karu · Alcance básico de Go", BASIC_NOTICE);
    GO_BASIC.set(Some(on));
    on
}
pub fn current_voice_mode() -> Option<crate::voice_state::VoicePermission> {
    VOICE_MODE.get()
}
unsafe fn authorize_orders(h: HWND) -> crate::voice_state::VoicePermission {
    use crate::voice_state::VoicePermission;
    let go = crate::agent::configured();
    let text = if go {
        "¿Activar voz de órdenes? Cada frase FINAL detectada mientras Voz esté activa y visible se enviará automáticamente, sin Enter. Las aperturas simples se resuelven en Windows; las peticiones complejas envían texto a Go (no audio). Habla solo cuando quieras pedir algo; el micrófono puede recoger conversaciones cercanas. Las acciones sensibles/ambiguas requieren revisión. Si eliges No, Voz funciona como dictado manual. Puedes cambiarlo en Ajustes."
    } else {
        "¿Activar voz de órdenes? Cada frase FINAL detectada mientras Voz esté activa y visible se enviará automáticamente al resolver local, sin Enter. Las acciones sensibles o ambiguas requieren revisión. Si eliges No, Voz queda en dictado manual. Puedes cambiarlo en Ajustes."
    };
    if ask(h, "Karu · Voz de órdenes", text) {
        if go {
            let _ = basic_scope(h);
        }
        VoicePermission::orders(go)
    } else {
        VoicePermission::DICTATION
    }
}
pub unsafe fn resolve_voice_mode(h: HWND) -> crate::voice_state::VoicePermission {
    if let Some(mode) = VOICE_MODE.get() {
        return mode;
    }
    let mode = authorize_orders(h);
    VOICE_MODE.set(Some(mode));
    mode
}
pub fn cached_basic_scope() -> bool {
    GO_BASIC.get() == Some(true)
}
/// Disk recall still needs separate consent; automatic voice shares only
/// the new text and previously authorized RAM continuation, without a modal.
pub fn automatic_context() -> String {
    CONVERSATION.with_borrow(|s| s.context(&[]))
}
/// Retrieval is local and only matching snippets are eligible. The user sees
/// the exact proposed text in a local dialog before any external request.
pub unsafe fn context(h: HWND, query: &str, visual: bool) -> R<String> {
    if visual {
        return Ok(String::new());
    }
    let mut approved = Vec::new();
    if enabled() {
        let hits = with_db(|db| db.selective(query))?;
        let snippets: Vec<_> = hits
            .into_iter()
            .map(|hit| match hit {
                MemoryHit::Fact(f) => format!("{}: {}", f.kind.as_str(), f.content),
                MemoryHit::Turn(t) => format!("Usuario: {}\nKaru: {}", t.user, t.assistant),
            })
            .filter(|t| session::safe_context(t))
            .map(|t| session::truncate(&t, 1200))
            .collect();
        if !snippets.is_empty() {
            let preview = snippets.join("\n\n");
            if ask(h,"Karu · Memoria relevante",&format!("¿Compartir estos fragmentos locales con Go para esta petición?\n\n{preview}\n\nSi eliges No, se envía únicamente tu petición (y los turnos de sesión si activaste continuación).")){
                approved=snippets;
            }
        }
    }
    Ok(CONVERSATION.with_borrow(|s| s.context(&approved)))
}
fn memory_preview() -> R<String> {
    with_db(|db| {
        let mut items=vec![format!("Memoria local: {}. f = hecho; t = turno. Para borrar uno, escribe su ID y usa Ajustes.",if enabled(){"activa"}else{"apagada"})];
        for f in db.facts()?.into_iter().take(20) {
            items.push(format!("f{} · {}: {}", f.id, f.kind.as_str(), f.content));
        }
        for t in db.recent_turns(12)? {
            items.push(format!("t{}: {} | Karu: {}", t.id, t.user, t.assistant));
        }
        if items.len() == 1 {
            items.push("No hay recuerdos.".into());
        }
        Ok(items.join("\n\n"))
    })
}
fn session_preview() -> String {
    let turns = CONVERSATION.with_borrow(Session::preview);
    if turns.is_empty() {
        return "Sesión vacía.".into();
    }
    turns
        .into_iter()
        .map(|t| format!("Tú: {}\nKaru: {}", t.user, t.assistant))
        .collect::<Vec<_>>()
        .join("\n\n")
}
fn task_preview() -> R<String> {
    with_db(|db| {
        let mut lines=vec!["Recordatorios locales (r = ID). Vencen si Karu está abierto; los atrasados se muestran al reabrir.".into()];
        let now = memory::now();
        for t in db.tasks()?.into_iter().take(20) {
            let delta = t.due_at.saturating_sub(now);
            let timing = if delta <= 0 {
                "vencido".into()
            } else {
                format!("en {} min", (delta + 59) / 60)
            };
            lines.push(format!(
                "r{} · {} · {}: {}",
                t.id,
                t.state.as_str(),
                timing,
                t.label
            ));
        }
        if lines.len() == 1 {
            lines.push("No hay recordatorios.".into());
        }
        Ok(lines.join("\n\n"))
    })
}
pub fn claim_due() -> R<Option<Task>> {
    if !enabled() {
        return Ok(None);
    }
    with_db(|db| {
        let now = memory::now();
        db.recover_tasks(now)?;
        db.claim_due(now)
    })
}
pub fn complete_due(task: &Task) -> R<()> {
    with_db(|db| {
        if db.complete_task(
            task.id,
            task.claimed_at.ok_or("Recordatorio sin reclamación")?,
            memory::now(),
        )? {
            let _ = db.audit(AuditAction::Reminder, AuditOutcome::Succeeded);
            Ok(())
        } else {
            Err("Recordatorio no confirmado")
        }
    })
}
pub struct MenuResult {
    pub text: String,
    pub clear_input: bool,
}
fn result(text: impl Into<String>, clear_input: bool) -> MenuResult {
    MenuResult {
        text: text.into(),
        clear_input,
    }
}
fn from_result(r: R<String>, clear: bool) -> MenuResult {
    match r {
        Ok(s) => result(s, clear),
        Err(e) => result(e, false),
    }
}
fn id_input(text: &str, prefix: char) -> Option<i64> {
    let n = text.trim().strip_prefix(prefix)?.parse::<i64>().ok()?;
    (n > 0).then_some(n)
}
const CONTINUE: u32 = 101;
const NEW: u32 = 102;
const VIEW_SESSION: u32 = 103;
const VOICE: u32 = 104;
const MEMORY: u32 = 105;
const VIEW_MEMORY: u32 = 106;
const PREF: u32 = 107;
const PROJECT: u32 = 108;
const DECISION: u32 = 109;
const DELETE: u32 = 110;
const CLEAR: u32 = 111;
const REMINDER: u32 = 112;
const VIEW_TASKS: u32 = 113;
const CANCEL_TASK: u32 = 114;
const VIEW_AUDIT: u32 = 115;
const WIPE: u32 = 116;
const GO_SCOPE: u32 = 117;
const VOICE_MODE_ID: u32 = 118;
/// Standard Win32 popup menu; separate from the composer's editable input.
pub unsafe fn menu(h: HWND, text: &str) -> Option<MenuResult> {
    let popup = CreatePopupMenu();
    if popup.is_null() {
        return Some(result("Ajustes no disponibles", false));
    }
    let entries = [
        (
            VOICE_MODE_ID,
            if current_voice_mode().is_some_and(|m| m.automatic) {
                "Voz: cambiar a dictado manual"
            } else {
                "Voz: activar órdenes (autoenvío)"
            },
        ),
        (
            GO_SCOPE,
            if GO_BASIC.get() == Some(true) {
                "Revocar acceso básico Go"
            } else {
                "Permitir acceso básico Go"
            },
        ),
        (
            CONTINUE,
            if continuation() {
                "Desactivar continuidad con Go"
            } else {
                "Activar continuidad con Go"
            },
        ),
        (NEW, "Nueva conversación (borrar sesión RAM)"),
        (VIEW_SESSION, "Ver últimos turnos de esta sesión"),
        (
            VOICE,
            if tts_enabled() {
                "Desactivar respuestas habladas"
            } else {
                "Activar respuesta hablada local"
            },
        ),
        (
            MEMORY,
            if enabled() {
                "Apagar memoria y recordatorios"
            } else {
                "Activar memoria y recordatorios locales"
            },
        ),
        (VIEW_MEMORY, "Ver memoria guardada"),
        (PREF, "Guardar el texto del campo como preferencia"),
        (PROJECT, "Guardar el texto del campo como proyecto"),
        (DECISION, "Guardar el texto del campo como decisión"),
        (DELETE, "Borrar recuerdo: campo fID o tID"),
        (CLEAR, "Borrar memoria guardada"),
        (REMINDER, "Programar recordatorio: campo texto | minutos"),
        (VIEW_TASKS, "Ver recordatorios locales"),
        (CANCEL_TASK, "Cancelar o eliminar recordatorio: campo rID"),
        (VIEW_AUDIT, "Ver registro local (sin contenido)"),
        (WIPE, "Borrar memoria, tareas y registro; apagar"),
    ];
    for (i, (id, label)) in entries.into_iter().enumerate() {
        if matches!(i, 3 | 4 | 11 | 14) {
            AppendMenuW(popup, MF_SEPARATOR, 0, null());
        }
        AppendMenuW(popup, MF_STRING, id as usize, wide(label).as_ptr());
    }
    let mut point = POINT::default();
    GetCursorPos(&mut point);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(
        popup,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        0,
        h,
        null(),
    ) as u32;
    DestroyMenu(popup);
    PostMessageW(h, WM_NULL, 0, 0);
    if id == 0 {
        return None;
    }
    match id {
        VOICE_MODE_ID => {
            let mode = if current_voice_mode().is_some_and(|m| m.automatic) {
                crate::voice_state::VoicePermission::DICTATION
            } else {
                authorize_orders(h)
            };
            VOICE_MODE.set(Some(mode));
            Some(result(
                if mode.automatic {
                    "Voz de órdenes activa: los finales se envían automáticamente al escuchar."
                } else {
                    "Dictado manual activo: revisa el texto y pulsa Enter."
                },
                false,
            ))
        }
        GO_SCOPE => {
            let on = GO_BASIC.get() != Some(true);
            if on && !ask(h, "Karu · Alcance básico de Go", BASIC_NOTICE) {
                return None;
            }
            GO_BASIC.set(Some(on));
            Some(result(
                if on {
                    "Acceso básico Go autorizado durante esta sesión."
                } else {
                    "Acceso básico Go revocado; nuevas tareas necesitan permisos específicos."
                },
                false,
            ))
        }
        CONTINUE => {
            let on = !continuation();
            if on&&!ask(h,"Karu · Continuidad","¿Enviar a Go hasta cuatro turnos previos normales de esta sesión cuando envíes una nueva petición a Go? No se incluyen capturas ni turnos visuales. Es una opción de esta sesión; desactívala en Ajustes."){
                return None
            }
            CONVERSATION.with_borrow_mut(|s| s.set_enabled(on));
            Some(result(
                if on {
                    "Continuidad activa para las próximas peticiones Go."
                } else {
                    "Continuidad desactivada. Solo se envía tu petición y memoria que apruebes aparte."
                },
                false,
            ))
        }
        NEW => {
            CONVERSATION.with_borrow_mut(Session::clear);
            Some(result(
                "Nueva conversación. No se borró la memoria de disco.",
                false,
            ))
        }
        VIEW_SESSION => Some(result(session_preview(), false)),
        VOICE => {
            let on = !tts_enabled();
            if on&&!ask(h,"Karu · Voz local","¿Activar respuestas habladas con una voz Microsoft instalada de Windows? La respuesta puede oírse en tus altavoces. El micrófono se apaga mientras se habla y vuelve después si estaba activo. F8/Esc interrumpen; todavía no hay interrupción por voz durante la reproducción."){
                return None
            }
            TTS.set(on);
            Some(result(
                if on {
                    "Respuesta hablada activada."
                } else {
                    "Respuesta hablada desactivada."
                },
                false,
            ))
        }
        MEMORY => {
            let on = !enabled();
            if on&&!ask(h,"Karu · Memoria local","¿Guardar en SQLite local los turnos normales confirmados y las preferencias, proyectos o decisiones que tú guardes? No se guardan audio, capturas, resultados brutos de herramientas ni turnos visuales. La base no está cifrada. También habilita recordatorios locales y registro minimizado. Puedes apagarlo o borrar datos en Ajustes; se pregunta antes de compartir recuerdos con Go."){
                return None
            }
            let r = with_db(|db| {
                db.set_enabled(on)?;
                if on {
                    db.recover_tasks(memory::now())?;
                }
                Ok(())
            });
            Some(match r {
                Ok(()) => {
                    ENABLED.set(on);
                    result(
                        if on {
                            "Memoria y recordatorios locales activos."
                        } else {
                            "Memoria apagada; los datos existentes se conservan y los recordatorios se pausan."
                        },
                        false,
                    )
                }
                Err(e) => result(e, false),
            })
        }
        VIEW_MEMORY => Some(from_result(memory_preview(), false)),
        PREF | PROJECT | DECISION => {
            let value = text.trim();
            let kind = match id {
                PREF => FactKind::Preference,
                PROJECT => FactKind::Project,
                _ => FactKind::Decision,
            };
            if !enabled() {
                return Some(result(
                    "Activa memoria local antes de guardar un recuerdo.",
                    false,
                ));
            }
            if value.is_empty() || !session::safe_context(value) {
                return Some(result(
                    "Escribe un recuerdo sin secretos en el campo.",
                    false,
                ));
            }
            if !ask(
                h,
                "Karu · Guardar memoria",
                &format!("¿Guardar localmente como {}?\n\n{}", kind.as_str(), value),
            ) {
                return None;
            }
            Some(from_result(
                with_db(|db| {
                    db.remember(kind, value)
                        .map(|id| format!("Guardado recuerdo f{id}."))
                }),
                true,
            ))
        }
        DELETE => {
            let (fact, id) = if let Some(id) = id_input(text, 'f') {
                (true, id)
            } else if let Some(id) = id_input(text, 't') {
                (false, id)
            } else {
                return Some(result(
                    "Escribe fID o tID, por ejemplo f3, y vuelve a elegir Borrar recuerdo.",
                    false,
                ));
            };
            if !ask(
                h,
                "Karu · Borrar recuerdo",
                &format!(
                    "¿Borrar definitivamente el recuerdo {}{}?",
                    if fact { "f" } else { "t" },
                    id
                ),
            ) {
                return None;
            }
            Some(from_result(
                with_db(|db| {
                    if fact {
                        db.delete_fact(id)
                    } else {
                        db.delete_turn(id)
                    }
                })
                .map(|ok| {
                    if ok {
                        "Recuerdo borrado.".into()
                    } else {
                        "No existe ese recuerdo.".into()
                    }
                }),
                true,
            ))
        }
        CLEAR => {
            if !ask(h,"Karu · Borrar memoria","¿Borrar definitivamente todos los turnos y hechos guardados? No se borran recordatorios ni registro."){return None}
            Some(from_result(
                with_db(Store::clear_memory).map(|_| {
                    CONVERSATION.with_borrow_mut(Session::clear);
                    "Memoria de turnos y hechos borrada.".into()
                }),
                false,
            ))
        }
        REMINDER => {
            if !enabled() {
                return Some(result(
                    "Activa memoria y recordatorios locales antes de programar.",
                    false,
                ));
            }
            let Some((label, minutes)) = session::reminder_input(text) else {
                return Some(result(
                    "Escribe texto | minutos, por ejemplo revisar Karu | 10.",
                    false,
                ));
            };
            if !ask(h,"Karu · Recordatorio",&format!("¿Mostrar este recordatorio en la barra dentro de {minutes} minutos?\n\n{label}\n\nSolo local, sin ejecutar acciones. Si Karu está cerrado, se muestra al volver a abrirlo.")){return None}
            let due = memory::now().saturating_add((minutes * 60) as i64);
            Some(from_result(
                with_db(|db| db.schedule_reminder(label, due))
                    .map(|id| format!("Recordatorio r{id} programado en {minutes} minutos.")),
                true,
            ))
        }
        VIEW_TASKS => Some(from_result(task_preview(), false)),
        CANCEL_TASK => {
            let Some(id) = id_input(text, 'r') else {
                return Some(result(
                    "Escribe rID, por ejemplo r3, y elige Cancelar recordatorio.",
                    false,
                ));
            };
            if !ask(
                h,
                "Karu · Cancelar recordatorio",
                &format!("¿Cancelar el recordatorio r{id}, o borrarlo si ya finalizó?"),
            ) {
                return None;
            }
            Some(from_result(
                with_db(|db| {
                    if db.cancel_task(id)? {
                        Ok("Recordatorio cancelado.".into())
                    } else if db.delete_task(id)? {
                        Ok("Recordatorio borrado.".into())
                    } else {
                        Ok("No existe o no se puede cancelar.".into())
                    }
                }),
                true,
            ))
        }
        VIEW_AUDIT => Some(from_result(
            with_db(|db| {
                let entries = db.audit_entries()?;
                let mut lines=vec!["Registro local (solo categoría, resultado e ID; sin texto, capturas, rutas ni claves).".into()];
                for e in entries.into_iter().take(20) {
                    lines.push(format!(
                        "#{} · {} · {} · UTC {}",
                        e.id, e.action, e.outcome, e.created_at
                    ));
                }
                if lines.len() == 1 {
                    lines.push("Sin entradas.".into());
                }
                Ok(lines.join("\n"))
            }),
            false,
        )),
        WIPE => {
            if !ask(h,"Karu · Borrado completo","¿Borrar definitivamente toda la memoria de disco, todos los recordatorios y el registro local, y desactivar la memoria?"){return None}
            Some(from_result(
                with_db(Store::clear_all).map(|_| {
                    ENABLED.set(false);
                    CONVERSATION.with_borrow_mut(Session::clear);
                    "Datos locales borrados; memoria apagada.".into()
                }),
                false,
            ))
        }
        _ => None,
    }
}

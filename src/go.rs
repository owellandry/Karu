//! Synchronous native WinHTTP on the agent worker. No shell/CLI, redirect,
//! implicit model fallback or retry: a retry could spend quota or repeat a turn.
type R<T> = Result<T, &'static str>;
fn validate(key: &str, session: &str, body: &[u8]) -> R<()> {
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("Clave Go no válida");
    }
    if session.is_empty()
        || session.len() > 128
        || !session
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
    {
        return Err("Identificador de sesión Go no válido");
    }
    if body.is_empty() || body.len() > crate::brain::REQUEST_LIMIT {
        return Err("Tamaño de petición Go no válido");
    }
    Ok(())
}
fn status_code(code: u32) -> R<()> {
    match code {
        200 => Ok(()),
        400 => Err("Go rechazó el modelo o el formato de la petición (400)"),
        401 => Err("Clave de OpenCode Go no válida (401)"),
        403 => Err("Acceso Go denegado: revisa suscripción, modelo y región del workspace (403)"),
        404 => Err("Modelo o servicio Go no disponible (404)"),
        408 | 504 => Err("Se agotó el tiempo de la petición Go"),
        413 => Err("Petición demasiado grande para Go (413)"),
        429 => Err("Go alcanzó el límite de solicitudes o cuota (429)"),
        500..=599 => Err("OpenCode Go no está disponible en este momento"),
        _ => Err("Respuesta HTTP inesperada de OpenCode Go"),
    }
}
#[cfg(windows)]
pub use native::send;
#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
        time::{Duration, Instant},
    };
    use windows_sys::{
        core::w,
        Win32::{Foundation::GetLastError, Networking::WinHttp::*},
    };

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    fn handle(p: *mut c_void) -> R<Handle> {
        if p.is_null() {
            Err(network_error())
        } else {
            Ok(Handle(p))
        }
    }
    fn network_error() -> &'static str {
        if unsafe { GetLastError() } == ERROR_WINHTTP_TIMEOUT {
            "OpenCode Go tardó demasiado en responder"
        } else {
            "No se pudo comunicar con OpenCode Go"
        }
    }
    fn check(v: i32) -> R<()> {
        if v == 0 {
            Err(network_error())
        } else {
            Ok(())
        }
    }
    pub fn send(key: &str, session: &str, body: &[u8], cancel: &dyn Fn() -> bool) -> R<Vec<u8>> {
        validate(key, session, body)?;
        let started = Instant::now();
        let active = || {
            if cancel() {
                Err("Tarea cancelada")
            } else if started.elapsed() > Duration::from_secs(50) {
                Err("La petición Go agotó su tiempo")
            } else {
                Ok(())
            }
        };
        active()?;
        unsafe {
            let client = handle(WinHttpOpen(
                w!("Karu/1.0"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            check(WinHttpSetTimeouts(client.0, 5000, 6000, 10000, 30000))?;
            let host = handle(WinHttpConnect(client.0, w!("opencode.ai"), 443, 0))?;
            let req = handle(WinHttpOpenRequest(
                host.0,
                w!("POST"),
                w!("/inference/go/openai/v1/chat/completions"),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            check(WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast(),
                size_of::<u32>() as _,
            ))?;
            let headers:Vec<u16>=format!("Content-Type: application/json\r\nAccept: application/json\r\nAuthorization: Bearer {key}\r\nx-opencode-session: {session}\r\n").encode_utf16().collect();
            active()?;
            check(WinHttpSendRequest(
                req.0,
                headers.as_ptr(),
                headers.len() as _,
                body.as_ptr().cast(),
                body.len() as _,
                body.len() as _,
                0,
            ))?;
            active()?;
            check(WinHttpReceiveResponse(req.0, null_mut()))?;
            active()?;
            let mut status = 0u32;
            let mut len = size_of::<u32>() as u32;
            check(WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut(),
            ))?;
            status_code(status)?;
            let mut out = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                active()?;
                let mut n = 0;
                check(WinHttpReadData(
                    req.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as _,
                    &mut n,
                ))?;
                active()?;
                if n == 0 {
                    break;
                }
                if out.len() + n as usize > crate::brain::LIMIT {
                    return Err("Respuesta de Go demasiado grande");
                }
                out.extend_from_slice(&buf[..n as usize]);
            }
            Ok(out)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_messages_are_local_and_do_not_retry() {
        assert!(status_code(200).is_ok());
        for code in [300, 400, 401, 403, 404, 408, 413, 429, 500, 503] {
            assert!(status_code(code).is_err());
        }
        assert_ne!(status_code(401), status_code(403));
    }
    #[test]
    fn unsafe_headers_oversize_and_cancel_never_open_a_connection() {
        for (key, sess) in [
            ("", "task"),
            ("key\r\nextra", "task"),
            ("key", ""),
            ("key", "a\nX:1"),
        ] {
            assert!(validate(key, sess, b"{}").is_err());
        }
        assert!(validate(
            "key",
            "session-1",
            &vec![0; crate::brain::REQUEST_LIMIT + 1]
        )
        .is_err());
        #[cfg(windows)]
        assert_eq!(send("key", "task", b"{}", &|| true), Err("Tarea cancelada"));
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Opt-in: uses two Go requests with fictional app data, no audio/screen or desktop effects."]
    fn live_go() {
        let key =
            std::env::var("OPENCODE_GO_API_KEY").expect("Configura OPENCODE_GO_API_KEY localmente");
        let model = crate::brain::configured_model().unwrap();
        let mut task=crate::brain::Conversation::new("Busca la aplicación Ficticia con list_apps. No la abras. Tras recibir el resultado, informa si la encontraste sin más herramientas.",&model,false).unwrap();
        let session = format!(
            "karu-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
        let reply = send(&key, &session, &task.request().unwrap(), &|| false).unwrap();
        let Ok(crate::brain::Reply::Call(call)) = task.receive(&reply) else {
            panic!("El modelo no propuso ninguna búsqueda");
        };
        assert!(matches!(call.action, crate::brain::Action::ListApps { .. }));
        task.tool_result(
            &call.id,
            serde_json::json!({"ok":true,"apps":[{"app_id":"mock_1","name":"Ficticia"}]}),
            None,
        )
        .unwrap();
        let reply = send(&key, &session, &task.request().unwrap(), &|| false).unwrap();
        assert!(matches!(
            task.receive(&reply),
            Ok(crate::brain::Reply::Final(_))
        ));
    }
}

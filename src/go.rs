// Fixed HTTPS origin. Never follow redirects with the subscription key.
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};
type R<T> = Result<T, &'static str>;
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
        Err("No se pudo conectar a Go")
    } else {
        Ok(Handle(p))
    }
}
fn check(v: i32) -> R<()> {
    if v == 0 {
        Err("Error de red en OpenCode Go")
    } else {
        Ok(())
    }
}
pub fn send(key: &str, session: &str, body: &[u8]) -> R<Vec<u8>> {
    if key.is_empty() || !key.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("Clave Go no válida");
    }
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
            4,
        ))?;
        let headers:Vec<u16>=format!("Content-Type: application/json\r\nAuthorization: Bearer {key}\r\nx-opencode-session: {session}\r\n").encode_utf16().collect();
        check(WinHttpSendRequest(
            req.0,
            headers.as_ptr(),
            headers.len() as _,
            body.as_ptr().cast(),
            body.len() as _,
            body.len() as _,
            0,
        ))?;
        check(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0u32;
        let mut len = 4;
        check(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        ))?;
        match status {
            200 => {}
            401 | 403 => return Err("Go rechazó la clave o el acceso"),
            429 => return Err("Cuota de Go agotada"),
            _ => return Err("Error de OpenCode Go"),
        }
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            check(WinHttpReadData(
                req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as _,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            if out.len() + n as usize > crate::brain::LIMIT {
                return Err("Respuesta demasiado grande");
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
        Ok(out)
    }
}

#[cfg(test)]
#[test]
#[ignore = "Opt-in: uses one Go request. No screen or catalog."]
fn live_go() {
    let key = std::env::var("OPENCODE_GO_API_KEY").expect("OPENCODE_GO_API_KEY");
    let body = crate::brain::request(
        "Responde con el mensaje listo y finaliza.",
        &[],
        &[],
        &[],
        None,
    );
    let reply = send(&key, &format!("karu-test-{}", std::process::id()), &body).unwrap();
    assert!(matches!(
        crate::brain::parse(&reply, 0, 0, None),
        Ok(crate::brain::Step::Finish { .. })
    ));
}

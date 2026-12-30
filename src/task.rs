//! Bounded model/tool conversation. The model is never an operating-system authority.
use crate::brain::{self, Action, Conversation, Reply};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

pub struct ToolResult {
    pub data: Value,
    pub image: Option<String>,
    /// A locally verified fact or explicit uncertainty, never model-generated.
    pub evidence: Option<String>,
}
impl ToolResult {
    pub fn data(data: Value) -> Self {
        Self {
            data,
            image: None,
            evidence: None,
        }
    }
    pub fn failure(msg: &str) -> Self {
        Self::data(json!({"ok":false,"status":"blocked","reason":msg}))
    }
    pub fn effect(data: Value, evidence: String) -> Self {
        Self {
            data,
            image: None,
            evidence: Some(evidence),
        }
    }
}
#[derive(Debug)]
pub struct Outcome {
    pub answer: String,
    pub evidence: Vec<String>,
}
impl Outcome {
    pub fn display(&self) -> String {
        if self.evidence.is_empty() {
            format!("Sin acciones locales verificadas.\nGo: {}", self.answer)
        } else {
            format!(
                "Evidencia local: {}\nGo: {}",
                self.evidence.join(" · "),
                self.answer
            )
        }
    }
}
#[derive(Debug)]
pub struct RunError {
    pub message: &'static str,
    pub evidence: Vec<String>,
}
impl RunError {
    pub fn display(&self) -> String {
        if self.evidence.is_empty() {
            self.message.into()
        } else {
            format!(
                "{} · Evidencia local: {}",
                self.message,
                self.evidence.join(" · ")
            )
        }
    }
}
fn mutating(a: &Action) -> bool {
    matches!(
        a,
        Action::OpenApp { .. }
            | Action::FocusWindow { .. }
            | Action::Click { .. }
            | Action::Fill { .. }
            | Action::ClickPoint { .. }
            | Action::Scroll { .. }
    )
}
/// Tests inject a transport and executor; the real implementation uses the same
/// conversation, checks, budgets and result correlation.
pub fn run(
    mut conversation: Conversation,
    mut transport: impl FnMut(&[u8]) -> Result<Vec<u8>, &'static str>,
    mut execute: impl FnMut(&Action) -> ToolResult,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(&str),
) -> Result<Outcome, RunError> {
    let start = Instant::now();
    let check = || {
        if cancelled() {
            Err("Tarea cancelada")
        } else if start.elapsed() > Duration::from_secs(180) {
            Err("Se agotó el tiempo de tarea")
        } else {
            Ok(())
        }
    };
    let mut actions = 0usize;
    let mut mutations = BTreeSet::new();
    let mut last: Option<String> = None;
    let mut evidence = Vec::new();
    let result = (|| -> Result<String, &'static str> {
        loop {
            check()?;
            progress("Go · pensando…");
            let body = conversation.request()?;
            check()?;
            let bytes = transport(&body)?;
            drop(body);
            check()?;
            match conversation.receive(&bytes)? {
                Reply::Final(answer) => return Ok(answer),
                Reply::Call(call) => {
                    if actions >= brain::STEPS {
                        return Err("Límite de herramientas alcanzado");
                    }
                    actions += 1;
                    // Fingerprints are local only. Repeated mutation is never dispatched;
                    // identical consecutive reads are also treated as lack of progress.
                    let signature = format!("{:?}", call.action);
                    if last.as_deref() == Some(&signature)
                        || (mutating(&call.action) && !mutations.insert(signature.clone()))
                    {
                        return Err("Acción repetida sin evidencia nueva. Tarea detenida");
                    }
                    last = Some(signature);
                    check()?;
                    progress(match &call.action {
                        Action::ListApps { .. } => "Buscando aplicaciones…",
                        Action::OpenApp { .. } => "Abriendo y verificando…",
                        Action::ListWindows => "Observando ventanas…",
                        Action::FocusWindow { .. } => "Cambiando ventana…",
                        Action::InspectUi { .. } => "Inspeccionando ventana…",
                        _ => "Revisando acción…",
                    });
                    let result = execute(&call.action);
                    // Retain evidence even on a partial/unverified action: a dispatched
                    // action cannot be undone simply because verification fails.
                    if let Some(fact) = result.evidence {
                        if evidence.len() < brain::STEPS {
                            evidence.push(fact);
                        }
                    }
                    check()?;
                    conversation.tool_result(&call.id, result.data, result.image.as_deref())?;
                }
            }
        }
    })();
    match result {
        Ok(answer) => Ok(Outcome { answer, evidence }),
        Err(message) => Err(RunError { message, evidence }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    fn reply(id: &str, name: &str, args: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}}]}}]})).unwrap()
    }
    fn final_text(s: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":s}}]})).unwrap()
    }
    #[test]
    fn model_tool_result_model_round_trip_has_correlated_os_evidence() {
        let c = Conversation::new("Abre la aplicación", brain::MODEL, false).unwrap();
        let calls = Cell::new(0);
        let out = run(
            c,
            |req| {
                let v: Value = serde_json::from_slice(req).unwrap();
                let msgs = v["messages"].as_array().unwrap();
                let n = calls.get();
                calls.set(n + 1);
                match n {
                    0 => Ok(reply("c1", "list_apps", json!({"query":"editor"}))),
                    1 => {
                        assert!(msgs.iter().any(|m| m["role"] == "tool"
                            && m["tool_call_id"] == "c1"
                            && m.to_string().contains("app-1")));
                        Ok(reply("c2", "open_app", json!({"app_id":"app-1"})))
                    }
                    _ => {
                        assert!(msgs.iter().any(|m| m["role"] == "tool"
                            && m["tool_call_id"] == "c2"
                            && m.to_string().contains("window_observed")));
                        Ok(final_text("La aplicación está lista."))
                    }
                }
            },
            |a| match a {
                Action::ListApps { .. } => {
                    ToolResult::data(json!({"ok":true,"apps":[{"app_id":"app-1","name":"Editor"}]}))
                }
                Action::OpenApp { app_id } => {
                    assert_eq!(app_id, "app-1");
                    ToolResult::effect(
                        json!({"ok":true,"status":"window_observed"}),
                        "Ventana de Editor observada".into(),
                    )
                }
                _ => panic!("unexpected"),
            },
            || false,
            |_| {},
        )
        .unwrap();
        assert_eq!(calls.get(), 3);
        assert_eq!(out.evidence, ["Ventana de Editor observada"]);
        assert!(out.display().contains("Evidencia local"));
    }
    #[test]
    fn model_claim_alone_is_not_local_evidence() {
        let c = Conversation::new("Abre Chrome", brain::MODEL, false).unwrap();
        let out = run(
            c,
            |_| Ok(final_text("Listo.")),
            |_| panic!("no tools"),
            || false,
            |_| {},
        )
        .unwrap();
        assert!(out.display().contains("Sin acciones locales verificadas"));
    }
    #[test]
    fn identical_mutating_call_is_not_dispatched_twice() {
        let c = Conversation::new("abre", brain::MODEL, false).unwrap();
        let calls = Cell::new(0);
        let dispatched = Cell::new(0);
        let result = run(
            c,
            |_| {
                let n = calls.get() + 1;
                calls.set(n);
                Ok(reply(
                    &format!("c{n}"),
                    "open_app",
                    json!({"app_id":"app-1"}),
                ))
            },
            |_| {
                dispatched.set(dispatched.get() + 1);
                ToolResult::failure("No disponible")
            },
            || false,
            |_| {},
        );
        assert!(result.is_err());
        assert_eq!(dispatched.get(), 1);
    }
    #[test]
    fn cancellation_after_transport_prevents_tool_dispatch() {
        let c = Conversation::new("abre", brain::MODEL, false).unwrap();
        let cancel = Cell::new(false);
        let result = run(
            c,
            |_| {
                cancel.set(true);
                Ok(reply("c1", "open_app", json!({"app_id":"app-1"})))
            },
            |_| panic!("must not dispatch"),
            || cancel.get(),
            |_| {},
        );
        assert_eq!(result.unwrap_err().message, "Tarea cancelada");
    }
}

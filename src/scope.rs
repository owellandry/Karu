//! Local scope checks. A model response can propose an action but cannot expand
//! the user's approved task. Uncertain/destructive actions need specific review.
use crate::commands::{normalize, Target};

pub fn risky_app(target: &Target) -> bool {
    if target.profile.is_some() {
        return true;
    }
    let name = target
        .exe
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let sensitive = name.contains("installer")
        || name.contains("uninstall")
        || name.contains("updater")
        || name.starts_with("setup");
    sensitive
        || [
            "setup",
            "install",
            "uninstall",
            "remover",
            "update",
            "updater",
            "regedit",
            "msiexec",
            "taskmgr",
            "systemsettings",
            "control",
            "cmd",
            "powershell",
            "pwsh",
            "wscript",
            "cscript",
            "mshta",
            "rundll32",
            "regsvr32",
            "terminal",
            "conhost",
            "bash",
            "wsl",
        ]
        .iter()
        .any(|n| name == *n || name.contains(&format!("{n}-")) || name.contains(&format!("{n}_")))
}
pub fn negated_launch(goal: &str) -> bool {
    let goal = normalize(goal);
    [
        "no abre",
        "no abras",
        "no abrir",
        "no inicies",
        "no iniciar",
        "no ejecutes",
        "sin abrir",
        "sin iniciar",
        "no lo abras",
        "don't open",
        "do not open",
        "without opening",
    ]
    .iter()
    .any(|s| goal.contains(s))
}
fn words(input: &str) -> Vec<&str> {
    input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}
pub fn named_target(goal: &str, names: &[String]) -> bool {
    if negated_launch(goal) {
        return false;
    }
    let input = normalize(goal);
    let tokens = words(&input);
    if tokens
        .iter()
        .any(|w| matches!(*w, "o" | "or" | "quizá" | "quizas" | "talvez"))
    {
        return false;
    }
    for (i, verb) in tokens.iter().enumerate() {
        if !matches!(
            *verb,
            "abre"
                | "abrir"
                | "inicia"
                | "iniciar"
                | "lanza"
                | "ejecuta"
                | "ve"
                | "entra"
                | "activa"
                | "cambia"
                | "enfoca"
                | "enfocar"
                | "open"
                | "focus"
                | "launch"
        ) {
            continue;
        }
        if i > 0 && matches!(tokens[i - 1], "no" | "sin" | "not" | "don't") {
            continue;
        }
        let mut start = i + 1;
        while tokens.get(start).is_some_and(|w| {
            matches!(
                *w,
                "a" | "al"
                    | "en"
                    | "el"
                    | "la"
                    | "app"
                    | "aplicación"
                    | "aplicacion"
                    | "programa"
                    | "navegador"
                    | "the"
                    | "to"
            )
        }) {
            start += 1
        }
        for name in names {
            let name = normalize(name);
            let alias = words(&name);
            if name.chars().count() >= 3
                && !alias.is_empty()
                && tokens
                    .get(start..)
                    .is_some_and(|tail| tail.starts_with(&alias))
            {
                return true;
            }
        }
    }
    false
}
pub fn navigation_control(label: &str) -> bool {
    // Coordinate clicks, fills and unknown labels aren't semantically verifiable.
    // Only unambiguous navigation controls can be invoked without another prompt.
    matches!(
        normalize(label).as_str(),
        "atrás"
            | "adelante"
            | "anterior"
            | "siguiente página"
            | "página anterior"
            | "expandir"
            | "contraer"
            | "back"
            | "forward"
            | "previous page"
            | "next page"
            | "expand"
            | "collapse"
            | "menú de navegación"
            | "navigation menu"
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic_grant_never_expands_ambiguous_or_negative_intent() {
        let names = vec!["google chrome".into(), "chrome".into()];
        assert!(named_target(
            "abre Google Chrome y busca documentación",
            &names
        ));
        assert!(!named_target("qué es Google Chrome", &names));
        assert!(!named_target("no abras Chrome", &names));
        assert!(!named_target("abre Chromev2", &names));
        assert!(!named_target("abre un navegador", &names));
        assert!(!named_target("abre Firefox y busca Chrome", &names));
        assert!(!named_target("abre Chrome o Edge", &names));
        assert!(!named_target("no uses Chrome, abre Firefox", &names));
        assert!(named_target(
            "abre la aplicación Google Chrome y revisa documentación",
            &names
        ));
    }
    #[test]
    fn risky_app_and_control_review() {
        let target = |path: &str| Target {
            exe: path.into(),
            profile: None,
        };
        assert!(!risky_app(&target("chrome.exe")));
        assert!(risky_app(&target("powershell.exe")));
        assert!(risky_app(&target("setup.exe")));
        assert!(navigation_control("Atrás"));
        for label in [
            "Enviar",
            "Comprar",
            "Borrar",
            "Sí",
            "Aceptar",
            "Confirmar",
            "Iniciar sesión",
            "Siguiente",
        ] {
            assert!(!navigation_control(label));
        }
    }
}

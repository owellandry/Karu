use std::collections::BTreeMap;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Chrome,
    Profile(String),
    Site(&'static str),
    Notes,
    Calculator,
    Mute,
    Ambiguous,
    Reject,
}
pub type Commands = BTreeMap<String, Action>;
pub fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn directory(s: &str) -> bool {
    s == "Default"
        || s.strip_prefix("Profile ")
            .is_some_and(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
}
fn alias(map: &mut Commands, name: &str, dir: &str) {
    let name = normalize(name);
    if !(2..=48).contains(&name.len()) || !name.chars().all(|c| c.is_alphanumeric() || c == ' ') {
        return;
    }
    for prefix in [
        "ve al perfil de",
        "cambia al perfil de",
        "abre el perfil de",
        "abre chrome con el perfil de",
        "abre crom con el perfil de",
        "abre chrome y ve al perfil de",
        "abre crom y ve al perfil de",
    ] {
        let action = Action::Profile(dir.to_owned());
        map.entry(format!("{prefix} {name}"))
            .and_modify(|v| {
                if *v != action {
                    *v = Action::Ambiguous
                }
            })
            .or_insert(action);
    }
}
pub fn catalog(data: &[u8]) -> Commands {
    use Action::*;
    let mut map = Commands::new();
    for (a, phrases) in [
        (
            Chrome,
            &[
                "abre chrome",
                "abre google chrome",
                "abre crom",
                "abre crome",
                "abre gúgol crom",
            ][..],
        ),
        (Notes, &["abre notas", "abre el bloc de notas"]),
        (Calculator, &["abre la calculadora", "abre calculadora"]),
        (Mute, &["silencia el micrófono", "deja de escuchar"]),
        (
            Site("https://www.youtube.com/"),
            &["abre youtube", "ve a youtube", "abre yutub"],
        ),
        (
            Site("https://mail.google.com/"),
            &["abre gmail", "ve a gmail", "abre yimeil"],
        ),
        (Site("https://github.com/"), &["abre github", "ve a github"]),
        (
            Reject,
            &[
                "cancelar",
                "detente",
                "no abras chrome",
                "no abras crom",
                "abre chrome en incógnito",
                "no abras notas",
                "no abras la calculadora",
            ],
        ),
    ] {
        for &p in phrases {
            map.insert(p.into(), a.clone());
        }
    }
    if let Ok(json) = serde_json::from_slice::<serde_json::Value>(data) {
        if let Some(cache) = json
            .pointer("/profile/info_cache")
            .and_then(|v| v.as_object())
        {
            for (dir, info) in cache {
                if !directory(dir) || info["is_omitted"] == true || info["is_ephemeral"] == true {
                    continue;
                }
                for key in ["name", "gaia_name", "user_name"] {
                    if let Some(raw) = info[key].as_str() {
                        let name = raw
                            .split('@')
                            .next()
                            .unwrap_or("")
                            .replace(['.', '_', '-'], " ");
                        alias(&mut map, &name, dir);
                        if normalize(&name).replace(' ', "") == "owellandry" {
                            for variant in ["owellandry", "owel andri", "o wel andri", "ouel andri"]
                            {
                                alias(&mut map, variant, dir)
                            }
                        }
                    }
                }
            }
        }
    }
    map
}
pub fn recognized(rules: &[Action], id: u32, confidence: i8) -> Option<Action> {
    if confidence < 0 {
        return None;
    }
    rules
        .get(id.checked_sub(1)? as usize)
        .filter(|a| **a != Action::Reject)
        .cloned()
}
#[cfg(windows)]
pub fn root() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(r"Google\Chrome\User Data"))
}
#[cfg(windows)]
pub fn load() -> Commands {
    use std::io::Read;
    let mut data = vec![];
    if let Some(file) = root().and_then(|r| std::fs::File::open(r.join("Local State")).ok()) {
        let _ = file.take(8 * 1024 * 1024).read_to_end(&mut data);
    }
    catalog(&data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles() {
        let m=catalog(br#"{"profile":{"info_cache":{"Default":{"name":"Work"},"Profile 3":{"user_name":"owellandry@example.org","name":"Work"},"../evil":{"name":"bad"}}}}"#);
        for p in [
            "Ve al perfil de Owellandry",
            "abre crom con el perfil de o wel andri",
            "abre chrome y ve al perfil de owellandry",
        ] {
            assert_eq!(m[&normalize(p)], Action::Profile("Profile 3".into()))
        }
        assert_eq!(m["ve al perfil de work"], Action::Ambiguous);
        assert!(!m.contains_key("ve al perfil de bad"));
        assert!(!m.keys().any(|k| k.contains('@')));
    }
    #[test]
    fn commands() {
        let m = catalog(b"invalid");
        assert_eq!(m[&normalize(" Abre   Chrome ")], Action::Chrome);
        assert_eq!(m["abre notas"], Action::Notes);
        assert_eq!(m["deja de escuchar"], Action::Mute);
        assert!(!m.contains_key("abre chrome & calc"));
        assert!(!m.contains_key("ve al perfil de alguien"));
    }
    #[test]
    fn ignore_noise() {
        let r = [Action::Chrome, Action::Reject];
        assert_eq!(recognized(&r, 1, 0), Some(Action::Chrome));
        for (id, c) in [(0, 1), (1, -1), (2, 1), (3, 1)] {
            assert_eq!(recognized(&r, id, c), None)
        }
    }
}

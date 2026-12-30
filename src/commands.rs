// Local resources are discovered, never supplied as executable paths by the model.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub exe: PathBuf,
    pub profile: Option<String>,
}
pub type Catalog = BTreeMap<String, Option<Target>>;
pub fn normalize(s: &str) -> String {
    s.trim()
        .trim_end_matches(['.', '!', '?'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
pub fn add(map: &mut Catalog, name: &str, target: Target) {
    let key = normalize(name);
    if key.len() < 2 || key.len() > 90 || key.chars().any(char::is_control) || map.len() >= 600 {
        return;
    }
    map.entry(key)
        .and_modify(|old| {
            if old.as_ref() != Some(&target) {
                *old = None
            }
        })
        .or_insert(Some(target));
}
pub fn app(map: &mut Catalog, name: &str, exe: PathBuf) {
    let stem = exe
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let target = Target { exe, profile: None };
    add(map, name, target.clone());
    add(map, &stem, target.clone());
    // Derive a Spanish spelling for English stems, only for discovered apps.
    if stem.ends_with('e') && stem.contains("ch") {
        let spoken = stem.trim_end_matches('e').replace("ch", "c");
        add(map, &spoken, target);
    }
}
pub fn profiles(map: &mut Catalog, exe: &Path, data: &[u8]) {
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(data) else {
        return;
    };
    let Some(cache) = json
        .pointer("/profile/info_cache")
        .and_then(|v| v.as_object())
    else {
        return;
    };
    for (dir, info) in cache {
        if !(dir == "Default"
            || dir.strip_prefix("Profile ").is_some_and(|n| {
                !n.is_empty() && n.len() < 10 && n.bytes().all(|b| b.is_ascii_digit())
            }))
            || info["is_omitted"] == true
            || info["is_ephemeral"] == true
        {
            continue;
        }
        for key in ["name", "gaia_name", "user_name"] {
            if let Some(raw) = info[key].as_str() {
                let name = raw.split('@').next().unwrap_or_default().trim();
                if !name.is_empty() {
                    add(
                        map,
                        &format!("perfil de {name}"),
                        Target {
                            exe: exe.into(),
                            profile: Some(dir.clone()),
                        },
                    );
                }
            }
        }
    }
}
pub fn local<'a>(map: &'a Catalog, input: &str) -> Option<&'a Option<Target>> {
    let text = normalize(input);
    let name = [
        "abre ",
        "inicia ",
        "abrir ",
        "ve a ",
        "ve al ",
        "cambia al ",
    ]
    .iter()
    .find_map(|p| text.strip_prefix(p))?;
    let name = name
        .strip_prefix("el ")
        .or_else(|| name.strip_prefix("la "))
        .unwrap_or(name);
    if let Some(item) = map.get(name) {
        return Some(item);
    }
    // Only accept a compound request if both targets belong to the same browser.
    if let Some((app, who)) = name
        .split_once(" con el perfil de ")
        .or_else(|| name.split_once(" y ve al perfil de "))
    {
        let target = map.get(&format!("perfil de {who}"))?;
        if target.as_ref()?.exe == map.get(app)?.as_ref()?.exe {
            return Some(target);
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phonetic_alias_requires_installation() {
        let mut map = Catalog::new();
        assert!(local(&map, "abre crom").is_none());
        app(&mut map, "Google Chrome", "chrome.exe".into());
        assert_eq!(local(&map, "abre crom."), local(&map, "abre google chrome"));
        assert!(local(&map, "abre crom").is_some());
    }
    #[test]
    fn dynamic() {
        let mut c = Catalog::new();
        app(&mut c, "My Editor", "edit.exe".into());
        assert_eq!(local(&c, "Abre MY editor."), local(&c, "inicia edit"));
        assert!(local(&c, "abre edit").is_some());
        for x in [
            "no abras edit",
            "abre edit y borra algo",
            "abre edit & calc",
            "abre github",
        ] {
            assert!(local(&c, x).is_none())
        }
        app(&mut c, "My Editor", "other.exe".into());
        assert_eq!(local(&c, "abre my editor"), Some(&None));
    }
    #[test]
    fn profile() {
        let mut c = Catalog::new();
        app(&mut c, "Browser", "browser.exe".into());
        profiles(&mut c,Path::new("browser.exe"),br#"{"profile":{"info_cache":{"Default":{"name":"Work"},"Profile 3":{"user_name":"nick@example.org","name":"Work"},"../evil":{"name":"bad"}}}}"#);
        assert_eq!(
            local(&c, "ve al perfil de Nick")
                .unwrap()
                .as_ref()
                .unwrap()
                .profile
                .as_deref(),
            Some("Profile 3")
        );
        assert_eq!(
            local(&c, "abre browser con el perfil de nick"),
            local(&c, "ve al perfil de Nick")
        );
        assert_eq!(local(&c, "ve al perfil de work"), Some(&None));
        assert!(local(&c, "ve al perfil de bad").is_none());
    }
}

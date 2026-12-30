// Local resources are discovered, never supplied as executable paths by the model.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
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
/// Opaque IDs are stable for one discovery snapshot/task. Names can be aliases
/// of the same installed resource, but the model never receives executable paths.
#[derive(Debug, Clone)]
pub struct AppEntry {
    pub id: String,
    pub names: Vec<String>,
    pub target: Target,
}
pub struct AppIndex {
    entries: Vec<AppEntry>,
}
impl AppIndex {
    pub fn new(catalog: &Catalog) -> Self {
        let mut grouped: BTreeMap<Target, Vec<String>> = BTreeMap::new();
        for (name, target) in catalog {
            if let Some(target) = target {
                grouped
                    .entry(target.clone())
                    .or_default()
                    .push(name.clone());
            }
        }
        let entries = grouped
            .into_iter()
            .enumerate()
            .map(|(i, (target, mut names))| {
                names.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
                AppEntry {
                    id: format!("app-{}", i + 1),
                    names,
                    target,
                }
            })
            .collect();
        Self { entries }
    }
    pub fn get(&self, id: &str) -> Option<&AppEntry> {
        self.entries.iter().find(|e| e.id == id)
    }
    pub fn search(&self, query: &str) -> Vec<&AppEntry> {
        let query = normalize(query);
        let words: Vec<_> = query.split_whitespace().collect();
        let mut found: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| {
                if entry.target.profile.is_some()
                    && (query.is_empty()
                        || !entry
                            .names
                            .iter()
                            .any(|n| words.iter().all(|w| n.contains(w))))
                {
                    return false;
                }
                query.is_empty()
                    || entry
                        .names
                        .iter()
                        .any(|n| words.iter().all(|w| n.contains(w)))
            })
            .collect();
        found.sort_by(|a, b| {
            (!a.names.iter().any(|n| n == &query))
                .cmp(&(!b.names.iter().any(|n| n == &query)))
                .then(a.id.cmp(&b.id))
        });
        found.truncate(40);
        found
    }
}
impl AppEntry {
    pub fn name(&self) -> &str {
        self.names
            .first()
            .map(String::as_str)
            .unwrap_or("Aplicación")
    }
}
pub fn voice_context(map: &Catalog) -> Vec<String> {
    map.iter()
        .filter_map(|(name, target)| {
            target
                .as_ref()
                .filter(|t| t.profile.is_none())
                .map(|_| name.clone())
        })
        .take(96)
        .collect()
}
/// A later spoken confirmation can execute only a visible, reviewed, unique local draft.
/// No text (even a model-generated name) can grant an arbitrary executable or remote plan.
pub fn voice_confirmation(map: &Catalog, draft: &str, is_voice_draft: bool, spoken: &str) -> bool {
    is_voice_draft
        && normalize(spoken) == "confirma esta orden"
        && local(map, draft).is_some_and(Option::is_some)
}
/// Suggest a nearby discovered name for an explicit *review*, never execution.
/// A competing target within one edit makes the suggestion ambiguous.
pub fn suggest<'a>(map: &'a Catalog, input: &str) -> Option<(&'a str, &'a Target)> {
    if local(map, input).is_some() {
        return None;
    }
    let norm = normalize(input);
    let name = ["abre ", "inicia ", "abrir "]
        .iter()
        .find_map(|p| norm.strip_prefix(p))?;
    let name = name
        .strip_prefix("el ")
        .or_else(|| name.strip_prefix("la "))
        .unwrap_or(name);
    let count = name.chars().count();
    if !(4..=90).contains(&count)
        || name
            .split_whitespace()
            .any(|w| matches!(w, "y" | "con" | "perfil" | "después" | "luego"))
        || !name.chars().all(|c| c.is_alphanumeric() || c == ' ')
    {
        return None;
    }
    let threshold = if count >= 10 { 3 } else { 2 };
    let mut choices: Vec<(usize, &str, &Target)> = map
        .iter()
        .filter_map(|(key, target)| {
            let target = target.as_ref().filter(|a| a.profile.is_none())?;
            let distance = edit_distance(name, key);
            (distance <= threshold + 1).then_some((distance, key.as_str(), target))
        })
        .collect();
    choices.sort_by_key(|(d, _, _)| *d);
    let &(score, key, target) = choices.first()?;
    if score > threshold
        || choices
            .iter()
            .skip(1)
            .any(|(d, _, other)| *other != target && *d <= score + 1)
    {
        return None;
    }
    Some((key, target))
}
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, &y) in b.iter().enumerate() {
            current.push(
                (current[j] + 1)
                    .min(previous[j + 1] + 1)
                    .min(previous[j] + usize::from(x != y)),
            );
        }
        previous = current;
    }
    previous[b.len()]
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
    fn app_names_are_discovered_not_phonetically_invented() {
        let mut map = Catalog::new();
        app(&mut map, "Google Chrome", "chrome.exe".into());
        assert!(local(&map, "abre crom").is_none());
        assert!(local(&map, "abre un abanico").is_none());
        assert!(local(&map, "abre google chrome").is_some());
    }
    #[test]
    fn confirmation_requires_unique_visible_local_name() {
        let mut c = Catalog::new();
        app(&mut c, "Google Chrome", "chrome.exe".into());
        assert!(voice_confirmation(
            &c,
            "abre google chrome",
            true,
            "Confirma esta orden."
        ));
        for (draft, visible, spoken) in [
            ("abre google chrome", false, "Confirma esta orden"),
            ("abre un abanico", true, "Confirma esta orden"),
            ("abre crom", true, "Confirma esta orden"),
            ("abre google chrome", true, "abre google chrome"),
            (
                "abre google chrome y revisa mis repos",
                true,
                "Confirma esta orden",
            ),
        ] {
            assert!(!voice_confirmation(&c, draft, visible, spoken));
        }
        app(&mut c, "Google Chrome", "other.exe".into());
        assert!(!voice_confirmation(
            &c,
            "abre google chrome",
            true,
            "Confirma esta orden"
        ));
    }
    #[test]
    fn acoustic_context_comes_from_discovery() {
        let mut c = Catalog::new();
        app(&mut c, "My Editor", "editor.exe".into());
        assert!(voice_context(&c).contains(&"my editor".into()));
        assert!(!voice_context(&c).contains(&"chrome".into()));
    }
    #[test]
    fn suggest_does_not_invent_alias_or_choose_ambiguous_target() {
        let mut map = Catalog::new();
        app(&mut map, "Google Chrome", "chrome.exe".into());
        assert!(local(&map, "abre google cron").is_none());
        assert_eq!(
            suggest(&map, "abre google cron").map(|(name, _)| name),
            Some("google chrome")
        );
        assert!(suggest(&map, "abre un abanico").is_none());
        assert!(suggest(&map, "no abras google cron").is_none());
        assert!(suggest(&map, "abre google cron y borra algo").is_none());
        app(&mut map, "Google Crome", "other.exe".into());
        assert!(suggest(&map, "abre google cron").is_none());
    }
    #[test]
    fn session_ids_are_stable_unique_and_never_accept_paths() {
        let mut c = Catalog::new();
        app(&mut c, "Google Chrome", "C:/Apps/chrome.exe".into());
        app(&mut c, "Otro editor", "C:/Apps/editor.exe".into());
        let index = AppIndex::new(&c);
        let chrome = index.search("chrome");
        assert_eq!(chrome.len(), 1);
        assert_eq!(chrome[0].name(), "google chrome");
        let id = chrome[0].id.clone();
        assert_eq!(AppIndex::new(&c).search("Google Chrome")[0].id, id);
        assert_eq!(
            index.get(&id).unwrap().target.exe,
            PathBuf::from("C:/Apps/chrome.exe")
        );
        assert!(index.get("C:/Windows/cmd.exe").is_none());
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

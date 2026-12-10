//! Call-to-action presets: a call to action saved under a name, to apply to
//! another channel or job in one click. Kept in `<config>/cta-presets.json`,
//! apart from settings.json, so the Settings page (which saves all settings
//! at once) can't overwrite them with an older copy.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cta::Cta;

const FILE: &str = "cta-presets.json";
pub const MAX_PRESETS: usize = 30;
const MAX_NAME: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub name: String,
    /// Everything but `enabled` (applying a preset turns the call to action on).
    pub cta: Cta,
}

fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// The saved presets, oldest first. A missing or unreadable file is no presets.
pub fn load(dir: &Path) -> Vec<Preset> {
    let Ok(text) = fs::read_to_string(path(dir)) else { return Vec::new() };
    match serde_json::from_str::<Vec<Preset>>(&text) {
        Ok(list) => list.into_iter().map(|p| Preset { cta: p.cta.sanitized(), ..p }).collect(),
        Err(e) => {
            log::warn!("{FILE} is invalid, ignoring it: {e}");
            Vec::new()
        }
    }
}

fn write(dir: &Path, list: &[Preset]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path(dir)).map_err(|e| e.to_string())
}

/// Save `cta` as `name`, replacing a preset of the same name (any case).
pub fn save(dir: &Path, name: &str, cta: Cta) -> Result<Vec<Preset>, String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    if name.is_empty() {
        return Err(tr!("Give the preset a name.", "Ponle un nombre al preset."));
    }
    let mut list = load(dir);
    let preset = Preset { name: name.clone(), cta: Cta { enabled: true, ..cta.sanitized() } };
    let full = list.len() >= MAX_PRESETS;
    match list.iter_mut().find(|p| p.name.to_lowercase() == name.to_lowercase()) {
        Some(p) => *p = preset,
        None if full => {
            return Err(tr!(
                "You have {MAX_PRESETS} presets already. Delete one to save another.",
                "Ya tienes {MAX_PRESETS} presets. Borra uno para guardar otro."
            ));
        }
        None => list.push(preset),
    }
    write(dir, &list)?;
    Ok(list)
}

/// Delete the preset called `name`.
pub fn delete(dir: &Path, name: &str) -> Result<Vec<Preset>, String> {
    let mut list = load(dir);
    list.retain(|p| p.name != name);
    write(dir, &list)?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_replaces_and_deletes() {
        let dir = std::env::temp_dir().join(format!("cutstream-presets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(load(&dir).is_empty());
        let cta = Cta { handle: "@a".into(), style: "neon".into(), ..Cta::default() };
        save(&dir, "  Main  ", cta.clone()).unwrap();
        let list = save(&dir, "Gaming", Cta { handle: "@b".into(), ..Cta::default() }).unwrap();
        assert_eq!(list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Main", "Gaming"]);
        // Saved turned on, and sanitized.
        assert!(list[0].cta.enabled && list[0].cta.style == "neon");
        // Same name, any case: replaced in place.
        let list = save(&dir, "main", Cta { handle: "@c".into(), ..Cta::default() }).unwrap();
        assert_eq!((list.len(), list[0].name.as_str(), list[0].cta.handle.as_str()), (2, "main", "@c"));
        assert!(save(&dir, "   ", cta).is_err());
        let list = delete(&dir, "Gaming").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(load(&dir), list);
        let _ = fs::remove_dir_all(&dir);
    }
}

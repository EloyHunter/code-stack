use super::local::{automatic_path, Provider};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;

const CACHE_LIMIT: u64 = 2 * 1024 * 1024;

fn codex_cache(home: &Path) -> Option<Value> {
    let path = automatic_path(&home.join(".codex/models_cache.json")).ok()?;
    let info = fs::metadata(&path).ok()?;
    if !info.is_file() || info.len() > CACHE_LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(CACHE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > CACHE_LIMIT {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn codex_slug(row: &Value) -> Option<&str> {
    let slug = row["slug"].as_str()?;
    if row["visibility"] != "list" || slug == "opus" {
        return None;
    }
    let valid = slug.len() <= 128
        && slug.starts_with(|c: char| c.is_ascii_alphanumeric())
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'));
    valid.then_some(slug)
}

impl Provider {
    pub(super) fn models(self, home: &Path) -> Vec<String> {
        if self == Self::Opus {
            return vec!["opus".into()];
        }
        let cache = codex_cache(home);
        let mut models = Vec::new();
        if let Some(rows) = cache.as_ref().and_then(|data| data["models"].as_array()) {
            for slug in rows.iter().filter_map(codex_slug) {
                if !models.iter().any(|id| id == slug) {
                    models.push(slug.to_owned());
                    if models.len() == 128 {
                        break;
                    }
                }
            }
        }
        models
    }
}

//! Per-profile shortcuts. Never fetch icons or visit a destination until
//! selected. The isolated Liquid Glass page only gets labels and hostnames.
use crate::{
    data::{self, Store},
    files,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX: usize = 10;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shortcut {
    pub name: String,
    pub url: String,
}

impl Shortcut {
    pub fn new(name: &str, url: &str) -> Result<Self> {
        ensure!(url.len() <= 8192, "Use a shorter address.");
        let address = data::reusable_url(url.trim())
            .context("Use a full HTTP or HTTPS address without sign-in information.")?;
        let label = files::clean(name, 80);
        let name = if label.is_empty() {
            address.host_str().unwrap_or_default().to_owned()
        } else {
            label
        };
        Ok(Self {
            name,
            url: address.into(),
        })
    }
    pub fn host(&self) -> String {
        crate::data::zoom_host(&self.url).unwrap_or_default()
    }
    pub fn initial(&self) -> String {
        let host = self.host();
        host.trim_start_matches("www.")
            .chars()
            .find(|c| c.is_alphabetic())
            .or_else(|| self.name.chars().find(|c| c.is_alphanumeric()))
            .unwrap_or('•')
            .to_uppercase()
            .collect()
    }
}

pub fn read(db: &Store) -> Vec<Shortcut> {
    serde_json::from_str::<Vec<Shortcut>>(&db.get("shortcuts", "[]"))
        .unwrap_or_default()
        .into_iter()
        .take(MAX)
        .filter_map(|s| Shortcut::new(&s.name, &s.url).ok())
        .collect()
}

pub fn visible(db: &Store) -> Option<Vec<Shortcut>> {
    (db.flag("tools", true) && db.get("shortcut_mode", "tools") == "custom").then(|| read(db))
}

pub fn save(db: &Store, before: &[Shortcut], after: &[Shortcut], select: bool) -> Result<()> {
    ensure!(after.len() <= MAX, "You can add up to ten shortcuts.");
    for (index, item) in after.iter().enumerate() {
        ensure!(
            !after[..index].iter().any(|s| s.url == item.url),
            "A shortcut for that address already exists."
        );
        ensure!(
            *item == Shortcut::new(&item.name, &item.url)?,
            "Invalid shortcut."
        );
    }
    let tx = db.0.unchecked_transaction()?;
    ensure!(
        read(db) == before,
        "Shortcuts changed in another window. Reopen this page to edit them."
    );
    db.set("shortcuts", &serde_json::to_string(after)?)?;
    if select {
        db.set("shortcut_mode", "custom")?;
        db.set("tools", "1")?;
    }
    tx.commit()?;
    Ok(())
}

pub fn import(db: &Store, prefs: &Value) -> Result<usize> {
    let ntp = &prefs["ntp"];
    // "shortcust" is Chromium's historical spelling, retained upstream.
    let mut count = 0;
    if let Some(visible) = ntp["shortcust_visible"].as_bool() {
        count += db.0.execute(
            "INSERT OR IGNORE INTO prefs VALUES ('tools',?)",
            [if visible { "1" } else { "0" }],
        )?;
    }
    let custom = &prefs["custom_links"];
    if custom["initialized"] == false {
        return Ok(count);
    }
    let mut items = Vec::<Shortcut>::new();
    if let Some(links) = custom["list"].as_array() {
        for entry in links {
            // Do not infer frequently visited sites from a settings import.
            if entry["isMostVisited"] == true {
                continue;
            }
            let (Some(name), Some(url)) = (entry["title"].as_str(), entry["url"].as_str()) else {
                continue;
            };
            let Ok(item) = Shortcut::new(name, url) else {
                continue;
            };
            if !items.iter().any(|old| old.url == item.url) {
                items.push(item);
                if items.len() == MAX {
                    break;
                }
            }
        }
    }
    if !items.is_empty()
        && db.0.execute(
            "INSERT OR IGNORE INTO prefs VALUES ('shortcuts',?)",
            [serde_json::to_string(&items)?],
        )? != 0
    {
        count += items.len();
        let show = ntp["custom_links_visible"]
            .as_bool()
            .or_else(|| ntp["shortcuts_type"].as_i64().map(|n| n == 1))
            .or_else(|| ntp["use_most_visited_tiles"].as_bool().map(|b| !b))
            .unwrap_or(true);
        if show && ntp["personal_shortcuts_visible"] != false {
            db.0.execute(
                "INSERT OR IGNORE INTO prefs VALUES ('shortcut_mode','custom')",
                [],
            )?;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn imports_explicit_safe_shortcuts_once_and_honours_visibility() {
        let db = Store::open(None).unwrap();
        let prefs = json!({"ntp":{"shortcust_visible":false,"custom_links_visible":true},"custom_links":{"initialized":true,"list":[
            {"url":"https://www.example.org/","title":"A <sample>"},
            {"url":"https://www.example.org","title":"Duplicate"},
            {"url":"https://example.net/?code=one","title":"One-time sign-in"},
            {"url":"https://recommended.example.org","title":"Auto","isMostVisited":true},
            {"url":"javascript:alert(1)","title":"Unsafe"},
            {"url":"https://example.com/","title":""}
        ]}});
        assert_eq!(import(&db, &prefs).unwrap(), 3);
        assert!(visible(&db).is_none());
        let old = read(&db);
        assert_eq!(old.len(), 2);
        assert_eq!(old[0].initial(), "E");
        assert_eq!(old[1].name, "example.com");
        let mut new = old.clone();
        new.swap(0, 1);
        save(&db, &old, &new, true).unwrap();
        assert_eq!(visible(&db).unwrap(), new);
        assert!(save(&db, &old, &[], false).is_err());
        assert_eq!(import(&db, &prefs).unwrap(), 0);
        assert_eq!(read(&db), new);
    }
}

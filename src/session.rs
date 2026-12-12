//! Persist a window's web addresses and tab positions. WebKit's private
//! navigation state, form values and document contents stay out of this list.
use crate::{chrome, data::Store};
use anyhow::Result;

pub const MAX_TABS: usize = 50;

#[derive(Default)]
pub struct Launch {
    pub urls: Vec<String>,
    pub pinned: usize,
    pub selected: usize,
}

pub(crate) fn address(raw: &str) -> Option<String> {
    let url = chrome::importable(raw)?;
    (!crate::data::google_challenge(url.as_str())).then(|| url.into())
}

fn urls(db: &Store, key: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(&db.get(key, "[]"))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| address(&s))
        .take(MAX_TABS)
        .collect()
}

impl Launch {
    /// Called only for a profile's first regular window. New windows and
    /// private browsing never inherit the profile's pinned or restored pages.
    pub fn first(db: &Store, input: Vec<String>) -> Self {
        let history = db.flag("history", true);
        let mut pages = if history {
            urls(db, "pinned_tabs")
        } else {
            vec![]
        };
        let pinned = pages.len();
        let mut selected = pinned;
        if !input.is_empty() {
            pages.extend(input);
        } else {
            match db.get("startup", "new").as_str() {
                "restore" if history => {
                    pages.extend(urls(db, "session").into_iter().take(MAX_TABS - pinned));
                    selected = db
                        .get("session_active", "")
                        .parse::<usize>()
                        .ok()
                        .filter(|&index| index < pages.len())
                        .unwrap_or(pinned);
                }
                "pages" => pages.extend(db.startup_urls().unwrap_or_default()),
                _ => {}
            }
        }
        // Keep a new tab in front of imported pins. Background tabs can
        // remain entirely unloaded until the user actually chooses one.
        if pinned > 0 && selected == pages.len() {
            pages.push("bomby://newtab".into());
        }
        Self {
            urls: pages,
            pinned,
            selected,
        }
    }
}

/// The strip keeps pins to the left of ordinary tabs. Save them separately
/// so changing startup mode doesn't turn pinned tabs into unpinned pages.
pub fn save(db: &Store, items: impl Iterator<Item = (String, bool, bool)>) -> Result<()> {
    if !db.flag("history", true) {
        return Ok(());
    }
    let restore = db.get("startup", "new") == "restore";
    let mut pins = Vec::new();
    let mut rest = Vec::new();
    let mut selected = 0;
    for (url, pinned, active) in items {
        if !pinned && !restore {
            break;
        }
        let Some(url) = address(&url) else { continue };
        if active {
            selected = pins.len() + rest.len();
        }
        if pinned {
            pins.push(url);
        } else {
            rest.push(url);
        }
        if pins.len() + rest.len() == MAX_TABS {
            break;
        }
    }
    let has_pins = !pins.is_empty() || !db.get("pinned_tabs", "").is_empty();
    if !restore && !has_pins {
        return Ok(());
    }
    let tx = db.0.unchecked_transaction()?;
    if has_pins {
        db.set("pinned_tabs", &serde_json::to_string(&pins)?)?;
    }
    if restore {
        db.set("session", &serde_json::to_string(&rest)?)?;
        db.set("session_active", &selected.to_string())?;
    }
    tx.commit()?;
    Ok(())
}

pub fn import_pins(db: &Store, prefs: &serde_json::Value) -> Result<usize> {
    if !db.flag("history", true) {
        return Ok(0);
    }
    let pins: Vec<_> = prefs["pinned_tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tab| tab["url"].as_str().and_then(address))
        .take(MAX_TABS)
        .collect();
    if pins.is_empty() {
        return Ok(0);
    }
    Ok(db.0.execute(
        "INSERT OR IGNORE INTO prefs VALUES ('pinned_tabs', ?)",
        [serde_json::to_string(&pins)?],
    )? * pins.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_pins_keep_their_order_and_selection_without_replaying_authentication() {
        let db = Store::open(None).unwrap();
        db.set("startup", "restore").unwrap();
        let items = [
            ("https://one.test/".into(), true, false),
            ("https://two.test/".into(), true, false),
            ("bomby://settings".into(), false, false),
            ("https://google.com/sorry/index".into(), false, false),
            ("https://auth.test/?code=skip".into(), false, false),
            ("https://three.test/".into(), false, false),
            ("https://four.test/".into(), false, true),
        ];
        save(&db, items.into_iter()).unwrap();
        let plan = Launch::first(&db, vec![]);
        assert_eq!((plan.pinned, plan.selected), (2, 3));
        assert_eq!(
            plan.urls,
            [
                "https://one.test/",
                "https://two.test/",
                "https://three.test/",
                "https://four.test/"
            ]
        );
        let link = Launch::first(&db, vec!["https://link.test/".into()]);
        assert_eq!((link.pinned, link.selected), (2, 2));
        assert_eq!(link.urls[2], "https://link.test/");
        db.set("startup", "new").unwrap();
        let start = Launch::first(&db, vec![]);
        assert_eq!(start.urls[2], "bomby://newtab");
        assert_eq!(start.selected, 2);
        db.set("history", "0").unwrap();
        assert!(Launch::first(&db, vec![]).urls.is_empty());
    }

    #[test]
    fn pinned_import_is_bounded_and_respects_unpinning() {
        let db = Store::open(None).unwrap();
        let prefs = serde_json::json!({"pinned_tabs": [
            {"url":"file:///etc/hosts"}, {"url":"https://example.org"},
            {"url":"https://example.org/#access_token=skip"}, {"url":"chrome://settings/"}
        ]});
        assert_eq!(import_pins(&db, &prefs).unwrap(), 1);
        assert_eq!(
            Launch::first(&db, vec![]).urls,
            ["https://example.org/", "bomby://newtab"]
        );
        save(&db, std::iter::empty()).unwrap();
        assert_eq!(import_pins(&db, &prefs).unwrap(), 0);
        assert!(Launch::first(&db, vec![]).urls.is_empty());
        db.set("startup", "restore").unwrap();
        save(
            &db,
            (0..100).map(|i| (format!("https://example.org/{i}"), i < 10, i == 2)),
        )
        .unwrap();
        let start = Launch::first(&db, vec![]);
        assert_eq!(
            (start.urls.len(), start.pinned, start.selected),
            (50, 10, 2)
        );
    }
}

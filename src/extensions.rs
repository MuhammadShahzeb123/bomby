//! Chrome content scripts, offline extension pages and selected local APIs.
//! Importing a profile never runs code. Each activation needs separate consent.
mod events;
pub use events::Events;
mod metadata;
mod page;
mod storage;
mod toolbar;
use crate::{data::Store, files, profile::Profile};
use anyhow::{bail, ensure, Context, Result};
use metadata::Metadata;
use page::LocalPage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::rc::Rc;
pub use storage::Channel;
pub use toolbar::{import_pins, Action};
use webkit2gtk::{
    UserContentInjectedFrames::{AllFrames, TopFrame},
    UserContentManager, UserContentManagerExt, UserScript, UserScriptInjectionTime, UserStyleLevel,
    UserStyleSheet,
};

#[derive(Serialize, Deserialize)]
pub struct Extension {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    storage: bool,
    #[serde(default)]
    popup: Option<LocalPage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<toolbar::Icon>,
    #[serde(default)]
    options: Option<LocalPage>,
    #[serde(default)]
    metadata: Option<Metadata>,
    // Preserve the on-disk representation used by Bomby 0.1 and 0.2.
    #[serde(flatten)]
    first: Script,
    #[serde(default)]
    more: Vec<Script>,
}

#[derive(Serialize, Deserialize, Default)]
struct Script {
    matches: Vec<String>,
    #[serde(default)]
    exclude_matches: Vec<String>,
    #[serde(default)]
    all_frames: bool,
    js: Vec<String>,
    css: Vec<String>,
    early: bool,
}

pub struct Candidate {
    pub name: String,
    pub version: String,
    pub result: Result<Extension>,
}

const MIB: u64 = 1024 * 1024;

fn strings(data: &Value, key: &str) -> Result<Vec<String>> {
    match data.get(key) {
        Some(v) => Ok(serde_json::from_value(v.clone()).with_context(|| format!("Invalid {key}"))?),
        None => Ok(vec![]),
    }
}

// Use WebKit's own allow and block lists. Wildcard schemes never include
// file:, data:, or Bomby's native pages. Reject patterns with different query
// semantics; WebKit matches the path without the query string.
fn patterns(data: &Value, key: &str) -> Result<Vec<String>> {
    let source = strings(data, key)?;
    ensure!(source.len() <= 100, "Too many site patterns");
    let mut list = Vec::new();
    for pattern in source {
        let pattern = if pattern == "<all_urls>" {
            "*://*/*"
        } else {
            &pattern
        };
        let (scheme, tail) = pattern.split_once("://").context("Invalid site pattern")?;
        let (host, path) = tail.split_once('/').context("Missing site path")?;
        ensure!(
            matches!(scheme, "http" | "https" | "*"),
            "Only HTTP and HTTPS are supported"
        );
        if host != "*" {
            let domain = host.strip_prefix("*.").unwrap_or(host);
            let url =
                crate::data::web_url(&format!("https://{domain}/")).context("Invalid host")?;
            ensure!(
                url.host_str() == Some(domain) && !domain.contains(['*', ':', '@']),
                "Use a canonical host without a port"
            );
        }
        ensure!(
            pattern.len() <= 1024
                && path.ends_with('*')
                && path.matches('*').count() <= 2
                && !path.contains(['?', '#', '\\'])
                && files::clean(pattern, 1024) == pattern,
            "Unsupported path pattern"
        );
        if scheme == "*" {
            list.extend([format!("http://{tail}"), format!("https://{tail}")]);
        } else {
            list.push(pattern.to_string());
        }
    }
    Ok(list)
}

impl Script {
    fn parse(item: &Value, dir: &Path, remaining: &mut u64) -> Result<Self> {
        for key in item.as_object().context("Invalid content script")?.keys() {
            ensure!(
                matches!(
                    key.as_str(),
                    "js" | "css"
                        | "matches"
                        | "exclude_matches"
                        | "all_frames"
                        | "world"
                        | "run_at"
                        | "match_about_blank"
                        | "match_origin_as_fallback"
                ),
                "Unsupported content script option: {key}"
            );
        }
        ensure!(
            item.get("world").is_none_or(|v| v == "ISOLATED"),
            "Requires a page-world script"
        );
        for key in ["match_about_blank", "match_origin_as_fallback"] {
            ensure!(item.get(key).is_none_or(|v| v == false), "Requires {key}");
        }
        let time = item
            .get("run_at")
            .map_or(Some("document_idle"), Value::as_str);
        ensure!(
            matches!(
                time,
                Some("document_start" | "document_end" | "document_idle")
            ),
            "Unknown injection time"
        );
        let matches = patterns(item, "matches")?;
        ensure!(!matches.is_empty(), "Missing site patterns");
        let exclude_matches = patterns(item, "exclude_matches")?;
        let mut read = |key| -> Result<Vec<String>> {
            let names = strings(item, key)?;
            ensure!(names.len() <= 32, "Too many source files");
            names
                .iter()
                .map(|name| {
                    let text = files::text(dir, name, (*remaining).min(4 * MIB))?;
                    *remaining -= text.len() as u64;
                    Ok(text)
                })
                .collect()
        };
        let js = read("js")?;
        let css = read("css")?;
        ensure!(
            !js.is_empty() || !css.is_empty(),
            "Missing scripts or styles"
        );
        Ok(Self {
            matches,
            exclude_matches,
            js,
            css,
            all_frames: item["all_frames"] == true,
            early: time == Some("document_start"),
        })
    }

    fn inject(&self, manager: &UserContentManager, world: &str, api: Option<&str>) {
        let sites: Vec<_> = self.matches.iter().map(String::as_str).collect();
        if sites.is_empty() {
            return;
        }
        let excluded: Vec<_> = self.exclude_matches.iter().map(String::as_str).collect();
        let frames = if self.all_frames { AllFrames } else { TopFrame };
        if let Some(api) = api {
            manager.add_script(&UserScript::for_world(
                api,
                frames,
                UserScriptInjectionTime::Start,
                world,
                &sites,
                &excluded,
            ));
        }
        for css in &self.css {
            manager.add_style_sheet(&UserStyleSheet::new(
                css,
                frames,
                UserStyleLevel::Author,
                &sites,
                &excluded,
            ));
        }
        let time = if self.early {
            UserScriptInjectionTime::Start
        } else {
            UserScriptInjectionTime::End
        };
        for js in &self.js {
            manager.add_script(&UserScript::for_world(
                js, frames, time, world, &sites, &excluded,
            ));
        }
    }
}

impl Extension {
    fn inspect(dir: &Path) -> Result<Candidate> {
        ensure!(files::directory(dir), "Select an extension folder");
        let m: Value = serde_json::from_str(&files::text(dir, "manifest.json", MIB)?)?;
        let mut metadata = Metadata::read(&m, dir)?;
        let name = metadata.display_name()?;
        metadata.localize_name(&name);
        let version = files::clean(m["version"].as_str().unwrap_or_default(), 40);
        let result = (|| {
            ensure!(
                matches!(m["manifest_version"].as_u64(), Some(2 | 3)),
                "Requires Manifest V2 or V3"
            );
            for (key, reason) in [
                ("background", "Requires a background page or service worker"),
                ("page_action", "Requires a Chrome page action"),
                ("declarative_net_request", "Requires Chrome network rules"),
                ("chrome_url_overrides", "Replaces a Chrome browser page"),
                (
                    "web_accessible_resources",
                    "Requires chrome-extension resources",
                ),
                ("externally_connectable", "Requires extension messaging"),
                ("devtools_page", "Requires the Chrome DevTools API"),
                ("side_panel", "Requires the Chrome side panel"),
                ("sandbox", "Requires extension sandbox pages"),
            ] {
                if m.get(key).is_some() {
                    bail!("{reason}");
                }
            }
            let permissions = strings(&m, "permissions")?;
            for permission in &permissions {
                ensure!(
                    permission == "storage",
                    "Requires permission {}",
                    files::clean(permission, 65)
                );
            }
            for key in [
                "host_permissions",
                "optional_permissions",
                "optional_host_permissions",
            ] {
                if let Some(permission) = strings(&m, key)?.first() {
                    bail!("Requires {key} ({})", files::clean(permission, 65));
                }
            }
            let mut remaining = 8 * MIB;
            ensure!(
                m.get("action").is_none() || m.get("browser_action").is_none(),
                "Conflicting toolbar actions"
            );
            let popup = m
                .get("action")
                .or_else(|| m.get("browser_action"))
                .map(|config| {
                    let entry = config["default_popup"]
                        .as_str()
                        .context("Action requires the Chrome event API")?;
                    LocalPage::parse(dir, entry, &mut remaining)
                })
                .transpose()?;
            let options = m
                .get("options_ui")
                .map(|config| &config["page"])
                .or_else(|| m.get("options_page"))
                .map(|path| {
                    let entry = path.as_str().context("Missing extension options page")?;
                    LocalPage::parse(dir, entry, &mut remaining)
                })
                .transpose()?;
            let scripts = match m.get("content_scripts") {
                Some(items) => items
                    .as_array()
                    .context("Expected an array of content scripts")?
                    .as_slice(),
                None => &[],
            };
            ensure!(scripts.len() <= 32, "Too many content scripts");
            ensure!(
                !scripts.is_empty() || popup.is_some() || options.is_some(),
                "No supported content scripts, styles or local pages"
            );
            let mut parse = |s| Script::parse(s, dir, &mut remaining);
            let first = scripts
                .first()
                .map(&mut parse)
                .transpose()?
                .unwrap_or_default();
            let more = scripts.iter().skip(1).map(parse).collect::<Result<_>>()?;
            let icon = popup.as_ref().and_then(|_| toolbar::Icon::read(dir, &m));
            Ok(Self {
                name: name.clone(),
                version: version.clone(),
                storage: !permissions.is_empty(),
                metadata: Some(metadata),
                icon,
                popup,
                options,
                first,
                more,
            })
        })();
        Ok(Candidate {
            name,
            version,
            result,
        })
    }
    pub fn load(dir: &Path) -> Result<Self> {
        Self::inspect(dir)?.result
    }
    fn scripts(&self) -> impl Iterator<Item = &Script> {
        std::iter::once(&self.first)
            .chain(self.more.iter())
            .filter(|s| !s.matches.is_empty())
    }
    pub fn has_popup(&self) -> bool {
        self.popup.is_some()
    }

    pub fn has_options(&self) -> bool {
        self.options.is_some()
    }

    pub fn features(&self) -> String {
        let mut features = Vec::new();
        if self.scripts().next().is_some() {
            features.push("Content scripts");
        }
        if self.has_popup() {
            features.push("Toolbar popup");
        }
        if self.has_options() {
            features.push("Options page");
        }
        if self.storage {
            features.push("Local storage");
        }
        features.join("  ·  ")
    }

    pub fn scopes(&self) -> String {
        let mut summary = self
            .scripts()
            .map(|script| {
                let mut summary = script.matches.join(", ");
                if !script.exclude_matches.is_empty() {
                    summary.push_str(" except ");
                    summary.push_str(&script.exclude_matches.join(", "));
                }
                if script.all_frames {
                    summary.push_str(" (including frames)");
                }
                summary
            })
            .collect::<Vec<_>>()
            .join("\n");
        if self.has_popup() {
            summary.push_str("\nDisplay a local toolbar popup.");
        }
        if self.has_options() {
            summary.push_str("\nDisplay a local options page.");
        }
        if self.storage {
            summary.push_str("\nSave up to 10 MiB of local extension data in this profile.");
        }
        summary.trim().to_owned()
    }
    // Never replace an enabled extension with unreviewed content bearing the same name.
    pub fn stage(&self, db: &Store) -> Result<bool> {
        Ok(db.0.execute(
            "INSERT OR IGNORE INTO extensions VALUES (?,?,0)",
            [&self.name, &serde_json::to_string(self)?],
        )? != 0)
    }
    pub fn install(&self, db: &Store) -> Result<()> {
        ensure!(
            self.stage(db)?,
            "That name is already installed. Remove it first to change versions."
        );
        db.0.execute("UPDATE extensions SET enabled=1 WHERE name=?", [&self.name])?;
        Ok(())
    }
    fn api(
        &self,
        profile: &Rc<Profile>,
        manager: &UserContentManager,
        world: Option<&str>,
    ) -> Result<(String, Option<Channel>)> {
        let mut api = self
            .metadata
            .as_ref()
            .map(Metadata::script)
            .transpose()?
            .unwrap_or_default();
        let channel = if self.storage {
            let channel = Channel::register(profile, manager, world, &self.name)?;
            api.push_str(&channel.script());
            Some(channel)
        } else {
            None
        };
        Ok((api, channel))
    }

    pub fn apply(profile: &Rc<Profile>, manager: &UserContentManager) -> Result<Vec<Channel>> {
        manager.remove_all_scripts();
        manager.remove_all_style_sheets();
        let mut channels = Vec::new();
        if profile.private() {
            return Ok(channels);
        }
        let mut stmt = profile
            .db
            .0
            .prepare("SELECT name,contents FROM extensions WHERE enabled=1 ORDER BY rowid")?;
        let mut data = stmt.query([])?;
        while let Some(row) = data.next()? {
            let name = row.get_ref(0)?.as_str()?;
            let ext: Self = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
            ensure!(name == ext.name, "Extension identity mismatch.");
            let world = format!("bomby.extension.{}", glib::uuid_string_random());
            // A standalone stylesheet needs no script world API or storage
            // channel. It must still be added to the content manager.
            let api = if ext.scripts().any(|s| !s.js.is_empty()) {
                let (api, channel) = ext.api(profile, manager, Some(&world))?;
                channels.extend(channel);
                Some(api)
            } else {
                None
            };
            for s in ext.scripts() {
                let script_api = api.as_deref().filter(|_| !s.js.is_empty());
                s.inject(manager, &world, script_api);
            }
        }
        Ok(channels)
    }
}

fn version(path: &Path) -> Option<Vec<u32>> {
    let name = path.file_name()?.to_str()?;
    let mut parts = name.split('_');
    let mut key = parts
        .next()?
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if key.len() > 4 {
        return None;
    }
    key.resize(4, 0);
    key.push(parts.next().unwrap_or("0").parse().ok()?);
    parts.next().is_none().then_some(key)
}

/// Read the newest version of each locally installed extension. Do not follow
/// links, execute scripts, or read any Chrome extension storage databases.
pub fn scan(profile: &Path) -> Result<Vec<Candidate>> {
    let root = profile.join("Extensions");
    if !root.try_exists()? {
        return Ok(vec![]);
    }
    let mut result = Vec::new();
    let mut budget = 64 * MIB;
    for dir in files::subdirs(&root)? {
        let Some(id) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !metadata::valid_id(id) {
            continue;
        }
        let candidate = (|| {
            let dirs = files::subdirs(&dir)?;
            let latest = dirs
                .iter()
                .filter_map(|path| Some((version(path)?, path)))
                .max_by_key(|(key, _)| key.clone())
                .context("No installed version found")?
                .1;
            let item = Extension::inspect(latest)?;
            if let Ok(ext) = &item.result {
                let size = serde_json::to_vec(ext)?.len() as u64;
                budget = budget
                    .checked_sub(size)
                    .context("Profile extension import limit reached")?;
            }
            Ok(item)
        })()
        .unwrap_or_else(|e| Candidate {
            name: id.to_string(),
            version: String::new(),
            result: Err(e),
        });
        result.push(candidate);
    }
    result.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn legacy_snapshot_and_duplicate_protection() {
        let v = json!({"name":"Room to read","matches":["https://example.org/*"],"js":[], "css":["a{}"],"early":false});
        let old: Extension = serde_json::from_value(v).unwrap();
        assert_eq!(old.scopes(), "https://example.org/*");
        let db = Store::open(None).unwrap();
        let ext = Extension::load(Path::new("examples/reading")).unwrap();
        ext.install(&db).unwrap();
        assert!(!old.stage(&db).unwrap());
        assert_eq!(
            db.0.query_row("SELECT enabled FROM extensions", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn restrict_match_patterns_to_webkit_equivalents() {
        for p in [
            "file://*/*",
            "https://bad*example.org/*",
            "https://foo.org:8/*",
            "https://good.org@evil.org/*",
            "javascript:hi",
            "*://host/path?x=3*",
            "https://*/one",
            "",
        ] {
            assert!(patterns(&json!({"matches":[p]}), "matches").is_err(), "{p}");
        }
        let pat = patterns(
            &json!({"matches":["<all_urls>","https://*.test.org/path*"]}),
            "matches",
        )
        .unwrap();
        assert_eq!(
            pat,
            ["http://*/*", "https://*/*", "https://*.test.org/path*"]
        );
    }
    #[test]
    fn selects_latest_manifest_without_running_or_enabling_it() {
        let root = files::fixture("ext");
        let id = root.join("Extensions").join("b".repeat(32));
        for v in ["1.9.9_0", "1.10.0_2"] {
            let folder = id.join(v);
            fs::create_dir_all(folder.join("_locales/en")).unwrap();
            fs::write(
                folder.join("_locales/en/messages.json"),
                r#"{"name":{"message":"Reader"}}"#,
            )
            .unwrap();
            let m = json!({"name":"__MSG_name__","manifest_version":3,"version":v,"default_locale":"en",
            "content_scripts":[
                {"matches":["https://*.test.org/*"],"exclude_matches":["https://admin.test.org/*"],"css":["a.css"]},
                {"matches":["*://example.org/*"],"all_frames":true,"js":["b.js"],"run_at":"document_start"}
            ]});
            fs::write(folder.join("manifest.json"), m.to_string()).unwrap();
            fs::write(folder.join("a.css"), "p{}").unwrap();
            fs::write(folder.join("b.js"), "console.log(1)").unwrap();
        }
        let app = root.join("Extensions").join("c".repeat(32)).join("2_0");
        fs::create_dir_all(&app).unwrap();
        fs::write(
            app.join("manifest.json"),
            r#"{"manifest_version":3,"name":"Worker","background":{"service_worker":"worker.js"}}"#,
        )
        .unwrap();
        let candidates = scan(&root).unwrap();
        assert_eq!(candidates.len(), 2);
        let c = &candidates[0];
        assert_eq!(c.name, "Reader");
        assert_eq!(c.version, "1.10.0_2");
        let ext = c.result.as_ref().unwrap();
        assert_eq!(ext.scripts().count(), 2);
        assert!(ext.scopes().contains("except https://admin.test.org/*"));
        assert!(ext.more[0].early && ext.more[0].all_frames);
        assert!(candidates[1]
            .result
            .as_ref()
            .err()
            .unwrap()
            .to_string()
            .contains("service worker"));
        let db = Store::open(None).unwrap();
        assert!(ext.stage(&db).unwrap());
        assert_eq!(
            db.0.query_row("SELECT enabled FROM extensions", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn extension_sources_cannot_escape_or_broaden_access() {
        let dir = files::fixture("links");
        let folder = dir.join("sub");
        fs::create_dir(&folder).unwrap();
        fs::write(dir.join("test.css"), "html{}").unwrap();
        symlink("../test.css", folder.join("link.css")).unwrap();
        for name in ["link.css", "../test.css", "/outside/extension.css"] {
            assert!(files::text(&folder, name, MIB).is_err());
        }
        for extra in [
            json!({"exclude_globs":["*"]}),
            json!({"world":"MAIN"}),
            json!({"matches":[]}),
        ] {
            let mut item = json!({"matches":["https://*.example.org/*"],"css":["test.css"]});
            item.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(Script::parse(&item, &dir, &mut 4096).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

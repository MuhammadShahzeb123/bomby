use crate::data::Store;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path};
use webkit2gtk::{
    UserContentInjectedFrames::TopFrame, UserContentManager, UserContentManagerExt, UserScript,
    UserScriptInjectionTime, UserStyleLevel, UserStyleSheet,
};

#[derive(Serialize, Deserialize)]
pub struct Extension {
    pub name: String,
    pub matches: Vec<String>,
    js: Vec<String>,
    css: Vec<String>,
    early: bool,
}

fn read_file(dir: &Path, file: &str) -> Result<String> {
    let path = dir.join(file).canonicalize()?;
    ensure!(
        path.starts_with(dir) && path.is_file() && path.metadata()?.len() <= 1024 * 1024,
        "Expected a file of at most 1 MiB within the extension directory."
    );
    let text = fs::read_to_string(path)?;
    ensure!(!text.contains('\0'), "Invalid extension file");
    Ok(text)
}
impl Extension {
    pub fn load(dir: &Path) -> Result<Self> {
        let dir = dir.canonicalize()?;
        let m: Value = serde_json::from_str(&read_file(&dir, "manifest.json")?)?;
        ensure!(
            m["manifest_version"] == 3,
            "Only Manifest V3 content scripts are supported."
        );
        for key in [
            "permissions",
            "background",
            "host_permissions",
            "action",
            "optional_permissions",
            "externally_connectable",
        ] {
            ensure!(m.get(key).is_none(), "Unsupported manifest field: {key}");
        }
        let name = m["name"]
            .as_str()
            .context("Missing extension name")?
            .to_owned();
        ensure!(
            !name.trim().is_empty() && name.len() < 100 && !name.chars().any(char::is_control),
            "Invalid name"
        );
        let scripts = m["content_scripts"]
            .as_array()
            .context("Expected content_scripts")?;
        ensure!(scripts.len() == 1, "Expected one content_scripts entry.");
        let s = &scripts[0];
        for key in s.as_object().context("Invalid content script")?.keys() {
            ensure!(
                matches!(key.as_str(), "js" | "css" | "matches" | "run_at"),
                "Unsupported content script field: {key}"
            );
        }
        let matches: Vec<String> = serde_json::from_value(s["matches"].clone())?;
        ensure!(
            !matches.is_empty() && matches.len() <= 50,
            "Expected 1–50 site patterns."
        );
        for pattern in &matches {
            let origin = pattern
                .strip_suffix("/*")
                .context("Use exact hosts with paths ending in /*")?;
            let url = crate::data::web_url(origin).context("Only HTTP(S) hosts are supported.")?;
            ensure!(
                url.origin().ascii_serialization() == origin
                    && url.port().is_none()
                    && !origin.contains('*'),
                "Use exact hosts like https://example.org/*"
            );
        }
        let files = |key: &str| -> Result<Vec<String>> {
            let names: Vec<String> = serde_json::from_value(
                s.get(key).cloned().unwrap_or_else(|| serde_json::json!([])),
            )?;
            ensure!(names.len() <= 8, "Too many source files");
            names.iter().map(|name| read_file(&dir, name)).collect()
        };
        let js = files("js")?;
        let css = files("css")?;
        ensure!(
            !js.is_empty() || !css.is_empty(),
            "Missing scripts or styles."
        );
        Ok(Self {
            name,
            matches,
            js,
            css,
            early: s["run_at"] == "document_start",
        })
    }
    pub fn install(&self, db: &Store) -> Result<()> {
        db.0.execute(
            "INSERT OR REPLACE INTO extensions VALUES (?,?,1)",
            [&self.name, &serde_json::to_string(self)?],
        )?;
        Ok(())
    }
    pub fn apply(db: &Store, manager: &UserContentManager) -> Result<()> {
        manager.remove_all_scripts();
        manager.remove_all_style_sheets();
        let mut stmt =
            db.0.prepare("SELECT contents FROM extensions WHERE enabled=1")?;
        for entry in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let ext: Self = serde_json::from_str(&entry?)?;
            let sites: Vec<&str> = ext.matches.iter().map(String::as_str).collect();
            for css in &ext.css {
                manager.add_style_sheet(&UserStyleSheet::new(
                    css,
                    TopFrame,
                    UserStyleLevel::User,
                    &sites,
                    &[],
                ));
            }
            for js in &ext.js {
                let time = if ext.early {
                    UserScriptInjectionTime::Start
                } else {
                    UserScriptInjectionTime::End
                };
                manager.add_script(&UserScript::for_world(
                    js,
                    TopFrame,
                    time,
                    &format!("bomby.extension.{}", ext.name),
                    &sites,
                    &[],
                ));
            }
        }
        Ok(())
    }
}

#[test]
fn extension_install() {
    let db = Store::open(None).unwrap();
    let ext = Extension::load(Path::new("examples/reading")).unwrap();
    ext.install(&db).unwrap();
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM extensions", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(read_file(
        &Path::new("examples/reading").canonicalize().unwrap(),
        "../../Cargo.toml"
    )
    .is_err());
}

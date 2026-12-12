use super::*;
use serde_json::json;

#[derive(Serialize, Deserialize)]
pub(super) struct Metadata {
    pub id: String,
    manifest: Value,
    messages: Value,
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c))
}

impl Metadata {
    pub fn read(manifest: &Value, dir: &Path) -> Result<Self> {
        let messages = if manifest.get("default_locale").is_some()
            || manifest["name"]
                .as_str()
                .is_some_and(|s| s.starts_with("__MSG_"))
        {
            let lang = manifest["default_locale"].as_str().unwrap_or("en");
            ensure!(
                !lang.is_empty()
                    && lang.len() <= 64
                    && lang.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
                "Invalid locale"
            );
            let body = files::text(dir, &format!("_locales/{lang}/messages.json"), MIB)?;
            let catalog: Value = serde_json::from_str(&body)?;
            ensure!(catalog.is_object(), "Invalid extension message catalog");
            catalog
        } else {
            json!({})
        };
        let mut public = json!({});
        for key in [
            "name",
            "short_name",
            "description",
            "version",
            "version_name",
            "manifest_version",
            "default_locale",
            "content_scripts",
            "permissions",
            "action",
            "browser_action",
            "options_ui",
            "options_page",
            "icons",
        ] {
            if let Some(value) = manifest.get(key) {
                public[key] = value.clone();
            }
        }
        let installed = dir
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .filter(|s| valid_id(s));
        // For an unpacked directory derive a stable local ID without putting
        // an absolute path or a username into the extension's environment.
        let id = match installed {
            Some(id) => id.to_owned(),
            None => {
                let checksum = glib::compute_checksum_for_data(
                    glib::ChecksumType::Sha256,
                    &serde_json::to_vec(&public)?,
                )
                .context("Could not identify extension")?;
                checksum
                    .chars()
                    .take(32)
                    .map(|c| char::from(b'a' + c.to_digit(16).unwrap() as u8))
                    .collect()
            }
        };
        Ok(Self {
            id,
            manifest: public,
            messages,
        })
    }

    pub fn display_name(&self) -> Result<String> {
        let raw = self.manifest["name"]
            .as_str()
            .context("Missing extension name")?;
        let name = if let Some(key) = raw
            .strip_prefix("__MSG_")
            .and_then(|s| s.strip_suffix("__"))
        {
            self.messages
                .as_object()
                .and_then(|items| items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
                .and_then(|(_, v)| v["message"].as_str())
                .context("Missing localized extension name")?
        } else {
            raw
        };
        ensure!(
            !name.is_empty() && files::clean(name, 100) == name,
            "Invalid extension name"
        );
        Ok(name.to_owned())
    }

    pub fn localize_name(&mut self, name: &str) {
        self.manifest["name"] = json!(name);
    }

    pub fn script(&self) -> Result<String> {
        // Parse a quoted JSON string so arbitrary message text can never be
        // interpreted as source code, including keys named __proto__.
        let snapshot = serde_json::to_string(self)?;
        let quoted = serde_json::to_string(&snapshot)?;
        Ok(include_str!("runtime.js").replace("__BOMBY_METADATA__", &quoted))
    }
}

//! Package a constrained offline popup. Keep the approved HTML, stylesheet
//! and script bytes in the extension snapshot, never a path back to Chrome.
use super::*;
use scraper::{Html, Selector};
use std::path::Component;

#[derive(Serialize, Deserialize)]
pub(super) struct Popup {
    html: String,
    css: Vec<String>,
    js: Vec<String>,
}

fn relative(parent: &Path, source: &str) -> Result<String> {
    ensure!(
        !source.is_empty()
            && source.len() <= 1024
            && !source.contains([':', '?', '#', '\\', '%'])
            && !source.starts_with("//"),
        "Popup resources must be local files"
    );
    let (parent, source) = if let Some(path) = source.strip_prefix('/') {
        (Path::new(""), path)
    } else {
        (parent, source)
    };
    let mut resolved = parent.to_path_buf();
    for piece in Path::new(source).components() {
        match piece {
            Component::Normal(name) => resolved.push(name),
            Component::CurDir => (),
            Component::ParentDir if resolved.pop() => (),
            _ => bail!("Popup path leaves the extension folder"),
        }
    }
    resolved
        .to_str()
        .context("Invalid popup path")
        .map(str::to_owned)
}

impl Popup {
    pub fn parse(dir: &Path, action: &Value, remaining: &mut u64) -> Result<Self> {
        let entry = action["default_popup"]
            .as_str()
            .context("Action requires the Chrome event API")?;
        let entry = relative(Path::new(""), entry)?;
        let source = files::text(dir, &entry, MIB.min(*remaining))?;
        *remaining -= source.len() as u64;
        let mut doc = Html::parse_document(&source);
        let parent = Path::new(&entry).parent().unwrap_or(Path::new(""));
        let mut js = vec![];
        let mut css = vec![];
        let mut remove = Vec::new();
        let selector =
            Selector::parse("script, link, base, iframe, frame, object, embed, meta[http-equiv]")
                .unwrap();
        for element in doc.select(&selector) {
            let tag = element.value().name();
            ensure!(remove.len() < 64, "Too many popup resources");
            let (path, target) = match tag {
                "script" => {
                    ensure!(
                        matches!(
                            element.attr("type"),
                            None | Some("" | "application/javascript" | "text/javascript")
                        ),
                        "Only classic popup scripts are supported"
                    );
                    (
                        element
                            .attr("src")
                            .context("Inline popup scripts are not supported")?,
                        &mut js,
                    )
                }
                "link"
                    if element
                        .attr("rel")
                        .is_some_and(|v| v.eq_ignore_ascii_case("stylesheet")) =>
                {
                    (
                        element.attr("href").context("Missing popup stylesheet")?,
                        &mut css,
                    )
                }
                "meta" | "link" => {
                    remove.push(element.id());
                    continue;
                }
                _ => bail!("Unsupported popup element: {tag}"),
            };
            let name = relative(parent, path)?;
            let text = files::text(dir, &name, (4 * MIB).min(*remaining))?;
            *remaining -= text.len() as u64;
            target.push(text);
            remove.push(element.id());
        }
        for id in remove {
            if let Some(mut node) = doc.tree.get_mut(id) {
                node.detach();
            }
        }
        let html = doc.html();
        ensure!(html.len() <= 2 * MIB as usize, "Popup is too large");
        Ok(Self { html, css, js })
    }
}

impl Extension {
    pub fn popup_names(profile: &Profile) -> Result<Vec<String>> {
        if profile.private() {
            return Ok(vec![]);
        }
        let mut stmt = profile.db.0.prepare(
            "SELECT name FROM extensions WHERE enabled=1 AND json_type(contents,'$.popup')='object' ORDER BY name COLLATE NOCASE"
        )?;
        let names = stmt.query_map([], |row| row.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    pub fn popup_view(profile: &Rc<Profile>, name: &str) -> Result<webkit2gtk::WebView> {
        use gtk::prelude::*;
        use webkit2gtk::{
            FileChooserRequestExt, HardwareAccelerationPolicy, NavigationPolicyDecision,
            NavigationPolicyDecisionExt, PermissionRequestExt, PolicyDecisionExt,
            PolicyDecisionType, SettingsExt, URIRequestExt, WebContext, WebContextExt, WebView,
            WebViewExt,
        };
        ensure!(
            !profile.private(),
            "Extensions are disabled in private windows"
        );
        // Look up the current enabled snapshot again when the user clicks.
        let source: String = profile
            .db
            .0
            .query_row(
                "SELECT contents FROM extensions WHERE name=? AND enabled=1",
                [name],
                |row| row.get(0),
            )
            .context("Extension is no longer enabled")?;
        let ext: Self = serde_json::from_str(&source)?;
        ensure!(ext.name == name, "Extension identity mismatch");
        let popup = ext.popup.as_ref().context("Missing toolbar popup")?;
        let context = WebContext::new_ephemeral();
        context.set_sandbox_enabled(true);
        let manager = UserContentManager::new();
        // A popup owns this one ephemeral document. Run its approved scripts
        // in that document's own world so WebKit enforces connect-src, which
        // does not cover user scripts running in isolated worlds. The regular
        // browsing view and its content manager are never used here.
        let (api, channel) = ext.api(profile, &manager, None)?;
        let installed =
            |src: &str, time| manager.add_script(&UserScript::new(src, TopFrame, time, &[], &[]));
        installed(&api, UserScriptInjectionTime::Start);
        if !popup.css.is_empty() {
            // WebKit can skip user styles on about:blank. Create text nodes
            // in the popup document before any extension code runs.
            let styles = serde_json::to_string(&popup.css)?;
            let install = format!(
                "for (const text of {styles}) {{
                    const style = document.createElement('style');
                    style.textContent = text;
                    document.head.append(style);
                }}"
            );
            installed(&install, UserScriptInjectionTime::End);
        }
        for js in &popup.js {
            installed(js, UserScriptInjectionTime::End);
        }
        let settings = webkit2gtk::Settings::new();
        settings.set_enable_javascript_markup(false);
        settings.set_enable_html5_local_storage(false);
        settings.set_enable_webgl(false);
        settings.set_enable_media(false);
        settings.set_enable_media_stream(false);
        settings.set_enable_webrtc(false);
        settings.set_enable_fullscreen(false);
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
        settings.set_allow_modal_dialogs(false);
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        const POLICY: &str = "default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'";
        let view = WebView::builder()
            .default_content_security_policy(POLICY)
            .web_context(&context)
            .settings(&settings)
            .user_content_manager(&manager)
            .build();
        view.connect_decide_policy(|_, policy, kind| {
            let uri = policy
                .downcast_ref::<NavigationPolicyDecision>()
                .and_then(|d| d.navigation_action())
                .and_then(|a| a.request())
                .and_then(|r| r.uri());
            if kind == PolicyDecisionType::Response
                || (kind == PolicyDecisionType::NavigationAction
                    && uri.as_deref() == Some("about:blank"))
            {
                return false;
            }
            policy.ignore();
            true
        });
        view.connect_permission_request(|_, request| {
            request.deny();
            true
        });
        view.connect_run_file_chooser(|_, request| {
            request.cancel();
            true
        });
        view.connect_context_menu(|_, _, _, _| true);
        let active = std::cell::RefCell::new(channel);
        view.connect_destroy(move |_| drop(active.take()));
        let html = format!(
            r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="{POLICY}">{}"#,
            popup.html
        );
        view.load_html(&html, None);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn scratchpad_example_needs_no_access_to_sites() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/scratchpad");
        let ext = Extension::load(&path).unwrap();
        assert_eq!(ext.name, "Scratchpad");
        assert!(ext.storage && ext.has_popup());
        assert_eq!(ext.scripts().count(), 0);
    }

    #[test]
    fn stores_popup_files_without_following_links_or_loading_remote_scripts() {
        let dir = files::fixture("popup");
        fs::create_dir(dir.join("ui")).unwrap();
        fs::write(dir.join("manifest.json"), r#"{"name":"Counter","manifest_version":3,"version":"1","action":{"default_popup":"ui/menu.html"}}"#).unwrap();
        fs::write(dir.join("code.js"), "document.title = 'popup';").unwrap();
        fs::write(dir.join("ui/file.css"), "p { color: red }").unwrap();
        let html = dir.join("ui/menu.html");
        fs::write(&html, r#"<link rel="stylesheet" href="file.css"><p>Body</p><script src="../code.js"></script>"#).unwrap();
        let ext = Extension::load(&dir).unwrap();
        assert_eq!(ext.scripts().count(), 0);
        let popup = ext.popup.as_ref().unwrap();
        assert_eq!(popup.js, ["document.title = 'popup';"]);
        assert_eq!(popup.css, ["p { color: red }"]);
        assert!(
            popup.html.contains("Body")
                && !popup.html.contains("<script")
                && !popup.html.contains("<link")
        );
        symlink("../code.js", dir.join("ui/link.js")).unwrap();
        for src in [
            "../../escape.js",
            "https://example.org/a.js",
            "//outside/file.js",
            "link.js",
            "file:///tmp/script.js",
        ] {
            fs::write(&html, format!(r#"<script src="{src}"></script>"#)).unwrap();
            assert!(Extension::load(&dir).is_err(), "{src}");
        }
        fs::write(&html, "<script>alert(1)</script>").unwrap();
        assert!(Extension::load(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

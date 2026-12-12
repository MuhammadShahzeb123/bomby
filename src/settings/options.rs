use super::*;
use std::process::Command;
use webkit2gtk::{WebContextExt, WebsiteDataManagerExtManual, WebsiteDataTypes};

fn clear(b: &Rc<Browser>, cache: bool) {
    let question = if cache {
        "Clear cached images and files for this profile?"
    } else {
        "Delete cookies, cache and website storage for this profile? You will be signed out."
    };
    let (title, action) = if cache {
        ("Clear cache", "Clear cache")
    } else {
        ("Delete site data", "Delete data")
    };
    if !dialogs::confirm(b, title, action, question) {
        return;
    }
    let kinds = if cache {
        WebsiteDataTypes::MEMORY_CACHE | WebsiteDataTypes::DISK_CACHE
    } else {
        WebsiteDataTypes::ALL
    };
    let Some(engine) = b.profile.engine() else {
        return b.notify(crate::sandbox::HELP);
    };
    let Some(manager) = engine.context.website_data_manager() else {
        return b.notify("Website storage unavailable.");
    };
    let weak = glib::SendWeakRef::from(b.notice.downgrade());
    manager.clear(
        kinds,
        glib::TimeSpan(0),
        gio::Cancellable::NONE,
        move |result| {
            glib::idle_add_once(move || {
                if let Some(label) = weak.upgrade() {
                    label.set_text(if result.is_ok() {
                        if cache {
                            "Cache cleared."
                        } else {
                            "Site data cleared."
                        }
                    } else {
                        "Could not clear site data."
                    });
                    label.show();
                    glib::timeout_add_seconds_local_once(4, move || label.hide());
                }
            });
        },
    );
}

fn reset(b: &Rc<Browser>) {
    if !dialogs::confirm(b,"Reset settings", "Reset settings","Restore the original browser settings and disable extensions? Bookmarks, history, site data and keyring entries will stay on this device."){return;}
    let result = (|| -> anyhow::Result<()> {
        let db = &b.profile.db;
        let tx = db.0.unchecked_transaction()?;
        tx.execute_batch("DELETE FROM prefs WHERE key NOT IN ('display_name','import_source','imported_preferences','chrome_settings_version','imported_extension_pins','shortcuts');
            UPDATE extensions SET enabled=0; DELETE FROM extension_pins; DELETE FROM startup; DELETE FROM site_zoom; DELETE FROM site_blocks;")?;
        tx.commit()?;
        b.profile.refresh_extensions()
    })();
    match result {
        Ok(()) => {
            b.changed("reset");
            b.notify("Settings restored. Reload open sites to apply extension changes.");
        }
        Err(e) => b.notify(&e.to_string()),
    }
}

fn appearance(b: &Rc<Browser>, pane: &gtk::Box) {
    let area = group(pane);
    choice(
        b,
        &area,
        "theme",
        "Color mode",
        "system",
        &[
            ("system", "Use system"),
            ("light", "Light"),
            ("dark", "Dark"),
        ],
    );
    let design = choice(
        b,
        &area,
        "start_design",
        "New tab background",
        "silk",
        &[
            ("silk", "Silk"),
            ("plain", "Plain"),
            ("glass", "Liquid Glass"),
        ],
    );
    if !b.profile.private() {
        toggle(b, &area, "tools", "Show new tab shortcuts", "", true);
        choice(
            b,
            &area,
            "shortcut_mode",
            "Shortcut type",
            "tools",
            &[("tools", "Browser tools"), ("custom", "My shortcuts")],
        );
        let manage = button(
            &area,
            "My shortcuts",
            "Add websites or arrange links imported from Chrome.",
            "Manage shortcuts",
        );
        manage.connect_clicked(clone!(@weak b=>move |_| b.show_page("bomby://settings/shortcuts")));
    }
    let preview = button(
        &area,
        "Preview new tab",
        "Open your current design in a new tab.",
        "Preview",
    );
    preview.connect_clicked(clone!(@weak b => move |_| b.new_tab(None)));
    let glass = gtk::Box::new(Vertical, 10);
    heading(&glass, "Liquid Glass");
    let options = group(&glass);
    toggle(b, &options, "time", "Show clock and date", "", true);
    toggle(b, &options, "twelve", "Use a 12-hour clock", "", false);
    toggle(b, &options, "dim", "Dim the wallpaper", "", false);
    glass.show_all();
    glass.set_no_show_all(true);
    glass.set_visible(design.active_id().as_deref() == Some("glass"));
    design.connect_changed(clone!(@weak glass => move |c| {
        glass.set_visible(c.active_id().as_deref() == Some("glass"));
    }));
    pane.add(&glass);
    heading(pane, "Toolbar");
    let section = group(pane);
    for (key, text, default) in [
        ("show_home", "Show home button", true),
        ("bookmarks_bar", "Show bookmarks bar", false),
        ("tab_search", "Show tab search button", true),
        ("extension_button", "Show extensions button", true),
        ("download_button", "Show downloads button", true),
        ("reading_button", "Show reading list button", false),
    ] {
        if key == "reading_button" && b.profile.private() {
            continue;
        }
        toggle(b, &section, key, text, "", default);
    }
    let field = Entry::new();
    field.set_placeholder_text(Some("New tab page"));
    ui::accessible_name(&field, "Home page");
    field.set_text(&b.profile.db.get("homepage", ""));
    field.set_width_chars(22);
    let save = Button::with_label("Save");
    save.style_context().add_class("action");
    let control = gtk::Box::new(Horizontal, 8);
    control.add(&field);
    control.add(&save);
    row(
        &section,
        "Home page",
        "Leave blank to use the new tab page.",
        &control,
    );
    save.connect_clicked(clone!(@weak b, @weak field => move |_| {
        let text = field.text();
        let value = text.trim();
        if value.is_empty() {
            b.set("homepage", "");
        } else if let Some(url) = data::web_url(value) {
            b.set("homepage", url.as_str());
        } else {
            return b.notify("Use a full HTTP or HTTPS web address.");
        }
        b.notify("Home page saved.");
    }));
    field.connect_activate(clone!(@weak save => move |_| save.emit_clicked()));
}

fn startup(b: &Rc<Browser>, pane: &gtk::Box) {
    let area = group(pane);
    let mode = choice(
        b,
        &area,
        "startup",
        "When Bomby starts",
        "new",
        &[
            ("new", "Open a new tab"),
            ("restore", "Continue where you left off"),
            ("pages", "Open specific pages"),
        ],
    );
    pane.add(&ui::wrap("With history on, pinned websites reopen from the last closed regular window. Continue where you left off also restores your other websites and selected tab, up to 50 tabs in total.","muted"));
    heading(pane, "Startup pages");
    let area = group(pane);
    let pages = b.profile.db.startup_urls().unwrap_or_default();
    for (index, url) in pages.iter().enumerate() {
        let remove = ui::icon("trash", 17, "Remove startup page", "");
        row(&area, url, "", &remove);
        remove.connect_clicked(clone!(@weak b => move |_| {
            let mut list = b.profile.db.startup_urls().unwrap_or_default();
            if index < list.len() {
                list.remove(index);
            }
            if let Err(e) = b.profile.db.set_startup(&list) {
                return b.notify(&e.to_string());
            }
            if list.is_empty() {
                b.set("startup", "new");
            }
            b.act("reload");
        }));
    }
    let line = gtk::Box::new(Horizontal, 10);
    line.set_margin(16);
    let entry = Entry::new();
    entry.set_placeholder_text(Some("https://example.org/"));
    let add = Button::with_label("Add page");
    add.style_context().add_class("action");
    line.pack_start(&entry, true, true, 0);
    line.add(&add);
    area.add(&line);
    add.connect_clicked(clone!(@weak b, @weak entry, @weak mode => move |_| {
        let Some(url) = data::web_url(entry.text().trim()) else {
            return b.notify("Use a full HTTP or HTTPS address.");
        };
        let mut list = b.profile.db.startup_urls().unwrap_or_default();
        if !list.iter().any(|s| s == url.as_str()) {
            list.push(url.into());
        }
        if let Err(e) = b.profile.db.set_startup(&list) {
            return b.notify(&e.to_string());
        }
        mode.set_active_id(Some("pages"));
        b.act("reload");
    }));
    entry.connect_activate(clone!(@weak add => move |_| add.emit_clicked()));
}

fn privacy(b: &Rc<Browser>, pane: &gtk::Box) {
    let area = group(pane);
    if !b.profile.private() {
        toggle(
            b,
            &area,
            "history",
            "Save browsing history",
            "Turning this off clears saved tabs and pins and disconnects local history refresh.",
            true,
        );
        let history = button(
            &area,
            "Browsing history",
            "Review visits and remove individual pages.",
            "Manage",
        );
        history.connect_clicked(clone!(@weak b => move |_| b.act("history")));
    }
    let cache = button(
        &area,
        "Cached images and files",
        "Keep cookies and website sign-ins.",
        "Clear cache",
    );
    cache.connect_clicked(clone!(@weak b => move |_| clear(&b, true)));
    let cookies = button(
        &area,
        "Cookies and site data",
        "Clearing this will sign you out of websites.",
        "Clear data",
    );
    cookies.connect_clicked(clone!(@weak b => move |_| clear(&b, false)));
    let sites = button(
        &area,
        "Data stored by sites",
        "View cookies and storage by site. Remove data for individual sites.",
        "Manage sites",
    );
    sites.connect_clicked(clone!(@weak b => move |_| b.show_page("bomby://settings/sites")));
    heading(pane, "Site settings");
    let area = group(pane);
    let permissions = button(
        &area,
        "Site permissions",
        "Embedded sign-ins, location, notifications, camera and microphone.",
        "Manage permissions",
    );
    permissions
        .connect_clicked(clone!(@weak b => move |_| b.show_page("bomby://settings/permissions")));
    toggle(
        b,
        &area,
        "third",
        "Block third-party cookies",
        "Some embedded sign-in forms may require these cookies.",
        true,
    );
    toggle(
        b,
        &area,
        "itp",
        "Limit cross-site tracking",
        "Use WebKit tracking prevention.",
        true,
    );
    toggle(
        b,
        &area,
        "js",
        "Allow JavaScript",
        "Google verification and many interactive sites require JavaScript.",
        true,
    );
    toggle(b, &area, "images", "Load images", "", true);
    toggle(
        b,
        &area,
        "allow_fullscreen",
        "Allow sites to enter full screen",
        "Press Esc or F11 to exit full screen.",
        true,
    );
    toggle(
        b,
        &area,
        "gesture",
        "Require a click to play media",
        "",
        true,
    );
}

fn default_browser(b: &Rc<Browser>, pane: &gtk::Box) {
    let area = group(pane);
    let make = button(
        &area,
        "Make Bomby your default browser",
        "Use Bomby for HTTP and HTTPS links on your Linux desktop.",
        "Make default",
    );
    make.style_context().add_class("primary");
    make.connect_clicked(clone!(@weak b => move |button| {
        button.set_sensitive(false);
        glib::MainContext::default().spawn_local(
            clone!(@weak b, @weak button => async move {
                let result = gio::spawn_blocking(|| {
                    Command::new("xdg-settings")
                        .args([
                            "set",
                            "default-web-browser",
                            "io.github.bomby.Browser.desktop",
                        ])
                        .status()
                        .is_ok_and(|s| s.success())
                })
                .await;
                button.set_sensitive(true);
                b.notify(if matches!(result, Ok(true)) {
                    "Default browser updated."
                } else {
                    "Install the desktop entry, then select Bomby in your desktop settings."
                });
            }),
        );
    }));
}
fn downloads(b: &Rc<Browser>, pane: &gtk::Box) {
    let area = group(pane);
    let path = crate::downloads::directory(&b.profile.db);
    let change = button(&area, "Location", &path.to_string_lossy(), "Change…");
    change.connect_clicked(clone!(@weak b => move |_| {
        if let Some(path) = dialogs::choose(&b, "Choose your downloads folder", true) {
            b.set("download_path", &path.to_string_lossy());
            b.act("reload");
        }
    }));
    toggle(
        b,
        &area,
        "ask_download",
        "Ask where to save each file",
        "",
        true,
    );
    let show = button(
        &area,
        "Download history",
        "See files saved by this profile.",
        "View downloads",
    );
    show.connect_clicked(clone!(@weak b => move |_| b.act("downloads")));
}

fn number(
    b: &Rc<Browser>,
    group: &gtk::Box,
    title: &str,
    key: &'static str,
    default: u32,
    limits: (u32, u32, u32),
) {
    let (min, max, step) = limits;
    let spin = gtk::SpinButton::with_range(min as f64, max as f64, step as f64);
    spin.set_value(b.profile.db.get(key, "").parse::<u32>().unwrap_or(default) as f64);
    spin.set_numeric(true);
    ui::accessible_name(&spin, title);
    spin.connect_value_changed(
        clone!(@weak b => move |s| b.set(key, &s.value_as_int().to_string())),
    );
    row(group, title, "", &spin);
}

fn zoom_levels(b: &Rc<Browser>, area: &gtk::Box, filter: &gtk::SearchEntry) {
    ui::clear(area);
    match b.profile.db.zoom_levels(&filter.text()) {
        Ok(items) if items.is_empty() => area.add(&message(if filter.text().is_empty() {
            "Zoom in or out on a website to save its zoom level. Ctrl+0 restores the default."
        } else {
            "No matching sites."
        })),
        Ok(items) => {
            let more = items.len() > 50;
            for (host, percent) in items.into_iter().take(50) {
                let reset = button(area, &host, &format!("{percent}%"), "Reset");
                ui::accessible_name(&reset, &format!("Reset zoom for {host}"));
                reset.connect_clicked(clone!(@weak b, @weak area, @weak filter => move |_| {
                    b.set_site_zoom(&host, None);
                    zoom_levels(&b, &area, &filter);
                }));
            }
            if more {
                area.add(&message(
                    "Showing the first 50 sites. Filter by site name to see more.",
                ));
            }
        }
        Err(e) => area.add(&message(&e.to_string())),
    }
    area.show_all();
}

pub(super) fn render(b: &Rc<Browser>, pane: &gtk::Box, key: &str) {
    if b.profile.private() && matches!(key, "default" | "startup" | "autofill" | "reset") {
        group(pane).add(&message("This setting is available in a regular window. Private sessions do not save profile settings."));
        return;
    }
    match key {
        "appearance" => appearance(b, pane),
        "privacy" => privacy(b, pane),
        "performance" => {
            let area = group(pane);
            toggle(b,&area,"compact","Memory saver","Keep fewer resources in memory and reload pages when navigating back. HTTP caching stays on.",false);
            toggle(b,&area,"lazy_tabs","Load background tabs when selected","Restoring a window loads the selected site right away. Other tabs wait until you open them.",true);
            toggle(
                b,
                &area,
                "preload",
                "Preload the web engine at startup",
                "Initialize WebKit after the first window opens. No website is requested.",
                false,
            );
            toggle(b, &area, "smooth", "Smooth scrolling", "", true);
            let unload = button(
                &area,
                "Unload background tabs",
                "Free memory in this window. Pinned tabs and pages loading, playing audio or capturing media stay open.",
                "Review tabs",
            );
            unload.connect_clicked(clone!(@weak b => move |_| b.unload_background()));
            let sys = button(
                &area,
                "Graphics acceleration",
                "Manage hardware rendering in System.",
                "System",
            );
            sys.connect_clicked(clone!(@weak b => move |_| b.show_page("bomby://settings/system")));
            if !b.profile.private() {
                heading(pane, "Automatic tab unloading");
                let area = group(pane);
                choice(
                    b,
                    &area,
                    "unload_after",
                    "Unload untouched background tabs",
                    "off",
                    &[
                        ("off", "Off"),
                        ("5", "After 5 minutes"),
                        ("15", "After 15 minutes"),
                        ("30", "After 30 minutes"),
                        ("60", "After 1 hour"),
                    ],
                );
                pane.add(&ui::wrap("Tabs reload when selected and can lose unsaved changes. Bomby skips pinned tabs, pages you clicked or typed in, and pages loading, playing audio or capturing media.", "muted"));
            }
        }
        "search" => {
            let area = group(pane);
            let providers: Vec<_> = data::ENGINES
                .iter()
                .map(|(name, _)| (*name, *name))
                .collect();
            choice(
                b,
                &area,
                "search",
                "Search engine used in the address bar",
                "Google",
                &providers,
            );
            toggle(
                b,
                &area,
                "suggest",
                "Suggest local pages while typing",
                "Use recent history and bookmarks without sending keystrokes to a search provider.",
                true,
            );
            heading(pane, "Google Search");
            let area = group(pane);
            let help=button(&area,"Unusual traffic or CAPTCHA","Complete Google's verification on the page. A shared network can trigger this check. Bomby does not retry or reroute your search.","Google help");
            help.connect_clicked(clone!(@weak b => move |_| b.act("search-help")));
            let privacy = button(
                &area,
                "JavaScript and cookies",
                "Google verification needs JavaScript. Review site settings if it won't load.",
                "Site settings",
            );
            privacy.connect_clicked(
                clone!(@weak b => move |_| b.show_page("bomby://settings/privacy")),
            );
        }
        "startup" => startup(b, pane),
        "default" => default_browser(b, pane),
        "languages" => {
            let area = group(pane);
            choice(
                b,
                &area,
                "language",
                "Preferred website language",
                "",
                &[
                    ("", "System language"),
                    ("en-US", "English (US)"),
                    ("en-GB", "English (UK)"),
                    ("de-DE", "Deutsch"),
                    ("fr-FR", "Français"),
                    ("es-ES", "Español"),
                    ("it-IT", "Italiano"),
                    ("pt-BR", "Português"),
                    ("ja-JP", "日本語"),
                    ("zh-CN", "中文"),
                    ("hi-IN", "हिन्दी"),
                    ("ar", "العربية"),
                    ("ur", "اردو"),
                ],
            );
            toggle(
                b,
                &area,
                "spell",
                "Check spelling",
                "Uses the dictionaries installed on this device.",
                true,
            );
        }
        "accessibility" => {
            let area = group(pane);
            number(b, &area, "Default page zoom (%)", "zoom", 100, (30, 500, 5));
            toggle(
                b,
                &area,
                "text_only",
                "Zoom text only",
                "Leave images and layout at their original scale.",
                false,
            );
            number(b, &area, "Default font size (px)", "font", 16, (9, 48, 1));
            number(
                b,
                &area,
                "Minimum font size (px)",
                "minimum_font",
                0,
                (0, 32, 1),
            );
            heading(pane, "Site zoom levels");
            let filter = gtk::SearchEntry::new();
            filter.set_placeholder_text(Some("Filter zoom levels"));
            ui::accessible_name(&filter, "Filter zoom levels");
            pane.add(&filter);
            let list = group(pane);
            zoom_levels(b, &list, &filter);
            filter.connect_search_changed(
                clone!(@weak b, @weak list => move |entry| zoom_levels(&b, &list, entry)),
            );
        }
        "downloads" => downloads(b, pane),
        "system" => system::render(b, pane),
        "autofill" => {
            let area = group(pane);
            area.add(&message("On a secure HTTPS page, use the browser menu to open Password manager or Contact autofill. Save one login per site and a shared contact card in the desktop keyring. Choose “Fill saved” to share the selected details with the open site."));
            let passwords = button(
                &area,
                "Google Password Manager",
                "View saved passwords and passkeys on Google's website. They stay in your account.",
                "Open on Google",
            );
            passwords.connect_clicked(
                clone!(@weak b => move |_| b.new_tab(Some("https://passwords.google.com/"))),
            );
        }
        "reset" => {
            let reset_btn=button(&group(pane),"Restore original settings","Restores browser preferences and turns off extensions. Your library, cookies and keyring entries are kept.","Reset settings");
            reset_btn.connect_clicked(clone!(@weak b => move |_| reset(&b)));
        }
        "about" => {
            let area = group(pane);
            let release = button(
                &area,
                &format!("Bomby {}", env!("CARGO_PKG_VERSION")),
                &format!(
                    "Rust desktop browser for Linux. Pages run in {} with JavaScriptCore.",
                    system::webkit_version()
                ),
                "Check releases",
            );
            release.connect_clicked(clone!(@weak b => move|_|b.new_tab(Some("https://github.com/MuhammadShahzeb123/bomby/releases"))));
            area.add(&message("Preview build. Keep WebKitGTK updated through your distribution’s software updater."));
            let project = button(
                &area,
                "Source and notices",
                "Read the project documentation and third-party licenses.",
                "View on GitHub",
            );
            project.connect_clicked(
                clone!(@weak b => move |_| b.new_tab(Some("https://github.com/MuhammadShahzeb123/bomby"))),
            );
        }
        _ => {}
    }
}

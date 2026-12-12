//! Optional, local-only new-tab renderer. It never uses a profile's website
//! context, cookies, user scripts or extension manager. The script handler is
//! registered on this one view and ordinary navigation always uses another view.
use crate::{browser::Browser, home, ui};
use glib::clone;
use gtk::prelude::*;
use javascriptcore::ValueExt;
use std::{cell::Cell, rc::Rc};
use webkit2gtk::{
    HardwareAccelerationPolicy, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    PolicyDecisionExt, PolicyDecisionType, SettingsExt, URIRequestExt, UserContentManager,
    UserContentManagerExt, WebView, WebViewExt,
};

fn document(tools: bool, clock: bool, twelve: bool, dim: bool) -> String {
    let nonce = glib::uuid_string_random();
    let shortcuts = if tools { "yes" } else { "no" };
    let css = include_str!("../assets/glass.min.css");
    let script = include_str!("../assets/glass.min.js");
    let wallpaper = glib::base64_encode(include_bytes!("../assets/moonrise.png"));
    format!(
        r#"<!doctype html><html lang="en" class="dark"><head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>New tab</title><style>{css}</style></head>
<body data-tools="{shortcuts}" data-clock="{clock}" data-twelve="{twelve}" data-dim="{dim}"><img id="moon" alt="" src="data:image/png;base64,{wallpaper}"><div id="root"></div>
<script nonce="{nonce}">{script}</script></body></html>"#
    )
}

pub fn build(b: &Rc<Browser>) -> gtk::Box {
    let area = gtk::Box::new(gtk::Orientation::Vertical, 0);
    area.set_widget_name("glass-tab");
    // Applying Appearance updates every new tab, including hidden ones. Only
    // create WebKit views after a tab has actually been shown and painted.
    let queued = Rc::new(Cell::new(false));
    area.connect_draw(
        clone!(@weak b => @default-return glib::Propagation::Proceed, move |area, _| {
            if !queued.replace(true) {
                glib::idle_add_local_once(
                    clone!(@weak area, @weak b, @strong queued => move || {
                        if area.is_mapped() {
                            mount(&b, &area);
                            area.show_all();
                        } else {
                            queued.set(false);
                        }
                    }),
                );
            }
            glib::Propagation::Proceed
        }),
    );
    area
}

fn mount(b: &Rc<Browser>, area: &gtk::Box) {
    let context = b.profile.glass_context();
    let scripts = UserContentManager::new();
    let settings = webkit2gtk::Settings::new();
    settings.set_enable_html5_local_storage(false);
    let db = &b.profile.db;
    let accelerated = db.flag("gpu", crate::profile::graphics_available());
    settings.set_enable_webgl(accelerated && db.flag("webgl", true));
    settings.set_allow_file_access_from_file_urls(false);
    settings.set_allow_universal_access_from_file_urls(false);
    settings.set_allow_modal_dialogs(false);
    if !accelerated {
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
    }
    let view = WebView::builder()
        .web_context(&context)
        .settings(&settings)
        .user_content_manager(&scripts)
        .build();
    view.set_background_color(&gtk::gdk::RGBA::new(
        16.0 / 255.0,
        25.0 / 255.0,
        42.0 / 255.0,
        1.0,
    ));
    view.connect_decide_policy(|_, d, kind| {
        if kind == PolicyDecisionType::Response {
            return false;
        }
        let uri = d
            .downcast_ref::<NavigationPolicyDecision>()
            .and_then(|d| d.navigation_action())
            .and_then(|a| a.request())
            .and_then(|r| r.uri());
        if kind == PolicyDecisionType::NavigationAction && uri.as_deref() == Some("about:blank") {
            return false;
        }
        d.ignore();
        true
    });
    let ready = Rc::new(Cell::new(false));
    scripts.connect_script_message_received(
        Some("start"),
        clone!(@weak b, @weak view, @strong ready => move |_, result| {
            if view.uri().as_deref() != Some("about:blank") {
                return;
            }
            let Some(value) = result.js_value().filter(ValueExt::is_string) else {
                return;
            };
            let msg = value.to_str();
            match msg.as_str() {
                "ready" => {
                    ready.set(true);
                    return;
                }
                "webgl" | "css" => {
                    if b.timing {
                        eprintln!("Bomby glass renderer: {msg}");
                    }
                    return;
                }
                _ => {}
            }
            if !view.is_mapped() {
                return;
            }
            // Detach the local view only after WebKit's signal returns.
            glib::idle_add_local_once(
                clone!(@weak b, @weak view => move || {
                    if !view.is_mapped() {
                        return;
                    }
                    match msg.as_str() {
                        "appearance" => b.show_page("bomby://settings/appearance"),
                        "bookmarks" | "history" | "extensions" | "import" | "settings" => {
                            b.act(&msg)
                        }
                        _ => {
                            if let Some(input) =
                                msg.strip_prefix("visit ").filter(|s| s.len() <= 65536)
                            {
                                b.navigate(input);
                            }
                        }
                    }
                }),
            );
        }),
    );
    if !scripts.register_script_message_handler("start") {
        area.pack_start(&home::native(b), true, true, 0);
        return;
    }
    let fallback = clone!(@weak b, @weak area => move || {
        ui::clear(&area);
        area.pack_start(&home::native(&b), true, true, 0);
        area.show_all();
        b.notify("Liquid Glass could not start. Showing the native new tab.");
    });
    let failed = fallback.clone();
    view.connect_web_process_terminated(move |_, _| failed());
    area.pack_start(&view, true, true, 0);
    let page = document(
        db.flag("tools", true),
        db.flag("time", true),
        db.flag("twelve", false),
        db.flag("dim", false),
    );
    view.load_html(&page, None);
    glib::timeout_add_seconds_local_once(15, move || {
        if !ready.get() {
            fallback()
        }
    });
}

#[test]
fn contains_only_inline_assets_with_restricted_policy() {
    let html = document(false, false, false, true);
    assert!(html.contains("connect-src 'none'"));
    assert!(html.contains("form-action 'none'"));
    assert!(html.contains("data-tools=\"no\""));
    assert_eq!(html.matches("</script>").count(), 1);
    assert!(!html.contains("<script src="));
}

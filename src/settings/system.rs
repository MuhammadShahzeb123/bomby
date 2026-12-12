//! Show the exact, user-approved support text before copying anything. Do
//! not collect user agents, URLs, paths, account details or extension names.
use super::*;

pub(super) fn webkit_version() -> String {
    use webkit2gtk::ffi;
    // These argument-free version getters return integers from the running
    // library. gtk-rs exposes them only through its sys bindings.
    let (a, b, c) = unsafe {
        (
            ffi::webkit_get_major_version(),
            ffi::webkit_get_minor_version(),
            ffi::webkit_get_micro_version(),
        )
    };
    format!("WebKitGTK {a}.{b}.{c}")
}

fn summary(b: &Browser) -> Vec<(&'static str, String)> {
    let db = &b.profile.db;
    let graphics = crate::profile::graphics_available();
    let display = match b.window.display().type_().name() {
        "GdkWaylandDisplay" => "Wayland",
        "GdkX11Display" => "X11",
        _ => "GTK",
    };
    let flag = |name, default| {
        if db.flag(name, default) {
            "On".to_string()
        } else {
            "Off".to_string()
        }
    };
    let enabled = db.0.query_row(
        "SELECT count(*) FROM extensions WHERE enabled=1",
        [],
        |row| row.get::<_, usize>(0),
    );
    vec![
        ("Browser", format!("Bomby {}", env!("CARGO_PKG_VERSION"))),
        (
            "Platform",
            format!("Linux {} · {display}", std::env::consts::ARCH),
        ),
        (
            "Interface",
            format!(
                "GTK {}.{}.{}",
                gtk::major_version(),
                gtk::minor_version(),
                gtk::micro_version()
            ),
        ),
        ("Engine", webkit_version()),
        (
            "Web sandbox",
            if crate::sandbox::available() {
                "Required"
            } else {
                "Permission blocked"
            }
            .into(),
        ),
        (
            "Graphics device",
            if graphics {
                "Detected"
            } else {
                "None detected"
            }
            .into(),
        ),
        (
            "Acceleration policy",
            if db.flag("gpu", graphics) {
                "On demand"
            } else {
                "Off"
            }
            .into(),
        ),
        ("WebGL allowed", flag("webgl", true)),
        ("JavaScript", flag("js", true)),
        ("Third-party cookie blocking", flag("third", true)),
        ("Tracking prevention", flag("itp", true)),
        ("Memory saver", flag("compact", false)),
        (
            "Enabled extensions",
            enabled
                .map(|n| n.to_string())
                .unwrap_or_else(|_| "Unknown".into()),
        ),
    ]
}

fn show(b: &Browser) {
    use gtk::ResponseType::{Accept, Close};
    let rows = summary(b);
    let dialog = dialogs::dialog(
        b,
        "Browser diagnostics",
        &[("Close", Close), ("Copy details", Accept)],
    );
    dialog.set_default_size(448, -1);
    let area = dialog.content_area();
    let table = gtk::Grid::new();
    table.set_column_spacing(18);
    table.set_row_spacing(8);
    for (index, (name, value)) in rows.iter().enumerate() {
        let title = ui::label(name, "muted");
        title.set_hexpand(true);
        table.attach(&title, 0, index as i32, 1, 1);
        let text = ui::label(value, "body");
        text.set_xalign(1.);
        table.attach(&text, 1, index as i32, 1, 1);
    }
    area.add(&table);
    let hint = ui::wrap(
        "Only the items above go to your clipboard. Bomby does not send this report anywhere.",
        "muted",
    );
    hint.set_margin_top(8);
    area.add(&hint);
    dialog.show_all();
    let result = dialog.run();
    dialog.close();
    if result == Accept {
        let text = rows
            .into_iter()
            .map(|(name, value)| format!("{name}  ·  {value}"))
            .collect::<Vec<_>>()
            .join("\n");
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&text);
        b.notify("Browser details copied.");
    }
}

pub(super) fn render(b: &Rc<Browser>, pane: &gtk::Box) {
    let area = group(pane);
    let gpu = crate::profile::graphics_available();
    let detail = if gpu {
        "A graphics device was detected. WebKit decides which content to accelerate."
    } else {
        "No accessible graphics device was detected. Software rendering is the default."
    };
    toggle(
        b,
        &area,
        "gpu",
        "Use graphics acceleration when available",
        detail,
        gpu,
    );
    toggle(
        b,
        &area,
        "webgl",
        "Allow WebGL",
        "Enable 3D content on websites.",
        true,
    );
    area.add(&message("Bomby uses your Linux desktop’s network and proxy configuration. It does not route searches through a separate proxy."));
    heading(pane, "Troubleshooting");
    let area = group(pane);
    let diagnostics = button(&area,"Browser diagnostics","Review the installed engine, graphics policy and privacy settings before sharing a bug report.","View details");
    diagnostics.connect_clicked(clone!(@weak b => move |_| show(&b)));
    let timing = button(&area,"Page timing","On a website, click the site button left of the address and choose Page timing to see where the wait occurs.","Performance");
    timing.connect_clicked(clone!(@weak b => move |_| b.show_page("bomby://settings/performance")));
}

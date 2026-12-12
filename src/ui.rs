//! Shared chrome metrics and monochrome symbols. The masks use the foreground
//! color of their GTK control, including hover, focus and disabled states.
use gtk::{gdk::prelude::GdkPixbufExt, gdk_pixbuf::Pixbuf, prelude::*, Button, Label};
use std::{cell::RefCell, collections::HashMap, io::Cursor};

thread_local! {
    static MASKS: RefCell<HashMap<&'static str,gtk::cairo::Surface>>=RefCell::new(HashMap::new());
}

fn path(name: &str) -> &'static str {
    match name {
        "back"=>"M20 12H4M11 5l-7 7 7 7",
        "forward"=>"M4 12h16M13 5l7 7-7 7",
        "reload"=>"M20 10a8 8 0 1 0-.8 6M20 4v6h-6",
        "home"=>"M3 10.5 12 3l9 7.5M5 9v11h5v-6h4v6h5V9",
        "close"=>"M6 6l12 12M6 18 18 6",
        "private"=>"M3 11h18M6 11l2-7 4 1 4-1 2 7M10 16.5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M20 16.5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M10 16q2-2 4 0",
        "undo"=>"M8 5 3 10l5 5M3 10h11a6 6 0 0 1 6 6v3",
        "bar"=>"M3 5h18v14H3ZM3 10h18M6 7.5h2M11 7.5h2",
        "import"=>"M10 4h9a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-9M3 12h12M10 7l5 5-5 5",
        "print"=>"M6 8V3h12v5M6 17H3V8h18v9h-3M6 13h12v8H6ZM17 10.5h1",
        "code"=>"M8 6 2 12l6 6M16 6l6 6-6 6M14 4l-4 16",
        "full"=>"M4 10V4h6M14 4h6v6M20 14v6h-6M10 20H4v-6",
        "zoom"=>"M21 21l-5-5M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M7 10.5h7M10.5 7v7",
        "plus"=>"M4.5 12h15M12 4.5v15",
        "minimize"=>"M5 12h14",
        "maximize"=>"M5 5h14v14H5Z",
        "restore"=>"M8 7V4h12v12h-3M4 8h12v12H4Z",
        "chevron"=>"M6.5 9.5 12 15l5.5-5.5",
        "right"=>"M9 6l6 6-6 6",
        "menu"=>"M12 4a1 1 0 1 0 .01 0M12 11a1 1 0 1 0 .01 0M12 18a1 1 0 1 0 .01 0",
        "search"=>"M20.5 20.5 16 16M18 10.8a7.2 7.2 0 1 1-14.4 0 7.2 7.2 0 1 1 14.4 0",
        "star"|"saved"=>"M12 2.8 15 9l6.9 1-5 4.8 1.2 6.7L12 18.2l-6.1 3.3 1.2-6.7-5-4.8L9 9Z",
        "bookmark"=>"M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4Z",
        "folder"=>"M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
        "history"=>"M3 5v5h5M3.3 10A9 9 0 1 1 4 16M12 7v5l3 2",
        "download"=>"M12 3v12M6.5 10 12 15.5 17.5 10M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4",
        "extensions"=>"M4 4h5a2.6 2.6 0 1 1 5.2 0H19v5a2.6 2.6 0 1 1 0 5.2V20h-5a2.6 2.6 0 1 0-5.2 0H4v-5a2.6 2.6 0 1 0 0-5.2Z",
        "settings"=>"M10 3h4l.6 2.4 2 .9 2.2-1.1 2 3.5L19 10.4v3.2l1.8 1.7-2 3.5-2.2-1.1-2 .9L14 21h-4l-.6-2.4-2-.9-2.2 1.1-2-3.5L5 13.6v-3.2L3.2 8.7l2-3.5 2.2 1.1 2-.9ZM15.1 12a3.1 3.1 0 1 1-6.2 0 3.1 3.1 0 1 1 6.2 0",
        "site"=>"M4 7h3M12 7h8M4 17h8M17 17h3M12 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M17 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0",
        "warning"=>"M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a1.8 1.8 0 0 1-1.6 2.6H4A1.8 1.8 0 0 1 2.4 18ZM12 9v4m0 3.4v.4",
        "shield"=>"M4 5.5 12 2l8 3.5v6c0 5-4 8-8 10-4-2-8-5-8-10ZM8.5 12l2.4 2.4 4.8-5",
        "key"=>"M12 12a5 5 0 1 1-1.4-3.5L21 8.5V13h-3v3h-3v-3.5L12 12ZM7 12.1h.1",
        "user"=>"M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M15 9a3 3 0 1 1-6 0 3 3 0 1 1 6 0M6.7 18c1.9-4.4 8.7-4.4 10.6 0",
        "gauge"=>"M4.5 19a9.3 9.3 0 1 1 15 0ZM12 14l5-6M13 14a1 1 0 1 1-2 0 1 1 0 1 1 2 0",
        "paint"=>"M12 3a9 9 0 0 0 0 18c2.4 0 2.6-1.9 1.7-3.5-.8-1.6.1-2.5 1.5-2.5H17c6 0 5.5-12-5-12ZM7.4 10h.2M12 7h.2M16.5 10h.2M7.4 15h.2",
        "window"=>"M3 5h18v14H3ZM3 9h18",
        "power"=>"M12 2v9M6.4 5a9 9 0 1 0 11.2 0",
        "globe"=>"M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M3 12h18M12 3q-8 9 0 18 8-9 0-18Z",
        "access"=>"M14 4.5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M4 8l8 1 8-1M12 9v5M7 21l5-7 5 7",
        "system"=>"M3 4h18v13H3ZM8 21h8M12 17v4",
        "info"=>"M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M11 11h1v5h1M12 7.6v.4",
        "trash"=>"M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
        "external"=>"M14 4h6v6M20 4 10 14M10 5H4v15h15v-6",
        "edit"=>"m4 16-1 5 5-1L21 7 17 3ZM14 6l4 4",
        "sound"=>"M3 9h4l5-5v16l-5-5H3ZM16 8q4 4 0 8M19 5q6 7 0 14",
        "muted"=>"M3 9h4l5-5v16l-5-5H3ZM16 9l6 6M22 9l-6 6",
        "pin"=>"m9 3 12 12m-2-2-6 3-2 4-7-7 4-2 3-6M7.5 16.5 3 21",
        "check"=>"M4 12l5 5L20 6",
        _=>"M3 12h18",
    }
}

pub fn symbol(name: &'static str, size: i32) -> gtk::DrawingArea {
    let mask=MASKS.with(|cache|cache.borrow_mut().entry(name).or_insert_with(||{
        let fill=if name=="saved"{"black"}else{"none"};
        let svg=format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="72" height="72" viewBox="0 0 24 24" fill="{fill}" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="{}"/></svg>"#,path(name));
        Pixbuf::from_read(Cursor::new(svg.into_bytes())).unwrap().create_surface(1,None::<&gtk::gdk::Window>).unwrap()
    }).clone());
    let image = gtk::DrawingArea::new();
    image.set_size_request(size, size);
    image.set_halign(gtk::Align::Center);
    image.set_valign(gtk::Align::Center);
    image.set_widget_name(name);
    image.connect_draw(move |widget, ctx| {
        let color = widget.style_context().color(widget.state_flags());
        ctx.set_source_rgba(color.red(), color.green(), color.blue(), color.alpha());
        ctx.scale(size as f64 / 72., size as f64 / 72.);
        let _ = ctx.mask_surface(&mask, 0., 0.);
        glib::Propagation::Proceed
    });
    image
}

pub fn set_symbol(button: &Button, name: &'static str, size: i32) {
    if let Some(old) = button.child() {
        if old.widget_name() == name {
            return;
        }
        button.remove(&old);
    }
    let glyph = symbol(name, size);
    glyph.show();
    button.add(&glyph);
}

pub fn accessible_name(widget: &impl IsA<gtk::Widget>, title: &str) {
    use gtk::atk::prelude::AtkObjectExt;
    if let Some(object) = widget.accessible() {
        object.set_name(title);
    }
}

fn describe_icon(button: &Button) {
    if let Some(tip) = button.tooltip_text() {
        accessible_name(button, tip.split('·').next().unwrap_or(&tip).trim());
    }
}

pub fn icon(name: &'static str, size: i32, tip: &str, action: &str) -> Button {
    let b = Button::new();
    b.set_tooltip_text(Some(tip));
    describe_icon(&b);
    b.connect_tooltip_text_notify(describe_icon);
    b.set_focus_on_click(false);
    if !action.is_empty() {
        b.set_action_name(Some(action));
    }
    b.style_context().add_class("icon");
    set_symbol(&b, name, size);
    b
}
pub fn class(w: &impl IsA<gtk::Widget>, name: &str, on: bool) {
    if on {
        w.style_context().add_class(name)
    } else {
        w.style_context().remove_class(name)
    }
}
pub fn label(text: &str, class: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_xalign(0.);
    l.style_context().add_class(class);
    l
}
pub fn wrap(text: &str, kind: &str) -> Label {
    let l = label(text, kind);
    l.set_line_wrap(true);
    l.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_max_width_chars(55);
    l
}
pub fn clear(area: &gtk::Box) {
    for old in area.children() {
        area.remove(&old);
    }
}
pub fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.add(child);
    scroll
}

pub fn install_css() {
    let css = gtk::CssProvider::new();
    let mut sheet = include_str!("style.css").to_string();
    for dark in [false, true] {
        let mut palette =
            include_str!("colors.css").replace("ROOT", if dark { ".bomby.dark" } else { ".bomby" });
        for (key, light, night) in [
            ("@frame", "#dee8f7", "#171a22"),
            ("@surface", "#ffffff", "#252832"),
            ("@field", "#eff3f9", "#181b24"),
            ("@ink", "#182134", "#eff3ff"),
            ("@text", "#364152", "#d8deee"),
            ("@subtle", "#586679", "#b2bcd1"),
            ("@line", "#dfe5ef", "#393f4f"),
            ("@disabled", "#aab3c1", "#737c90"),
            ("@accent", "#195bbf", "#a5c7ff"),
            ("@tint", "#e8f0ff", "#34425d"),
            ("@avatar", "#285daf", "#505caa"),
            ("@hover", "rgba(27,58,98,.085)", "rgba(224,235,255,.105)"),
            ("@press", "rgba(27,58,98,.15)", "rgba(224,235,255,.18)"),
            ("@action", "#174fbe", "#aecaff"),
            ("@paper", "#f7f9fd", "#1e212a"),
        ] {
            palette = palette.replace(key, if dark { night } else { light });
        }
        sheet.push_str(&palette);
    }
    css.load_from_data(sheet.as_bytes())
        .expect("Browser stylesheet");
    gtk::StyleContext::add_provider_for_screen(
        &gtk::gdk::Screen::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

pub fn release_on_hide(pop: &gtk::Popover) {
    pop.connect_hide(|p| {
        let pop = p.clone();
        glib::idle_add_local_once(move || pop.set_relative_to(gtk::Widget::NONE));
    });
}

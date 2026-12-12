//! Shared chrome metrics and monochrome symbols. The masks use the foreground
//! color of their GTK control, including hover, focus and disabled states.
use gtk::{prelude::*, Button, Label};
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    static MASKS: RefCell<HashMap<&'static str,gtk::cairo::ImageSurface>>=RefCell::new(HashMap::new());
}

include!(concat!(env!("OUT_DIR"), "/symbols.rs"));

pub fn symbol(name: &'static str, size: i32) -> gtk::DrawingArea {
    let mask = MASKS.with(|cache| {
        cache
            .borrow_mut()
            .entry(name)
            .or_insert_with(|| {
                gtk::cairo::ImageSurface::create_for_data(
                    mask_data(name).to_vec(),
                    gtk::cairo::Format::A8,
                    72,
                    72,
                    72,
                )
                .unwrap()
            })
            .clone()
    });
    let image = gtk::DrawingArea::new();
    // A replacement icon gets realized after the surrounding GTK button.
    // Its own GDK window would cover the middle of the button's hit area.
    // Draw on the parent instead, keeping the whole control clickable.
    image.set_has_window(false);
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

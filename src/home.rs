use crate::{browser::Browser, data, ui};
use glib::clone;
use gtk::{
    gdk_pixbuf::Pixbuf,
    prelude::*,
    Button, Entry,
    Orientation::{Horizontal, Vertical},
};
use std::rc::Rc;

pub fn logo(size: i32) -> Pixbuf {
    thread_local! {
        static LOGO: Pixbuf = Pixbuf::from_bytes(
            &glib::Bytes::from_static(include_bytes!(concat!(env!("OUT_DIR"), "/logo.rgba"))),
            gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 128, 128, 512,
        );
    }
    LOGO.with(|img| {
        img.scale_simple(size, size, gtk::gdk_pixbuf::InterpType::Hyper)
            .unwrap()
    })
}

// All curves share the same two endpoints outside the viewport. Keep the
// artwork below the controls to leave a quiet area for typing and shortcuts.
fn backdrop(area: &gtk::Box, dark: bool) {
    area.connect_draw(move |widget, ctx| {
        let w = widget.allocated_width() as f64;
        let h = widget.allocated_height() as f64;
        let _ = ctx.save();
        ctx.scale(w, h);
        let (base, sky) = if dark {
            ((0.095, 0.11, 0.15), (0.14, 0.18, 0.25))
        } else {
            ((1., 1., 1.), (0.916, 0.948, 1.))
        };
        let background = gtk::cairo::LinearGradient::new(0., 0., 0., 1.);
        background.add_color_stop_rgb(0., base.0, base.1, base.2);
        background.add_color_stop_rgb(0.47, base.0, base.1, base.2);
        background.add_color_stop_rgb(1., sky.0, sky.1, sky.2);
        let _ = ctx.set_source(&background);
        let _ = ctx.paint();
        if h > 450. {
            for i in 0..=17 {
                let t = i as f64 / 17.;
                ctx.move_to(-0.02, 0.63 + 0.27 * t);
                ctx.curve_to(
                    0.19,
                    0.67 + 0.36 * t,
                    0.24,
                    1.07 - 0.18 * t,
                    0.52,
                    0.94 - 0.06 * t,
                );
                ctx.curve_to(
                    0.77,
                    0.82 - 0.08 * t,
                    0.80,
                    0.58 + 0.44 * t,
                    1.03,
                    0.66 + 0.23 * t,
                );
                let gradient = gtk::cairo::LinearGradient::new(0., 0., 1., 0.);
                let alpha = if dark { 0.20 } else { 0.16 };
                gradient.add_color_stop_rgba(0., 0.27, 0.59, 0.96, alpha);
                gradient.add_color_stop_rgba(0.40, 0.45, 0.62, 0.96, 0.044);
                gradient.add_color_stop_rgba(0.7, 0.56, 0.49, 0.95, alpha);
                gradient.add_color_stop_rgba(1., 1., 0.53, 0.44, alpha * 1.6);
                let _ = ctx.set_source(&gradient);
                ctx.set_line_width(0.8 / h);
                let _ = ctx.stroke();
            }
        }
        let _ = ctx.restore();
        glib::Propagation::Proceed
    });
}

fn tile(content: &impl IsA<gtk::Widget>, text: &str) -> Button {
    let tile = Button::new();
    ui::accessible_name(&tile, text);
    tile.style_context().add_class("shortcut");
    let group = gtk::Box::new(Vertical, 10);
    let dot = gtk::Box::new(Horizontal, 0);
    dot.style_context().add_class("bubble");
    dot.set_halign(gtk::Align::Center);
    dot.pack_start(content, true, true, 0);
    group.add(&dot);
    let label = ui::label(text, "shortcut-text");
    label.set_xalign(0.5);
    label.set_max_width_chars(12);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_single_line_mode(true);
    group.add(&label);
    tile.add(&group);
    tile
}

fn shortcuts(b: &Rc<Browser>) -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_widget_name("quick");
    grid.set_halign(gtk::Align::Center);
    grid.set_column_spacing(4);
    grid.set_column_homogeneous(true);
    if let Some(items) = crate::shortcuts::visible(&b.profile.db) {
        let n = items.len();
        for (i, item) in items.into_iter().enumerate() {
            let letter = ui::label(&item.initial(), "initial");
            letter.set_xalign(0.5);
            let button = tile(&letter, &item.name);
            button.style_context().add_class("website");
            button.set_tooltip_text(Some(&item.host()));
            button.connect_clicked(clone!(@weak b => move |_|b.navigate(&item.url)));
            grid.attach(&button, (i % 5) as i32, (i / 5) as i32, 1, 1);
        }
        if n < crate::shortcuts::MAX {
            let add = tile(&ui::symbol("plus", 21), "Add shortcut");
            add.connect_clicked(clone!(@weak b=>move |_| {crate::settings::add_shortcut(&b);}));
            grid.attach(&add, (n % 5) as i32, (n / 5) as i32, 1, 1);
        }
    } else {
        for (i, (glyph, title, action)) in [
            ("bookmark", "Bookmarks", "win.bookmarks"),
            ("history", "History", "win.history"),
            ("extensions", "Extensions", "win.extensions"),
            ("download", "Import Chrome", "win.import"),
            ("settings", "Settings", "win.settings"),
        ]
        .into_iter()
        .enumerate()
        {
            let button = tile(&ui::symbol(glyph, 21), title);
            button.set_action_name(Some(action));
            grid.attach(&button, i as i32, 0, 1, 1);
        }
    }
    grid
}

pub fn build(b: &Rc<Browser>) -> gtk::Box {
    if !b.profile.private()
        && b.profile.db.get("start_design", "silk") == "glass"
        && crate::sandbox::available()
    {
        return crate::glass::build(b);
    }
    native(b)
}

pub fn native(b: &Rc<Browser>) -> gtk::Box {
    let db = &b.profile.db;
    let private = b.profile.private();
    let design = db.get("start_design", "silk");
    let area = gtk::Box::new(Vertical, 0);
    area.set_widget_name("start");
    let dark = b.window.style_context().has_class("dark");
    if design != "plain" {
        backdrop(&area, dark);
    }
    let overlay = gtk::Overlay::new();
    let canvas = gtk::Box::new(Vertical, 0);
    overlay.add(&canvas);
    let column = gtk::Box::new(Vertical, 0);
    column.set_halign(gtk::Align::Center);
    column.set_valign(gtk::Align::Center);
    column.set_margin_bottom(72);
    let logo_box = gtk::Box::new(Horizontal, 9);
    logo_box.set_halign(gtk::Align::Center);
    let logo = gtk::Image::from_pixbuf(Some(&logo(62)));
    logo.set_margin_top(5);
    logo_box.add(&logo);
    logo_box.add(&ui::label(
        if private { "Private" } else { "Bomby" },
        "wordmark",
    ));
    column.add(&logo_box);
    let search = gtk::Box::new(Horizontal, 13);
    search.set_widget_name("search");
    let entry = Entry::new();
    entry.set_width_chars(10);
    ui::accessible_name(&entry, "Search the web or enter an address");
    entry.set_has_frame(false);
    entry.set_input_purpose(gtk::InputPurpose::Url);
    let hint = ui::label("Search the web or enter an address", "hint");
    hint.set_no_show_all(true);
    hint.show();
    hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let field = gtk::Overlay::new();
    field.add(&entry);
    field.add_overlay(&hint);
    field.set_overlay_pass_through(&hint, true);
    entry.connect_changed(clone!(@weak hint => move |e| hint.set_visible(e.text().is_empty())));
    entry.connect_activate(clone!(@weak b => move |e| b.navigate(&e.text())));
    entry.connect_has_focus_notify(
        clone!(@weak search => move |e| ui::class(&search, "focused", e.has_focus())),
    );
    let go = ui::icon("forward", 18, "Go", "");
    go.set_widget_name("go");
    go.connect_clicked(clone!(@weak entry => move |_| entry.emit_activate()));
    let engines = gtk::MenuButton::new();
    engines.set_tooltip_text(Some("Choose search engine"));
    let list = gtk::Menu::new();
    b.style_popup(&list);
    let provider = gtk::Box::new(Horizontal, 6);
    provider.add(&ui::label(&db.get("search", "Google"), "provider"));
    provider.add(&ui::symbol("chevron", 14));
    engines.add(&provider);
    for &(name, _) in data::ENGINES {
        let item = gtk::MenuItem::with_label(name);
        item.connect_activate(clone!(@weak b => move |_| b.set("search", name)));
        list.append(&item);
    }
    list.show_all();
    engines.set_popup(Some(&list));
    engines.set_widget_name("search-provider");
    search.add(&ui::symbol("search", 21));
    search.pack_start(&field, true, true, 0);
    search.add(&engines);
    search.add(&go);
    column.add(&search);
    if private {
        let text=ui::wrap("History and site data disappear when this private session closes. Files you download stay on this device.","private-caption");
        text.set_justify(gtk::Justification::Center);
        text.set_halign(gtk::Align::Center);
        column.add(&text);
    } else if db.flag("tools", true) {
        column.add(&shortcuts(b));
    }
    if !private {
        let edit = Button::new();
        let line = gtk::Box::new(Horizontal, 8);
        line.add(&ui::symbol("edit", 16));
        line.add(&ui::label("Customize", "small"));
        edit.add(&line);
        edit.set_widget_name("customize");
        edit.set_halign(gtk::Align::End);
        edit.set_valign(gtk::Align::End);
        edit.set_tooltip_text(Some("Customize new tab"));
        edit.connect_clicked(
            clone!(@weak b => move |_| b.show_page("bomby://settings/appearance")),
        );
        overlay.add_overlay(&edit);
    }
    search.set_width_request(616);
    area.connect_size_allocate(clone!(@weak column, @weak search => move |_, size| {
        let width = (size.width() - 48).clamp(280, 616);
        let bottom = if size.height() < 510 { 20 } else { 72 };
        if search.width_request() != width || column.margin_bottom() != bottom {
            glib::idle_add_local_once(
                clone!(@weak search, @weak column => move || {
                    search.set_width_request(width);
                    column.set_margin_bottom(bottom);
                }),
            );
        }
    }));
    overlay.add_overlay(&column);
    area.pack_start(&overlay, true, true, 0);
    area
}

use crate::{browser::Browser, dialogs, glass};
use glib::clone;
use gtk::{
    gdk_pixbuf::Pixbuf,
    prelude::*,
    Button, Entry, Label,
    Orientation::{Horizontal, Vertical},
    ResponseType,
};
use std::rc::Rc;

pub fn logo(size: i32) -> Pixbuf {
    Pixbuf::from_read(std::io::Cursor::new(include_bytes!("../assets/bomby.svg")))
        .unwrap()
        .scale_simple(size, size, gtk::gdk_pixbuf::InterpType::Hyper)
        .unwrap()
}

// GTK 3 hides placeholders on focus and some themes force low contrast.
// Keep the hint in a pass-through label so mouse and keyboard still reach the entry.
pub fn hinted(entry: &Entry, text: &str, inset: i32) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    overlay.add(entry);
    let hint = Label::new(Some(text));
    hint.set_xalign(0.);
    hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
    hint.set_margin_start(inset);
    hint.set_margin_end(12);
    hint.style_context().add_class("hint");
    overlay.add_overlay(&hint);
    overlay.set_overlay_pass_through(&hint, true);
    hint.set_no_show_all(true);
    hint.show();
    entry.connect_changed(clone!(@weak hint =>move|e|hint.set_visible(e.text().is_empty())));
    overlay
}

fn symbol(path: &str, size: i32) -> gtk::Image {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="#f7f8ff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"##
    );
    gtk::Image::from_pixbuf(Some(
        &Pixbuf::from_read(std::io::Cursor::new(svg.into_bytes())).unwrap(),
    ))
}

fn clock(time: &Label, date: &Label, twelve: bool) {
    if let Ok(now) = glib::DateTime::now_local() {
        if let Ok(s) = now.format(if twelve { "%l:%M" } else { "%H:%M" }) {
            if time.text() != s.trim() {
                time.set_text(s.trim());
            }
        }
        if let Ok(s) = now.format(if twelve {
            "%A, %B %-d   ·   %p"
        } else {
            "%A, %B %-d"
        }) {
            if date.text() != s {
                date.set_text(&s);
            }
        }
    }
}

fn control(home: &gtk::Box, tip: &str, icon: &str, size: i32) -> Button {
    let button = Button::new();
    button.add(&symbol(icon, size));
    button.set_tooltip_text(Some(tip));
    button.style_context().add_class("lens");
    glass::lens(home, &button);
    button
}

fn customize(b: &Rc<Browser>, wrapper: &gtk::Box) {
    let d = dialogs::dialog(
        b,
        "New tab appearance",
        &[
            ("Cancel", ResponseType::Cancel),
            ("Apply", ResponseType::Accept),
        ],
    );
    let area = d.content_area();
    area.set_widget_name("preferences");
    let mut options = vec![];
    for (key, label, initial) in [
        ("time", "Show clock and date", true),
        ("twelve", "Use a 12-hour clock", false),
        ("tools", "Show browser shortcuts", true),
        ("dim", "Dim the wallpaper", false),
    ] {
        let opt = dialogs::toggle(&area, label, b.profile.db.flag(key, initial));
        options.push((key, opt));
    }
    d.show_all();
    let answer = d.run();
    d.close();
    if answer == ResponseType::Accept {
        for (key, opt) in options {
            if let Err(e) = b
                .profile
                .db
                .set(key, if opt.is_active() { "1" } else { "0" })
            {
                return b.notify(&e.to_string());
            }
        }
        for child in wrapper.children() {
            wrapper.remove(&child);
        }
        wrapper.pack_start(&scene(b, wrapper), true, true, 0);
        wrapper.show_all();
    }
}

pub fn build(b: &Rc<Browser>) -> gtk::Box {
    let wrapper = gtk::Box::new(Vertical, 0);
    wrapper.pack_start(&scene(b, &wrapper), true, true, 0);
    wrapper
}

fn scene(b: &Rc<Browser>, wrapper: &gtk::Box) -> gtk::Box {
    let home = gtk::Box::new(Vertical, 0);
    home.set_widget_name("home");
    glass::background(&home);
    let db = &b.profile.db;
    let private = b.profile.private();
    if private || db.flag("dim", false) {
        home.style_context().add_class("dim");
    }
    let content = gtk::Box::new(Vertical, 0);
    content.set_valign(gtk::Align::Center);
    content.set_halign(gtk::Align::Start);
    content.set_margin_top(32);
    let width = match b.window.allocated_width() {
        0..=1 => 1240,
        w => w,
    };
    let (left, field_width) = layout(width);
    content.set_margin_start(left);
    if (2..670).contains(&b.window.allocated_height()) {
        content.style_context().add_class("small");
    }
    let time = Label::new(None);
    let date = Label::new(None);
    if db.flag("time", true) {
        time.set_widget_name("time");
        time.set_xalign(0.);
        date.set_widget_name("date");
        date.set_xalign(0.);
        let twelve = db.flag("twelve", false);
        clock(&time, &date, twelve);
        glib::timeout_add_seconds_local(
            1,
            clone!(@weak time,@weak date=> @default-return glib::ControlFlow::Break,move||{
                if time.is_mapped(){clock(&time,&date,twelve);}
                glib::ControlFlow::Continue
            }),
        );
        content.add(&time);
        content.add(&date);
    }
    let field = gtk::Box::new(Horizontal, 12);
    field.set_widget_name("lens-search");
    field.set_width_request(field_width);
    glass::lens(&home, &field);
    let mag = symbol(
        "M16.5 16.5 21 21 M18.3 10.7a7.6 7.6 0 1 1-15.2 0 7.6 7.6 0 1 1 15.2 0",
        21,
    );
    mag.set_margin_start(20);
    field.add(&mag);
    let search = Entry::new();
    search.set_tooltip_text(Some("Search the web or enter an address"));
    search.set_width_chars(10);
    search.set_has_frame(false);
    search.connect_has_focus_notify(clone!(@weak field=>move|entry|{
        if entry.has_focus(){field.style_context().add_class("focused");}
        else{field.style_context().remove_class("focused");}
    }));
    search.connect_activate(clone!(@weak b =>move |e| b.navigate(&e.text())));
    field.pack_start(
        &hinted(&search, "Search the web or enter an address", 2),
        true,
        true,
        0,
    );
    let go = Button::new();
    go.set_widget_name("go");
    go.add(&symbol("M4 12h16 M13 5l7 7-7 7", 21));
    go.set_tooltip_text(Some("Go"));
    go.connect_clicked(clone!(@weak search=>move |_|{search.emit_activate();}));
    field.add(&go);
    content.add(&field);
    if private {
        let caption = Label::new(Some(
            "Private browsing  ·  History is off. Downloads stay on this device.",
        ));
        caption.set_widget_name("caption");
        caption.set_line_wrap(true);
        caption.set_max_width_chars(48);
        caption.set_xalign(0.);
        content.add(&caption);
    } else if db.flag("tools", true) {
        let actions = gtk::Box::new(Horizontal, 0);
        actions.set_widget_name("quick");
        actions.set_homogeneous(true);
        for (name,key,path) in [
            ("Bookmarks","bookmarks","M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4Z"),
            ("History","history","M3 5v5h5 M3.1 10a9 9 0 1 1 .8 6 M12 7v5l3 2"),
            ("Extensions","extensions","M4 4h6a2.5 2.5 0 1 1 5 0h5v6a2.5 2.5 0 1 0 0 5v5h-6a2.5 2.5 0 1 0-5 0H4v-6a2.5 2.5 0 1 1 0-5Z"),
            ("Import","import","M12 3v12 M7 10l5 5 5-5 M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4"),
            ("Settings","settings","M10 3h4l.6 2.4 2 .9 2.2-1.1 2 3.5L19 10.4v3.2l1.8 1.7-2 3.5-2.2-1.1-2 .9L14 21h-4l-.6-2.4-2-.9-2.2 1.1-2-3.5L5 13.6v-3.2L3.2 8.7l2-3.5 2.2 1.1 2-.9Z M15.1 12a3.1 3.1 0 1 1-6.2 0 3.1 3.1 0 1 1 6.2 0")
        ]{
            let col=gtk::Box::new(Vertical,8);
            let btn=control(&home,name,path,22);
            btn.set_halign(gtk::Align::Center);
            btn.set_action_name(Some(&format!("win.{key}")));
            col.add(&btn);
            col.add(&Label::new(Some(name)));
            actions.pack_start(&col,true,true,0);
        }
        content.add(&actions);
    }
    home.pack_start(&content, true, true, 0);
    let footer = gtk::Box::new(Horizontal, 8);
    footer.set_widget_name("scene-footer");
    footer.add(&symbol(
        "M2 19l7-12 4 7 3-5 6 10Z M16 6a2 2 0 1 1 0-4 2 2 0 1 1 0 4",
        16,
    ));
    let name = Label::new(Some("Moonrise"));
    footer.add(&name);
    let edit=control(&home,"Customize new tab","M4 7h3 M11 7h9 M4 17h9 M17 17h3 M11 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0 M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",19);
    edit.connect_clicked(clone!(@weak b,@weak wrapper=>move |_|customize(&b,&wrapper)));
    footer.pack_end(&edit, false, false, 0);
    home.pack_end(&footer, false, false, 0);
    home.connect_size_allocate(clone!(@weak content,@weak field=>move |_,alloc|{
        let (margin,target)=layout(alloc.width());
        let compact=alloc.height()<575;
        // GTK ignores resize requests during allocation. Schedule them after the frame.
        if content.margin_start()!=margin || field.width_request()!=target || content.style_context().has_class("small")!=compact {
            glib::idle_add_local_once(clone!(@weak content,@weak field =>move ||{
                content.set_margin_start(margin);
                field.set_width_request(target);
                if compact{content.style_context().add_class("small");}else{content.style_context().remove_class("small");}
            }));
        }
    }));
    home
}

fn layout(width: i32) -> (i32, i32) {
    let margin = (width / 11).clamp(20, 170).min(((width - 445) / 2).max(0));
    (margin, (width * 46 / 100).clamp(420, 650))
}

#[test]
fn search_keeps_a_gutter_and_clears_the_moon() {
    for width in [640, 720, 820, 1024, 1240, 1600, 1920, 2560] {
        let (left, search) = layout(width);
        assert!(left >= 20 && left + search < width - 20);
        if width >= 820 {
            assert!(left + search <= width * 61 / 100);
        }
    }
}

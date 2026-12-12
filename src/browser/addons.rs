use super::*;
use crate::extensions::Extension;
use javascriptcore::ValueExt;
use webkit2gtk::LoadEvent;

impl Browser {
    pub(super) fn extensions_menu(self: &Rc<Self>) {
        let names = match Extension::popup_names(&self.profile) {
            Ok(names) if names.is_empty() => return self.act("extensions"),
            Ok(names) => names,
            Err(error) => return self.notify(&error.to_string()),
        };
        let pop = self.popup(&self.location.extensions);
        pop.set_widget_name("extension-menu");
        let area = gtk::Box::new(Vertical, 6);
        area.set_margin(8);
        area.set_width_request(275);
        let title = ui::label("Extensions", "heading");
        title.set_margin(10);
        area.add(&title);
        let list = gtk::Box::new(Vertical, 1);
        for name in names {
            let show = Button::new();
            ui::accessible_name(&show, &format!("Open {name} popup"));
            let row = gtk::Box::new(Horizontal, 12);
            row.add(&ui::symbol("extensions", 18));
            let label = ui::label(&name, "body");
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(24);
            row.pack_start(&label, true, true, 0);
            row.add(&ui::symbol("right", 16));
            show.add(&row);
            show.connect_clicked(clone!(@weak self as b, @weak pop, @weak area => move |_| {
                let view = match Extension::popup_view(&b.profile, &name) {
                    Ok(view) => view,
                    Err(error) => {
                        pop.popdown();
                        return b.notify(&error.to_string());
                    }
                };
                ui::clear(&area);
                let heading = gtk::Box::new(Horizontal, 9);
                heading.set_margin_start(10);
                heading.add(&ui::symbol("extensions", 17));
                let title = ui::label(&name, "heading");
                title.set_max_width_chars(25);
                title.set_ellipsize(gtk::pango::EllipsizeMode::End);
                heading.pack_start(&title, true, true, 0);
                let close = ui::icon("close", 16, "Close extension popup", "");
                close.connect_clicked(clone!(@weak pop => move |_| pop.popdown()));
                heading.add(&close);
                area.add(&heading);
                area.add(&gtk::Separator::new(Horizontal));
                let max_height = (b.window.allocated_height() - 205).clamp(170, 480);
                view.set_size_request(356, 120);
                view.connect_load_changed(move |view, event| {
                    if event != LoadEvent::Finished {
                        return;
                    }
                    view.evaluate_javascript(
                        "Math.ceil(document.body.getBoundingClientRect().height + 32)",
                        Some("bomby.popup-size"),
                        None,
                        gio::Cancellable::NONE,
                        clone!(@weak view => move |result| {
                            if let Ok(value) = result {
                                view.set_height_request(value.to_int32().clamp(96, max_height));
                            }
                        }),
                    );
                });
                view.connect_close(clone!(@weak pop => move |_| pop.popdown()));
                area.pack_start(&view, true, true, 0);
                area.show_all();
                view.grab_focus();
            }));
            list.add(&show);
        }
        let scroll = ui::scroll(&list);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height((self.window.allocated_height() - 246).clamp(100, 385));
        area.add(&scroll);
        area.add(&gtk::Separator::new(Horizontal));
        let manage = Button::with_label("Manage extensions");
        manage.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
            pop.popdown();
            b.act("extensions");
        }));
        area.add(&manage);
        pop.add(&area);
        ui::release_on_hide(&pop);
        pop.show_all();
        pop.popup();
    }
}

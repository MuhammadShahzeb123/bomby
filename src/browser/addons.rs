use super::*;
use crate::extensions::{Action, Extension};
use javascriptcore::ValueExt;
use webkit2gtk::LoadEvent;

fn glyph(action: &Action) -> gtk::Widget {
    if let Some(icon) = &action.image {
        return gtk::Image::from_pixbuf(Some(icon)).upcast();
    }
    let letter = action
        .name
        .chars()
        .find(|c| c.is_alphanumeric())
        .and_then(|c| c.to_uppercase().next())
        .unwrap_or('•');
    let label = ui::label(&letter.to_string(), "extension-initial");
    label.set_xalign(0.5);
    label.set_halign(gtk::Align::Center);
    label.set_valign(gtk::Align::Center);
    label.upcast()
}

impl Browser {
    pub(super) fn fit_extension_buttons(&self) {
        let pins = &self.location.pins;
        let width = self.window.allocated_width();
        let limit = ((width - 662) / 35).clamp(0, 8) as usize;
        let children = pins.children();
        pins.set_visible(limit > 0 && !children.is_empty());
        for (i, button) in children.into_iter().enumerate() {
            button.set_visible(i < limit);
        }
    }

    pub(super) fn extension_buttons(self: &Rc<Self>) {
        let pins = &self.location.pins;
        ui::clear(pins);
        pins.hide();
        if self.profile.private() || !self.profile.db.flag("extension_button", true) {
            return;
        }
        let actions = match Action::list(&self.profile, true) {
            Ok(actions) => actions,
            Err(error) => return self.notify(&error.to_string()),
        };
        for action in actions {
            let button = Button::new();
            button.style_context().add_class("icon");
            button.set_focus_on_click(false);
            button.add(&glyph(&action));
            let name = action.name;
            button.set_tooltip_text(Some(&name));
            ui::accessible_name(&button, &format!("Pinned extension · {name}"));
            button.connect_clicked(clone!(@weak self as b => move |anchor| {
                let view = match Extension::popup_view(&b.profile, &name) {
                    Ok(view) => view,
                    Err(error) => return b.notify(&error.to_string()),
                };
                let (pop,area) = b.extension_popup(anchor);
                b.show_action(&pop, &area, &name, &view);
                pop.show_all();
                pop.popup();
                view.grab_focus();
            }));
            button.show_all();
            pins.add(&button);
        }
        self.fit_extension_buttons();
    }

    fn extension_popup(&self, anchor: &Button) -> (gtk::Popover, gtk::Box) {
        let pop = self.popup(anchor);
        pop.set_widget_name("extension-menu");
        let area = gtk::Box::new(Vertical, 6);
        area.set_margin(8);
        area.set_width_request(275);
        pop.add(&area);
        ui::release_on_hide(&pop);
        (pop, area)
    }

    pub(super) fn extensions_menu(self: &Rc<Self>) {
        let actions = match Action::list(&self.profile, false) {
            Ok(actions) if actions.is_empty() => return self.act("extensions"),
            Ok(actions) => actions,
            Err(error) => return self.notify(&error.to_string()),
        };
        let (pop, area) = self.extension_popup(&self.location.extensions);
        let title = ui::label("Extensions", "heading");
        title.set_margin(10);
        area.add(&title);
        let list = gtk::Box::new(Vertical, 1);
        for action in actions {
            let line = gtk::Box::new(Horizontal, 4);
            let show = Button::new();
            let row = gtk::Box::new(Horizontal, 12);
            row.add(&glyph(&action));
            let name = action.name;
            ui::accessible_name(&show, &format!("Open {name} popup"));
            let label = ui::label(&name, "body");
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(24);
            row.pack_start(&label, true, true, 0);
            show.add(&row);
            show.connect_clicked(
                clone!(@weak self as b, @weak pop, @weak area, @strong name => move |_| {
                    match Extension::popup_view(&b.profile, &name) {
                        Ok(view) => b.show_action(&pop, &area, &name, &view),
                        Err(error) => {
                            pop.popdown();
                            b.notify(&error.to_string());
                        }
                    }
                }),
            );
            line.pack_start(&show, true, true, 0);
            let tip = if action.pinned {
                format!("Unpin {name} from toolbar")
            } else {
                format!("Pin {name} to toolbar")
            };
            let pin = ui::icon("pin", 17, &tip, "");
            ui::class(&pin, "selected", action.pinned);
            pin.connect_clicked(clone!(@weak self as b, @weak pop => move |_| {
                pop.popdown();
                match Action::pin(&b.profile.db, &name, !action.pinned) {
                    Ok(()) => b.changed("extension_pins"),
                    Err(error) => b.notify(&error.to_string()),
                }
            }));
            line.add(&pin);
            list.add(&line);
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
        pop.show_all();
        pop.popup();
    }

    fn show_action(&self, pop: &gtk::Popover, area: &gtk::Box, name: &str, view: &WebView) {
        ui::clear(area);
        let heading = gtk::Box::new(Horizontal, 9);
        heading.set_margin_start(10);
        heading.add(&ui::symbol("extensions", 17));
        let title = ui::label(name, "heading");
        title.set_max_width_chars(25);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        heading.pack_start(&title, true, true, 0);
        let close = ui::icon("close", 16, "Close extension popup", "");
        close.connect_clicked(clone!(@weak pop => move |_| pop.popdown()));
        heading.add(&close);
        area.add(&heading);
        area.add(&gtk::Separator::new(Horizontal));
        let max_height = (self.window.allocated_height() - 205).clamp(170, 480);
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
        area.pack_start(view, true, true, 0);
        area.show_all();
        view.grab_focus();
    }
}

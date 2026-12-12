use super::*;
use crate::shortcuts::{self as links, Shortcut, MAX};
use gtk::ResponseType::{Accept, Cancel};

fn edit(b: &Rc<Browser>, before: &[Shortcut], index: Option<usize>) -> bool {
    let old = index.and_then(|i| before.get(i));
    let dlg = dialogs::dialog(
        b,
        if old.is_some() {
            "Edit shortcut"
        } else {
            "Add shortcut"
        },
        &[("Cancel", Cancel), ("Save", Accept)],
    );
    dlg.set_default_response(Accept);
    dlg.set_default_size(448, -1);
    let area = dlg.content_area();
    let name = field(&area, "Shortcut name", old.map_or("", |s| &s.name));
    name.set_max_length(80);
    name.set_placeholder_text(Some("Use website name"));
    let address = field(&area, "Web address", old.map_or("", |s| &s.url));
    address.set_input_purpose(gtk::InputPurpose::Url);
    address.set_placeholder_text(Some("https://example.org/"));
    let error = ui::wrap("", "muted");
    error.set_no_show_all(true);
    area.add(&error);
    dlg.show_all();
    name.grab_focus();
    name.select_region(0, -1);
    let saved = loop {
        if dlg.run() != Accept {
            break false;
        }
        let result = Shortcut::new(&name.text(), &address.text()).and_then(|item| {
            let mut list = before.to_owned();
            if let Some(i) = index {
                list[i] = item;
            } else {
                list.push(item);
            }
            links::save(&b.profile.db, before, &list, index.is_none())
        });
        match result {
            Ok(()) => break true,
            Err(e) => {
                error.set_text(&e.to_string());
                error.show();
            }
        }
    };
    dlg.close();
    if saved {
        b.changed("shortcuts");
    }
    saved
}

pub(crate) fn add(b: &Rc<Browser>) -> bool {
    if b.profile.private() {
        return false;
    }
    let current = links::read(&b.profile.db);
    if current.len() >= MAX {
        b.show_page("bomby://settings/shortcuts");
        return false;
    }
    edit(b, &current, None)
}

fn list(b: &Rc<Browser>, area: &gtk::Box, add: &Button) {
    ui::clear(area);
    let before = Rc::new(links::read(&b.profile.db));
    add.set_sensitive(before.len() < MAX);
    if before.is_empty() {
        area.add(&message("Add a website to open it from a new tab."));
    }
    for (index, item) in before.iter().enumerate() {
        let actions = gtk::Box::new(Horizontal, 4);
        for (glyph, action, to) in [
            ("up", "Move up", index.checked_sub(1)),
            (
                "chevron",
                "Move down",
                (index + 1 < before.len()).then_some(index + 1),
            ),
        ] {
            let arrow = ui::icon(glyph, 16, action, "");
            ui::accessible_name(&arrow, &format!("{action} · {}", item.name));
            arrow.set_sensitive(to.is_some());
            actions.add(&arrow);
            if let Some(to) = to {
                arrow.connect_clicked(clone!(@weak b,@weak area,@weak add,@strong before=>move |_| {
                    let mut next=before.as_ref().clone();
                    next.swap(index,to);
                    if let Err(e)=links::save(&b.profile.db,&before,&next,false){return b.notify(&e.to_string());}
                    b.changed("shortcuts");
                    list(&b,&area,&add);
                }));
            }
        }
        let change = ui::icon("edit", 17, "Edit shortcut", "");
        ui::accessible_name(&change, &format!("Edit shortcut · {}", item.name));
        change.connect_clicked(
            clone!(@weak b,@weak area,@weak add,@strong before=>move |_| {
                if edit(&b,&before,Some(index)) {list(&b,&area,&add);}
            }),
        );
        actions.add(&change);
        let remove = ui::icon("trash", 17, "Remove shortcut", "");
        ui::accessible_name(&remove, &format!("Remove shortcut · {}", item.name));
        remove.connect_clicked(clone!(@weak b,@weak area,@weak add,@strong before=>move |_| {
            if !dialogs::confirm(&b,"Remove shortcut","Remove",&format!("Remove {} from new tabs?",before[index].name)){return;}
            let mut next=before.as_ref().clone();
            next.remove(index);
            if let Err(e)=links::save(&b.profile.db,&before,&next,false){return b.notify(&e.to_string());}
            b.changed("shortcuts");
            list(&b,&area,&add);
        }));
        actions.add(&remove);
        row(area, &item.name, &item.host(), &actions);
    }
    area.show_all();
}

pub(super) fn render(b: &Rc<Browser>, pane: &gtk::Box) {
    if b.profile.private() {
        group(pane).add(&message("Custom shortcuts are hidden in private windows."));
        return;
    }
    let controls = group(pane);
    let create = button(
        &controls,
        "My shortcuts",
        "Adding a website shows your own shortcuts on new tabs. You can save up to ten.",
        "Add shortcut",
    );
    create.style_context().add_class("primary");
    let preview = button(
        &controls,
        "Preview new tab",
        "Choose between your shortcuts and browser tools in Appearance.",
        "Preview",
    );
    preview.connect_clicked(clone!(@weak b=>move |_|b.new_tab(None)));
    let area = group(pane);
    create.connect_clicked(clone!(@weak b,@weak area=>move |button| {
        if add(&b){list(&b,&area,button);}
    }));
    list(b, &area, &create);
}

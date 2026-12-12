use glib::clone;
use gtk::prelude::*;
use webkit2gtk::{Download, DownloadExt, WebContext};

pub fn started(_: &WebContext, d: &Download) {
    d.connect_decide_destination(|download,suggested|{
        let parent=download.web_view().and_then(|w|w.toplevel()).and_then(|w|w.downcast::<gtk::Window>().ok());
        let dialog=gtk::FileChooserDialog::with_buttons(Some("Save download"),parent.as_ref(),gtk::FileChooserAction::Save,
            &[("Cancel",gtk::ResponseType::Cancel),("Save",gtk::ResponseType::Accept)]);
        let filename=std::path::Path::new(suggested).file_name().and_then(|s|s.to_str()).filter(|s|!s.starts_with('.')).unwrap_or("download");
        dialog.set_current_name(filename);
        dialog.set_local_only(true);
        dialog.set_do_overwrite_confirmation(true);
        if let Some(dir)=glib::user_special_dir(glib::UserDirectory::Downloads){dialog.set_current_folder(dir);}
        let uri=if dialog.run()==gtk::ResponseType::Accept {dialog.uri()}else{None};
        dialog.close();
        if let Some(uri)=uri{
            download.set_allow_overwrite(true);
            download.set_destination(&uri);
            let progress=gtk::Dialog::with_buttons(Some("Downloading"),parent.as_ref(),gtk::DialogFlags::DESTROY_WITH_PARENT,&[("Cancel",gtk::ResponseType::Cancel)]);
            let bar=gtk::ProgressBar::new();
            bar.set_size_request(340,24);
            bar.set_margin(18);
            bar.set_show_text(true);
            progress.content_area().add(&bar);
            progress.connect_response(clone!(@weak download =>move|dialog,_|{dialog.hide();download.cancel();}));
            download.connect_estimated_progress_notify(move|d|bar.set_fraction(d.estimated_progress()));
            download.connect_failed(clone!(@weak progress => move|_,error|{
                if progress.is_visible(){
                    let msg=gtk::MessageDialog::new(Some(&progress),gtk::DialogFlags::MODAL,gtk::MessageType::Error,gtk::ButtonsType::Close,&error.to_string());
                    msg.run();
                    msg.close();
                }
            }));
            download.connect_finished(clone!(@weak progress =>move|_|progress.close()));
            progress.show_all();
        }else{download.cancel();}
        true
    });
}

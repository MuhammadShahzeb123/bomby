mod browser;
mod chrome;
mod data;
mod dialogs;
mod downloads;
mod extensions;
mod files;
mod glass;
mod home;
mod profile;
mod vault;

use gtk::prelude::*;
use std::time::Instant;

fn main() -> glib::ExitCode {
    let start = Instant::now();
    if std::env::args().skip(1).any(|s| s == "--help" || s == "-h") {
        println!("bomby [--profile NAME] [--private] [--timing] [URL ...]");
        return glib::ExitCode::SUCCESS;
    }
    if std::env::args()
        .skip(1)
        .all(|s| matches!(s.as_str(), "--timing" | "--private"))
    {
        glass::prepare();
    }
    let app = gtk::Application::new(
        Some("io.github.bomby.Browser"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    app.connect_startup(|_| {
        glib::set_application_name("Bomby");
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(true);
        }
        let css = gtk::CssProvider::new();
        css.load_from_data(include_bytes!("style.css"))
            .expect("Browser stylesheet");
        gtk::StyleContext::add_provider_for_screen(
            &gtk::gdk::Screen::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
    app.connect_command_line(move |app, cmd| {
        let mut args = cmd
            .arguments()
            .into_iter()
            .skip(1)
            .map(|s| s.to_string_lossy().to_string());
        let mut name = "Default".to_owned();
        let mut private = false;
        let mut timing = false;
        let mut urls = vec![];
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--private" => private = true,
                "--timing" => timing = true,
                "--profile" => name = args.next().unwrap_or_default(),
                _ if arg.starts_with('-') => {
                    eprintln!("Unknown option: {arg}");
                    return 2;
                }
                _ => match data::resolve(&arg, "Google") {
                    Ok(url) => urls.push(url),
                    Err(e) => {
                        eprintln!("{e}");
                        return 2;
                    }
                },
            }
        }
        match profile::Profile::open(&name, private) {
            Ok(profile) => {
                browser::Browser::open(app, profile, urls, timing.then_some(start));
                0
            }
            Err(e) => {
                eprintln!("Cannot open profile: {e}");
                1
            }
        }
    });
    app.run()
}

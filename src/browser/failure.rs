//! Render failures as native controls outside the page's origin. Never put
//! error strings into HTML, change TLS policy, or retry a request automatically.
use super::*;

pub(super) enum Problem {
    Certificate,
    Network(String),
    WebProcess,
    Sandbox,
}

impl Problem {
    fn title(&self) -> &'static str {
        match self {
            Self::Certificate => "Connection blocked",
            Self::Network(_) => "Site unreachable",
            Self::WebProcess => "Page stopped",
            Self::Sandbox => "Sandbox unavailable",
        }
    }

    fn details(&self) -> (&'static str, &'static str) {
        match self {
            Self::Certificate => (
                "This connection isn’t private",
                "Bomby couldn’t verify the site’s certificate. Check the address and your computer’s date and time before trying again.",
            ),
            Self::Network(_) => (
                "This site can’t be reached",
                "Check the address and your internet connection. If other sites work, this one may be temporarily unavailable.",
            ),
            Self::WebProcess => (
                "This page stopped responding",
                "The web process closed unexpectedly. Reload the page to try again.",
            ),
            Self::Sandbox => ("Bomby couldn’t start a secure web process", crate::sandbox::HELP),
        }
    }
}

impl Browser {
    pub(super) fn fail(self: &Rc<Self>, tab: &Rc<Tab>, web: &WebView, uri: &str, problem: Problem) {
        if tab.web().as_ref() != Some(web) || tab.failed.replace(true) {
            return;
        }
        let url = data::web_url(uri);
        // Detach only after WebKit has returned from its signal. A new load
        // or a navigation away during this turn cancels the error screen.
        glib::idle_add_local_once(clone!(@weak self as b, @weak tab, @weak web => move || {
            if tab.web().as_ref() != Some(&web) || !tab.failed.get() {
                return;
            }
            if b.is_active(&tab) && b.fullscreen.get() {
                b.exit_fullscreen();
            }
            let target = url.as_ref().map(|u| u.as_str()).unwrap_or_default();
            tab.trail.before_failure(&web, target);
            b.show_problem(&tab, url, problem);
        }));
    }

    pub(super) fn show_problem(&self, tab: &Rc<Tab>, url: Option<url::Url>, problem: Problem) {
        tab.reset();
        tab.failed.set(true);
        tab.retry.replace(url.as_ref().map(ToString::to_string));
        tab.set_title(problem.title());
        tab.icon("warning");
        let page = gtk::Box::new(Vertical, 0);
        page.set_widget_name("local-page");
        let panel = gtk::Box::new(Vertical, 14);
        panel.set_halign(gtk::Align::Center);
        panel.set_valign(gtk::Align::Center);
        panel.set_margin(28);
        panel.set_widget_name("connection-error");
        let glyph = ui::symbol(
            if matches!(problem, Problem::Certificate) {
                "shield"
            } else {
                "warning"
            },
            38,
        );
        glyph.set_halign(gtk::Align::Start);
        panel.add(&glyph);
        let (title, about) = problem.details();
        panel.add(&ui::wrap(title, "section-heading"));
        if let Some(url) = url {
            panel.add(&ui::wrap(
                &url.origin().ascii_serialization(),
                "setting-label",
            ));
        }
        panel.add(&ui::wrap(about, "body"));
        if let Problem::Network(detail) = &problem {
            panel.add(&ui::wrap(detail, "muted"));
        }
        let actions = gtk::Box::new(Horizontal, 10);
        actions.set_margin_top(7);
        let back = tab.trail.available(false);
        let leave = Button::with_label(if back { "Go back" } else { "Home" });
        leave.set_action_name(Some(if back { "win.back" } else { "win.home" }));
        leave.style_context().add_class("action");
        actions.add(&leave);
        if tab.retry.borrow().is_some() && !matches!(problem, Problem::Sandbox) {
            let retry = Button::with_label("Try again");
            retry.set_action_name(Some("win.reload"));
            retry.style_context().add_class("primary");
            actions.add(&retry);
        }
        panel.add(&actions);
        page.pack_start(&panel, true, true, 0);
        tab.body.pack_start(&ui::scroll(&page), true, true, 0);
        tab.body.show_all();
        if self.is_active(tab) {
            self.refresh();
        }
    }
}

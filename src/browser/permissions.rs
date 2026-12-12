//! Native, per-request consent. Never turn a user's click into a stored grant
//! or reuse it after a navigation. A missing or ambiguous origin fails closed.
use super::*;
use crate::permission::{self, Permission, Permission::*};
use glib::translate::ToGlibPtr;
use webkit2gtk::{
    GeolocationPermissionRequest, LoadEvent, MediaCaptureState, NotificationExt,
    NotificationPermissionRequest, PermissionRequest, PermissionRequestExt,
    UserMediaPermissionRequest, UserMediaPermissionRequestExt, WebsiteDataAccessPermissionRequest,
    WebsiteDataAccessPermissionRequestExt,
};

fn trusted(url: &url::Url, verified: bool) -> bool {
    match url.scheme() {
        "https" => verified,
        // A loopback server is a secure context in WebKit. Match only a
        // literal loopback address, not names that resemble one.
        "http" => matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")),
        _ => false,
    }
}

fn origin(web: &WebView) -> Option<String> {
    let url = data::web_url(&web.uri()?)?;
    let verified = web.tls_info().is_some_and(|(_, flags)| flags.is_empty());
    trusted(&url, verified).then(|| url.origin().ascii_serialization())
}

fn embedded_prompt(origin: &str, current: &str, requester: &str) -> Option<String> {
    let url = data::web_url(origin)?;
    let host = url.host_str()?;
    let domain = |s: &str| {
        !s.is_empty()
            && s.len() <= 253
            && s.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
    };
    (url.scheme()=="https" && domain(current) && domain(requester)
        && requester!=current && (host==current || host.ends_with(&format!(".{current}"))))
        .then(|| format!("Allow embedded content from {requester} to use its own cookies here? This can enable sign-in and let {requester} recognize you on this site."))
}

fn describe(request: &PermissionRequest, site: &str) -> Option<(Vec<Permission>, String)> {
    if let Some(data) = request.downcast_ref::<WebsiteDataAccessPermissionRequest>() {
        return Some((
            vec![Embedded],
            embedded_prompt(site, &data.current_domain()?, &data.requesting_domain()?)?,
        ));
    }
    // This WebKit API only identifies the top-level site for these requests.
    // Avoid claiming that it is necessarily the frame asking for permission.
    let (kinds, action) = if request.is::<GeolocationPermissionRequest>() {
        (vec![Location], "use your location")
    } else if request.is::<NotificationPermissionRequest>() {
        (vec![Notifications], "show notifications in Bomby")
    } else if let Some(media) = request.downcast_ref::<UserMediaPermissionRequest>() {
        // SAFETY: media is the checked WebKit request and is borrowed for
        // this call. The display flag exists in WebKitGTK 2.34 and later.
        let screen = unsafe {
            webkit2gtk::ffi::webkit_user_media_permission_is_for_display_device(
                media.to_glib_none().0,
            )
        };
        if screen != 0 {
            return None;
        }
        match (media.is_for_video_device(), media.is_for_audio_device()) {
            (true, true) => (vec![Camera, Microphone], "use your camera and microphone"),
            (true, false) => (vec![Camera], "use your camera"),
            (false, true) => (vec![Microphone], "use your microphone"),
            _ => return None,
        }
    } else {
        return None;
    };
    Some((
        kinds,
        format!("Allow this page or its embedded content to {action}?"),
    ))
}

#[derive(Default)]
struct Gate {
    committed: RefCell<Option<String>>,
    prompt: glib::WeakRef<gtk::Popover>,
}

impl Gate {
    fn dismiss(&self) {
        if let Some(prompt) = self.prompt.upgrade() {
            prompt.hide();
        }
        self.prompt.set(None);
    }

    fn eligible(&self, b: &Browser, web: &WebView) -> Option<String> {
        if b.profile.private()
            || !b.window.is_active()
            || b.fullscreen.get()
            || !web.is_mapped()
            || b.current().as_ref() != Some(web)
        {
            return None;
        }
        let site = origin(web)?;
        (self.committed.borrow().as_ref() == Some(&site)).then_some(site)
    }

    fn present(
        self: &Rc<Self>,
        b: &Rc<Browser>,
        web: &WebView,
        request: &PermissionRequest,
    ) -> Option<()> {
        let site = self.eligible(b, web)?;
        let (kinds, detail) = describe(request, &site)?;
        if self.prompt.upgrade().is_some_and(|p| p.is_visible())
            || !kinds.iter().all(|kind| kind.can_ask(&b.profile.db, &site))
        {
            return None;
        }
        let panel = b.popup(&b.location.site);
        panel.set_widget_name("permission");
        self.prompt.set(Some(&panel));
        let content = gtk::Box::new(Vertical, 12);
        content.set_margin(18);
        let head = gtk::Box::new(Horizontal, 10);
        head.add(&ui::symbol("shield", 19));
        let name = ui::wrap(&site, "heading");
        name.set_max_width_chars(38);
        head.pack_start(&name, true, true, 0);
        content.add(&head);
        let text = ui::wrap(&detail, "body");
        text.set_max_width_chars(44);
        content.add(&text);
        let row = gtk::Box::new(Horizontal, 8);
        let block = Button::with_label("Always block");
        let later = Button::with_label("Not now");
        let allow = Button::with_label("Allow");
        allow.style_context().add_class("suggested-action");
        row.add(&block);
        row.pack_end(&allow, false, false, 0);
        row.pack_end(&later, false, false, 0);
        content.add(&row);
        panel.add(&content);

        // A delayed positive action prevents a click intended for the page
        // from immediately granting the permission. Dismissal always denies.
        allow.set_sensitive(false);
        glib::timeout_add_local_once(
            std::time::Duration::from_millis(650),
            clone!(@weak allow => move || allow.set_sensitive(true)),
        );
        let pending = Rc::new(RefCell::new(Some(request.clone())));
        panel.connect_hide(clone!(@strong pending => move |_| {
            if let Some(request) = pending.take() {request.deny();}
        }));
        later.connect_clicked(clone!(@weak panel => move |_| panel.hide()));
        block.connect_clicked(
            clone!(@weak panel, @weak b, @strong kinds, @strong site => move |_| {
                panel.hide();
                if let Err(e) = permission::block(&b.profile.db, &site, &kinds) {
                    b.notify(&e.to_string());
                } else {
                    b.notify("Blocked for this site. You can reset this in Site permissions.");
                }
            }),
        );
        allow.connect_clicked(
            clone!(@weak self as gate, @weak panel, @weak b, @weak web => move |button| {
                let accepted = button.is_sensitive() && panel.is_mapped()
                    && gate.prompt.upgrade().as_ref() == Some(&panel)
                    && gate.eligible(&b,&web).as_ref() == Some(&site)
                    && kinds.iter().all(|kind| kind.can_ask(&b.profile.db, &site));
                if accepted {
                    let request = pending.take();
                    panel.hide();
                    if let Some(request) = request {request.allow();}
                } else {
                    panel.hide();
                }
            }),
        );
        ui::release_on_hide(&panel);
        panel.show_all();
        panel.popup();
        later.grab_focus();
        Some(())
    }
}

impl Browser {
    pub(super) fn permissions(self: &Rc<Self>, web: &WebView) {
        let gate = Rc::new(Gate::default());
        web.connect_load_changed(clone!(@strong gate => move |w, event| match event {
            LoadEvent::Started => {
                gate.committed.take();
                gate.dismiss();
            }
            LoadEvent::Committed => {gate.committed.replace(origin(w));}
            _ => (),
        }));
        web.connect_unmap(clone!(@strong gate => move |_| gate.dismiss()));
        web.connect_destroy(clone!(@strong gate => move |_| gate.dismiss()));
        web.connect_permission_request(
            clone!(@weak self as b => @default-return false, move |w, request| {
                if gate.present(&b,w,request).is_none() {
                    request.deny();
                }
                true
            }),
        );

        // Keep site messages in this browser window. No lock-screen text,
        // native desktop actions, or push service survives closing a profile.
        web.connect_show_notification(clone!(@weak self as b => @default-return true, move |w,n| {
            if let Some(site) = origin(w).filter(|site| !b.profile.private()
                && Notifications.can_ask(&b.profile.db,site)) {
                let title = crate::files::clean(&n.title().unwrap_or_default(),80);
                let body = crate::files::clean(&n.body().unwrap_or_default(),140);
                b.notify(&format!("{site}  ·  {title}\n{body}"));
            }
            n.close();
            true
        }));
        web.connect_camera_capture_state_notify(
            clone!(@weak self as b => move |_| b.capture_status()),
        );
        web.connect_microphone_capture_state_notify(
            clone!(@weak self as b => move |_| b.capture_status()),
        );
    }

    pub(super) fn capture_status(&self) {
        let mut camera = false;
        let mut microphone = false;
        for web in self.tabs.borrow().iter().filter_map(|tab| tab.web()) {
            camera |= web.camera_capture_state() != MediaCaptureState::None;
            microphone |= web.microphone_capture_state() != MediaCaptureState::None;
        }
        let button = &self.location.capture;
        match (camera, microphone) {
            (true, true) => button.set_label("Stop camera and mic"),
            (true, false) => button.set_label("Stop camera"),
            (false, true) => button.set_label("Stop mic"),
            _ => return button.hide(),
        }
        if self.fullscreen.get() {
            self.exit_fullscreen();
        }
        button.show();
    }

    pub(super) fn stop_capture(&self) {
        let tabs = self.tabs.borrow().clone();
        for web in tabs.iter().filter_map(|tab| tab.web()) {
            if web.camera_capture_state() != MediaCaptureState::None {
                web.set_camera_capture_state(MediaCaptureState::None);
            }
            if web.microphone_capture_state() != MediaCaptureState::None {
                web.set_microphone_capture_state(MediaCaptureState::None);
            }
        }
        self.capture_status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_context_is_bound_to_verified_origins() {
        for (site, tls, expected) in [
            ("https://example.org", true, true),
            ("https://example.org", false, false),
            ("http://example.org", true, false),
            ("http://127.0.0.1:8000", false, true),
            ("http://localhost.example", false, false),
            ("http://[::1]:8080", false, true),
        ] {
            assert_eq!(trusted(&url::Url::parse(site).unwrap(), tls), expected);
        }
    }

    #[test]
    fn identify_both_domains_before_asking_for_embedded_storage() {
        let site = "https://login.example.org";
        assert!(embedded_prompt(site, "example.org", "sso.example.net").is_some());
        assert!(
            embedded_prompt("https://notexample.org", "example.org", "sso.example.net").is_none()
        );
        for requester in [
            "bad.example/auth",
            "example.org",
            "",
            "<b>source</b>",
            "one\ntwo.example",
            "a..b",
        ] {
            assert!(embedded_prompt(site, "example.org", requester).is_none());
        }
    }
}

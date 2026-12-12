use super::{failure::Problem, *};
use webkit2gtk::{
    LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType, NetworkError,
    PolicyDecisionExt, PolicyError, ResponsePolicyDecision, ResponsePolicyDecisionExt,
    URIRequestExt,
};

pub(super) fn title(web: &WebView) -> String {
    web.title()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| web.uri())
        .unwrap_or_else(|| "New tab".into())
        .into()
}

fn audio(tab: &Tab, web: &WebView) {
    let muted = web.is_muted();
    tab.sound
        .set_visible((web.is_playing_audio() || muted) && !tab.pinned.get());
    ui::set_symbol(&tab.sound, if muted { "muted" } else { "sound" }, 16);
    tab.sound
        .set_tooltip_text(Some(if muted { "Unmute tab" } else { "Mute tab" }));
}

fn history_enabled(b: &Browser, tab: &Tab, web: &WebView) -> bool {
    !b.profile.private()
        && !tab.failed.get()
        && !web.is_loading()
        && b.profile.db.flag("history", true)
}

impl Browser {
    pub(super) fn attach(self: &Rc<Self>, tab: &Rc<Tab>, uri: &str) -> Option<WebView> {
        let Some(engine) = self.profile.engine() else {
            self.show_problem(tab, data::web_url(uri), Problem::Sandbox);
            return None;
        };
        Some(self.mount(tab, engine, None))
    }

    fn mount(
        self: &Rc<Self>,
        tab: &Rc<Tab>,
        engine: &crate::profile::Engine,
        related: Option<&WebView>,
    ) -> WebView {
        tab.reset();
        tab.icon("globe");
        let builder = WebView::builder()
            .settings(&engine.settings)
            .user_content_manager(&engine.content);
        let web = if let Some(parent) = related {
            builder.related_view(parent)
        } else {
            builder.web_context(&engine.context)
        }
        .build();
        web.set_zoom_level(self.profile.zoom());
        self.permissions(&web);
        web.connect_enter_fullscreen(
            clone!(@weak self as b, @weak tab => @default-return true, move |w| {
                if !b.is_active(&tab) || tab.web().as_ref() != Some(w)
                    || !b.window.is_active() || b.location.capture.is_visible() {
                    return true;
                }
                b.site_fullscreen.set(true);
                false
            }),
        );
        web.connect_leave_fullscreen(
            clone!(@weak self as b, @weak tab => @default-return false, move |_| {
                if b.is_active(&tab) {
                    b.site_fullscreen.set(false);
                }
                false
            }),
        );
        let accumulated = Cell::new(0.0);
        web.connect_scroll_event(
            clone!(@weak self as b, @weak tab => @default-return glib::Propagation::Proceed, move |_, event| {
                use gtk::gdk::{ModifierType, ScrollDirection};
                if !event.state().contains(ModifierType::CONTROL_MASK) || !b.is_active(&tab) {
                    accumulated.set(0.0);
                    return glib::Propagation::Proceed;
                }
                let step = match event.direction() {
                    ScrollDirection::Up => -1.0,
                    ScrollDirection::Down => 1.0,
                    ScrollDirection::Smooth if event.is_stop() => {
                        accumulated.set(0.0);
                        return glib::Propagation::Stop;
                    }
                    ScrollDirection::Smooth => event.delta().1 + accumulated.get(),
                    _ => return glib::Propagation::Proceed,
                };
                if step.abs() >= 1.0 {
                    accumulated.set(0.0);
                    b.act(if step > 0.0 { "zoom-out" } else { "zoom-in" });
                } else {
                    accumulated.set(step);
                }
                glib::Propagation::Stop
            }),
        );
        tab.content.replace(Some(web.clone()));
        web.connect_event(clone!(@weak self as b, @weak tab => @default-return glib::Propagation::Proceed, move |_, event| {
            tab.activity.observe(&b, event);
            glib::Propagation::Proceed
        }));
        navigation::Trail::watch(tab, &web);
        tab.body.pack_start(&web, true, true, 0);
        web.connect_title_notify(clone!(@weak self as b, @weak tab => move |w| {
            if tab.web().as_ref() != Some(w) {
                return;
            }
            tab.set_title(&title(w));
            if history_enabled(&b, &tab, w) {
                if let Some(url) = w.uri() {
                    if let Err(e) = b.profile.db.0.execute(
                        "UPDATE pages SET title=? WHERE list='History' AND url=?",
                        [title(w), url.to_string()],
                    ) {
                        b.notify(&e.to_string());
                    }
                }
            }
            if b.is_active(&tab) {
                b.refresh();
            }
        }));
        web.connect_uri_notify(clone!(@weak self as b, @weak tab => move |w| {
            if b.is_active(&tab) && tab.web().as_ref() == Some(w) {
                b.refresh();
            }
        }));
        web.connect_favicon_notify(clone!(@weak tab => move |w| {
            if tab.web().as_ref() != Some(w) {
                return;
            }
            if let Some(surface) = w
                .favicon()
                .and_then(|s| gtk::cairo::ImageSurface::try_from(s).ok())
            {
                let (width, height) = (surface.width(), surface.height());
                if (1..=1024).contains(&width) && (1..=1024).contains(&height) {
                    if let Some(pix) =
                        gtk::gdk::pixbuf_get_from_surface(&surface, 0, 0, width, height)
                            .and_then(|p| {
                                // Keep enough pixels for high-density tab icons, but
                                // never retain a full-size site image for every tab.
                                if width > 48 || height > 48 {
                                    p.scale_simple(48, 48, gtk::gdk_pixbuf::InterpType::Hyper)
                                } else {
                                    Some(p)
                                }
                            })
                    {
                        tab.favicon(&pix);
                        return;
                    }
                }
            }
            tab.icon("globe");
        }));
        web.connect_is_muted_notify(clone!(@weak tab => move |w| audio(&tab, w)));
        web.connect_is_playing_audio_notify(clone!(@weak tab => move |w| audio(&tab, w)));
        web.connect_is_loading_notify(clone!(@weak self as b, @weak tab => move |w| {
            if tab.web().as_ref() != Some(w) {
                return;
            }
            tab.loading(w.is_loading());
            if b.is_active(&tab) {
                b.progress(Some(w));
            }
        }));
        web.connect_estimated_load_progress_notify(clone!(@weak self as b, @weak tab => move |w| {
            if tab.web().as_ref() != Some(w) {
                return;
            }
            if b.is_active(&tab) {
                b.progress(Some(w));
            }
        }));
        web.connect_load_changed(clone!(@weak self as b, @weak tab => move |w, event| {
            if tab.web().as_ref() != Some(w) {
                return;
            }
            let mut metrics=tab.metrics.get();
            let elapsed=metrics.record(event);
            tab.metrics.set(metrics);
            if event == LoadEvent::Started {
                tab.activity.restart();
                tab.failed.set(false);
                tab.set_title("Loading…");
            }
            if let Some(ms)=elapsed.filter(|_|b.timing) {
                eprintln!("Bomby page {event:?}: {ms:.1} ms");
            }
            if event == LoadEvent::Committed {
                w.set_zoom_level(b.profile.zoom_for(w.uri().as_deref()));
            }
            if event == LoadEvent::Finished {
                tab.set_title(&title(w));
                if history_enabled(&b, &tab, w) {
                    if let Some(url) = w.uri() {
                        if let Err(e) = b.profile.db.save(List::History, &url, &title(w)) {
                            b.notify(&e.to_string());
                        }
                    }
                }
            }
            if b.is_active(&tab) {
                b.refresh();
            }
        }));
        web.connect_load_failed_with_tls_errors(
            clone!(@weak self as b, @weak tab => @default-return false, move |w, uri, _, _| {
                b.fail(&tab, w, uri, Problem::Certificate);
                true
            }),
        );
        web.connect_load_failed(
            clone!(@weak self as b, @weak tab => @default-return false, move |w, _, uri, error| {
                if error.matches(NetworkError::Cancelled)
                    || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange)
                {
                    return false;
                }
                b.fail(
                    &tab,
                    w,
                    uri,
                    Problem::Network(crate::files::clean(error.message(), 200)),
                );
                true
            }),
        );
        web.connect_web_process_terminated(clone!(@weak self as b, @weak tab => move |w, _| {
            b.fail(&tab, w, &tab.url(), Problem::WebProcess);
        }));
        web.connect_decide_policy(
            clone!(@weak self as b, @weak tab => @default-return false, move |_, decision, _| {
                if let Some(response) = decision.downcast_ref::<ResponsePolicyDecision>() {
                    if !response.is_mime_type_supported() {
                        if response.is_main_frame_main_resource() {
                            decision.download();
                        } else {
                            decision.ignore();
                        }
                        return true;
                    }
                }
                if let Some(nav) = decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action())
                {
                    if nav.request().and_then(|r| r.http_method()).is_some_and(|m| m != "GET") {
                        tab.activity.protect();
                    }
                    if nav.navigation_type() == NavigationType::LinkClicked && nav.is_user_gesture()
                    {
                        let mods = gtk::gdk::ModifierType::from_bits_truncate(nav.modifiers());
                        let fresh = mods.contains(gtk::gdk::ModifierType::CONTROL_MASK)
                            || nav.mouse_button() == 2;
                        let shift = mods.contains(gtk::gdk::ModifierType::SHIFT_MASK);
                        if let Some(url) = nav
                            .request()
                            .and_then(|r| r.uri())
                            .filter(|url| data::web_url(url).is_some())
                        {
                            if fresh || shift {
                                decision.ignore();
                                if fresh && shift {
                                    b.new_tab(Some(&url));
                                } else if fresh {
                                    b.background(&url);
                                } else {
                                    Self::open(
                                        &b.window.application().unwrap(),
                                        b.profile.clone(),
                                        vec![url.into()],
                                        None,
                                    );
                                }
                                return true;
                            }
                        }
                    }
                }
                false
            }),
        );
        web.connect_create(
            clone!(@weak self as b => @default-return None, move |parent, action| {
                if !action.is_user_gesture() {
                    return None;
                }
                let engine = b.profile.engine()?;
                let tab = b.add_tab(b.active().as_ref());
                let popup = b.mount(&tab, engine, Some(parent));
                b.activate(&tab);
                Some(popup.upcast())
            }),
        );
        web.connect_close(clone!(@weak self as b, @weak tab => move |w| {
            if tab.web().as_ref() == Some(w) {
                b.close_tab(&tab);
            }
        }));
        web.show();
        web
    }
}

//! Page timing is opt-in and transient. On request, read four timestamps
//! from the isolated main-frame document. Don't touch resource lists, URLs,
//! content, storage, cookies, or any of the website's JavaScript globals.
use super::*;
use javascriptcore::ValueExt;
use webkit2gtk::{LoadEvent, SettingsExt};

const METRICS: &str = r#"(() => {
    const n = performance.getEntriesByType('navigation')[0];
    if (!n) return 'null';
    return JSON.stringify([n.responseStart, n.responseEnd, n.domContentLoadedEventEnd, n.loadEventEnd]);
})()"#;

#[derive(Clone, Copy, Default)]
pub(super) struct Load {
    start: Option<Instant>,
    committed: Option<f64>,
    finished: Option<f64>,
}

impl Load {
    pub fn record(&mut self, event: LoadEvent) -> Option<f64> {
        if event == LoadEvent::Started {
            *self = Self {
                start: Some(Instant::now()),
                ..Self::default()
            };
        }
        let elapsed = self.start?.elapsed().as_secs_f64() * 1000.;
        match event {
            LoadEvent::Committed => self.committed = Some(elapsed),
            LoadEvent::Finished => self.finished = Some(elapsed),
            _ => return None,
        }
        Some(elapsed)
    }
}

fn label(ms: f64) -> String {
    if ms < 1. {
        "<1 ms".into()
    } else if ms < 1000. {
        format!("{ms:.0} ms")
    } else {
        format!("{:.2} s", ms / 1000.)
    }
}

fn metrics(json: &str) -> Option<[f64; 4]> {
    let values: [f64; 4] = serde_json::from_str(json).ok()?;
    // WebKit can suppress some navigation timestamps for a cached page or
    // until the load event finishes. Avoid presenting zero as a fast load.
    values
        .iter()
        .all(|v| v.is_finite() && *v > 0.)
        .then_some(values)
}

fn report(area: &gtk::Box, rows: &[(&str, Option<f64>)], footnote: &str) {
    ui::clear(area);
    let scale = rows.iter().filter_map(|row| row.1).fold(1., f64::max);
    for &(title, value) in rows {
        let line = gtk::Box::new(Horizontal, 12);
        line.pack_start(&ui::label(title, "body"), true, true, 0);
        let text = value.map(label).unwrap_or_else(|| "Pending".to_owned());
        let number = ui::label(&text, "timing-value");
        line.add(&number);
        area.add(&line);
        let bar = gtk::ProgressBar::new();
        bar.set_fraction(value.unwrap_or_default() / scale);
        area.add(&bar);
    }
    let note = ui::wrap(footnote, "muted");
    note.set_max_width_chars(40);
    note.set_margin_top(4);
    area.add(&note);
    area.show_all();
}

fn fill(tab: &Rc<Tab>, web: &WebView, area: &gtk::Box) {
    let snapshot = tab.metrics.get();
    report(
        area,
        &[
            ("Document committed", snapshot.committed),
            ("WebKit load finished", snapshot.finished),
        ],
        "Time since navigation started. A feed may continue updating after the load finishes.",
    );
    if web.is_loading() || !WebViewExt::settings(web).is_some_and(|s| s.enables_javascript()) {
        return;
    }
    web.evaluate_javascript(METRICS, Some("bomby.page-timing"),None,gio::Cancellable::NONE,
        clone!(@weak area,@weak web,@weak tab=>move|result| {
            if tab.web().as_ref()!=Some(&web) || snapshot.start!=tab.metrics.get().start {return;}
            let Some([first,received,ready,end])=result.ok().filter(ValueExt::is_string).and_then(|v|metrics(&v.to_str())) else{return;};
            report(&area,&[
                ("First response",Some(first)), ("Document received",Some(received)),
                ("DOM ready",Some(ready)), ("Load event complete",Some(end))],
                "Times start at navigation. First response includes connection setup and the wait for data. Scripts and media can keep loading after these events.");
        })
    );
}

pub(super) fn page(tab: &Rc<Tab>, web: &WebView, stack: &gtk::Stack, site: &str) -> Button {
    let page = gtk::Box::new(Vertical, 10);
    page.set_widget_name("timing");
    page.set_margin(16);
    page.set_width_request(305);
    let title = gtk::Box::new(Horizontal, 8);
    let back = ui::icon("back", 17, "Back to site information", "");
    back.connect_clicked(clone!(@weak stack=>move |_|stack.set_visible_child_name("info")));
    title.add(&back);
    title.pack_start(&ui::label("Page timing", "heading"), true, true, 0);
    let refresh = ui::icon("reload", 17, "Refresh timing", "");
    title.add(&refresh);
    page.add(&title);
    let origin = ui::wrap(site, "muted");
    origin.set_max_width_chars(40);
    page.add(&origin);
    let values = gtk::Box::new(Vertical, 6);
    page.add(&values);
    stack.add_named(&page, "timing");
    let show = Button::with_label("Page timing");
    show.connect_clicked(
        clone!(@weak tab,@weak web,@weak stack,@weak values,@weak back=>move |_| {
            fill(&tab,&web,&values);
            stack.set_visible_child_name("timing");
            back.grab_focus();
        }),
    );
    refresh.connect_clicked(
        clone!(@weak tab,@weak web,@weak values=>move |_| fill(&tab,&web,&values)),
    );
    show
}

#[test]
fn timing_requires_complete_navigation_data() {
    assert_eq!(metrics("[20.5,50,80,4400]"), Some([20.5, 50., 80., 4400.]));
    assert_eq!(label(4400.), "4.40 s");
    assert_eq!(label(25.05), "25 ms");
    assert_eq!(label(0.9), "<1 ms");
    for invalid in ["null", "[1,2,3,0]", "[-1,2,3,4]", "[3,4]", "[null,1,2,3]"] {
        assert!(metrics(invalid).is_none());
    }
}

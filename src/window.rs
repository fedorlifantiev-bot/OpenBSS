use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use openbss::{
    css::Stylesheet,
    layout::LayoutBox,
    net::{Loader, Source},
    paint::Page,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

pub fn show(source: Source, extra: Vec<Stylesheet>, width: i32, height: i32) -> Result<(), String> {
    gtk::init().map_err(|e| {
        format!("Не удалось открыть дисплей: {e}. Для экспорта используйте --png файл.png")
    })?;
    let app = gtk::Application::builder()
        .application_id("org.openbss.Viewer")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let extra = Rc::new(extra);
    app.connect_activate(move |app| {
        let (window, canvas, _) = viewer(app, source.clone(), extra.clone(), width, height);
        window.present();
        canvas.grab_focus();
    });
    app.run_with_args(&["openbss"]);
    Ok(())
}

#[derive(Default)]
struct History {
    entries: Vec<Source>,
    pos: usize,
}
impl History {
    fn commit(&mut self, source: Source, index: Option<usize>) {
        if let Some(i) = index {
            self.pos = i;
            self.entries[i] = source;
        } else {
            self.entries.truncate(self.pos + 1);
            if self.entries.len() == 100 {
                self.entries.remove(0);
            }
            self.pos = self.entries.len();
            self.entries.push(source);
        }
    }
}

struct Job {
    id: u64,
    source: Source,
    index: Option<usize>,
    refresh: bool,
}
struct Browser {
    current: RefCell<Option<(Page, LayoutBox)>>,
    history: RefCell<History>,
    generation: Arc<AtomicU64>,
    jobs: mpsc::Sender<Job>,
    address: gtk::Entry,
    status: gtk::Label,
    scroll: gtk::Adjustment,
}
impl Browser {
    fn navigate(&self, source: Source, index: Option<usize>, refresh: bool) {
        let id = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.address.set_text(source.url.as_str());
        self.status.set_text("Загрузка…");
        self.status.set_visible(true);
        if self
            .jobs
            .send(Job {
                id,
                source,
                index,
                refresh,
            })
            .is_err()
        {
            self.status.set_text("Загрузчик недоступен");
        }
    }
    fn go(&self, delta: isize) {
        let history = self.history.borrow();
        if let Some(i) = history.pos.checked_add_signed(delta)
            && let Some(source) = history.entries.get(i)
        {
            self.navigate(source.clone(), Some(i), delta == 0);
        }
    }
    fn resize(&self, area: &gtk::DrawingArea, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let mut current = self.current.borrow_mut();
        let Some((page, tree)) = current.as_mut() else {
            return;
        };
        *tree = page.layout(w as f64, h as f64);
        let upper = tree.scroll_height();
        self.scroll.configure(
            self.scroll.value().min(upper - h as f64),
            0.,
            upper,
            48.,
            h as f64 * 0.9,
            h as f64,
        );
        area.queue_draw();
    }
}

fn viewer(
    app: &gtk::Application,
    source: Source,
    extra: Rc<Vec<Stylesheet>>,
    width: i32,
    height: i32,
) -> (gtk::ApplicationWindow, gtk::DrawingArea, gtk::Adjustment) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("OpenBSS")
        .default_width(width)
        .default_height(height)
        .build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let canvas = gtk::DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .focusable(true)
        .build();
    let scroll = gtk::Adjustment::new(
        0.,
        0.,
        height as f64,
        48.,
        height as f64 * 0.9,
        height as f64,
    );
    row.append(&canvas);
    row.append(&gtk::Scrollbar::new(
        gtk::Orientation::Vertical,
        Some(&scroll),
    ));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let address = gtk::Entry::builder()
        .hexpand(true)
        .placeholder_text("https://example.org/")
        .build();
    let status = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.)
        .build();
    let back = gtk::Button::from_icon_name("go-previous-symbolic");
    let forward = gtk::Button::from_icon_name("go-next-symbolic");
    let reload = gtk::Button::from_icon_name("view-refresh-symbolic");
    back.set_sensitive(false);
    forward.set_sensitive(false);
    for b in [&back, &forward, &reload] {
        toolbar.append(b);
    }
    toolbar.append(&address);
    column.append(&toolbar);
    column.append(&status);
    column.append(&row);
    window.set_child(Some(&column));
    let (jobs, rx) = mpsc::channel::<Job>();
    let (tx, results) = mpsc::sync_channel(1);
    let generation = Arc::new(AtomicU64::new(0));
    let latest = generation.clone();
    std::thread::spawn(move || {
        let mut loader = Loader::default();
        for job in rx {
            let cancelled = || latest.load(Ordering::Relaxed) != job.id;
            if cancelled() {
                continue;
            }
            if job.refresh {
                loader.clear();
            }
            let result = loader.load(job.source, &cancelled);
            if !cancelled() && tx.send((job.id, job.index, result)).is_err() {
                break;
            }
        }
    });
    let browser = Rc::new(Browser {
        current: RefCell::new(None),
        history: RefCell::default(),
        generation,
        jobs,
        address: address.clone(),
        status: status.clone(),
        scroll: scroll.clone(),
    });
    browser.navigate(source, None, false);
    for (button, delta) in [(&back, -1), (&forward, 1), (&reload, 0)] {
        let weak = Rc::downgrade(&browser);
        button.connect_clicked(move |_| {
            if let Some(b) = weak.upgrade() {
                b.go(delta);
            }
        });
    }
    let weak = Rc::downgrade(&browser);
    address.connect_activate(move |entry| {
        let Some(b) = weak.upgrade() else { return };
        let text = entry.text();
        let text = text.trim();
        let url = if text.contains("://") {
            text.to_string()
        } else {
            format!("https://{text}")
        };
        match Source::address(&url) {
            Ok(source) => b.navigate(source, None, false),
            Err(e) => {
                b.status.set_text(&e);
                b.status.set_visible(true);
            }
        }
    });
    {
        let b = browser.clone();
        let (window, canvas) = (window.downgrade(), canvas.downgrade());
        glib::timeout_add_local(Duration::from_millis(16), move || {
            let (Some(window), Some(canvas)) = (window.upgrade(), canvas.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if let Ok((id, index, result)) = results.try_recv()
                && id == b.generation.load(Ordering::Relaxed)
            {
                match result {
                    Ok(data) => {
                        let mut history = b.history.borrow_mut();
                        history.commit(data.source.clone(), index);
                        back.set_sensitive(history.pos > 0);
                        forward.set_sensitive(history.pos + 1 < history.entries.len());
                        address.set_text(data.source.url.as_str());
                        let title = data
                            .doc
                            .by_tag("title")
                            .next()
                            .map(|id| data.doc.text_content(id))
                            .unwrap_or_else(|| data.source.url.to_string());
                        window.set_title(Some(&format!(
                            "{} — OpenBSS {}",
                            title.trim(),
                            env!("CARGO_PKG_VERSION")
                        )));
                        status.set_visible(!data.warnings.is_empty());
                        if let Some(e) = data.warnings.first() {
                            status.set_text(e);
                        }
                        let page = Page::from_loaded(data, &extra);
                        let tree = page.layout(canvas.width() as f64, canvas.height() as f64);
                        let h = canvas.height() as f64;
                        b.scroll
                            .configure(0., 0., tree.scroll_height(), 48., h * 0.9, h);
                        *b.current.borrow_mut() = Some((page, tree));
                        canvas.grab_focus();
                        canvas.queue_draw();
                    }
                    Err(e) => {
                        status.set_text(&e);
                        status.set_visible(true);
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let b = browser.clone();
        canvas.connect_resize(move |area, w, h| b.resize(area, w, h));
        canvas.set_draw_func(move |_, cr, _, _| {
            if let Some((page, tree)) = browser.current.borrow().as_ref() {
                cr.translate(0., -browser.scroll.value());
                if let Err(e) = page.draw(tree, cr) {
                    eprintln!("OpenBSS: {e}");
                }
            }
        });
    }
    let weak = canvas.downgrade();
    scroll.connect_value_changed(move |_| {
        if let Some(canvas) = weak.upgrade() {
            canvas.queue_draw();
        }
    });
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let adjustment = scroll.clone();
    wheel.connect_scroll(move |_, _, dy| {
        adjustment.set_value(adjustment.value() + dy * 48.);
        glib::Propagation::Stop
    });
    canvas.add_controller(wheel);
    let keys = gtk::EventControllerKey::new();
    let adjustment = scroll.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        let dy = match key {
            gdk::Key::Down => 48.,
            gdk::Key::Up => -48.,
            gdk::Key::space | gdk::Key::Page_Down => scroll.page_increment(),
            gdk::Key::Page_Up => -scroll.page_increment(),
            gdk::Key::Home => -scroll.upper(),
            gdk::Key::End => scroll.upper(),
            _ => return glib::Propagation::Proceed,
        };
        scroll.set_value(scroll.value() + dy);
        glib::Propagation::Stop
    });
    canvas.add_controller(keys);
    (window, canvas, adjustment)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a GTK display"]
    fn resize_and_scroll() {
        gtk::init().unwrap();
        let app = gtk::Application::builder()
            .application_id("org.openbss.Test")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let (window, canvas, adj) = viewer(&app, Source::demo(), Rc::new(vec![]), 800, 450);
        window.present();
        let ctx = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while (canvas.width() == 0 || adj.upper() == 450.) && std::time::Instant::now() < deadline {
            ctx.iteration(false);
        }
        assert!(canvas.width() > 0);
        canvas.emit_by_name::<()>("resize", &[&360i32, &400i32]);
        let narrow = adj.upper();
        let controllers = canvas.observe_controllers();
        let wheel = (0..controllers.n_items())
            .find_map(|i| {
                controllers
                    .item(i)?
                    .downcast::<gtk::EventControllerScroll>()
                    .ok()
            })
            .unwrap();
        wheel.emit_by_name::<bool>("scroll", &[&0f64, &1f64]);
        assert_eq!(adj.value(), 48.);
        adj.set_value(narrow);
        canvas.emit_by_name::<()>("resize", &[&1024i32, &700i32]);
        assert!(adj.upper() < narrow);
        assert_eq!(adj.value(), adj.upper() - 700.);
        window.close();
    }
}

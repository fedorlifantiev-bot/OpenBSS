use crate::isolation::{Remote, Reply};
use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use openbss::{
    events::Action,
    layout::LayoutBox,
    net::{Loaded, Loader, Source},
    paint::Page,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

pub fn show(source: Source, extra: Vec<String>, width: i32, height: i32) -> Result<(), String> {
    gtk::init().map_err(|e| {
        format!("Не удалось открыть дисплей: {e}. Для экспорта используйте --png файл.png")
    })?;
    let app = gtk::Application::builder()
        .application_id("org.openbss.Viewer")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let extra = Arc::new(extra);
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
enum Ready {
    Local(Box<Loaded>),
    Remote(Box<Remote>),
}
struct Browser {
    current: RefCell<Option<(Page, LayoutBox)>>,
    remote: RefCell<Option<Box<Remote>>>,
    frame: RefCell<Option<cairo::ImageSurface>>,
    adjusting: Cell<bool>,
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
        if let Some(remote) = self.remote.borrow_mut().as_mut() {
            remote.send(format!("view {w} {h} {}", self.scroll.value() as u32));
            return;
        }
        let mut current = self.current.borrow_mut();
        let Some((page, tree)) = current.as_mut() else {
            return;
        };
        *tree = page.reflow(w as f64, h as f64);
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
    fn apply(&self, area: &gtk::DrawingArea, action: Action) -> bool {
        if let Some(remote) = self.remote.borrow_mut().as_mut() {
            remote.key(action);
            return true;
        }
        let (update, url) = {
            let mut current = self.current.borrow_mut();
            let Some((page, _)) = current.as_mut() else {
                return false;
            };
            (page.interact(action), page.url.clone())
        };
        if update.changed {
            self.resize(area, area.width(), area.height());
            if matches!(action, Action::Tab { .. })
                && let Some((page, tree)) = self.current.borrow().as_ref()
                && let Some(r) = page.focused().and_then(|id| tree.element_rect(id))
            {
                self.scroll.clamp_page(r.y, r.bottom());
            }
        }
        let mut error = update.error;
        if let Some(target) = update.navigate {
            match Source::follow(&url, target) {
                Ok(next) => self.navigate(next, None, false),
                Err(e) => error = Some(e),
            }
        }
        if let Some(e) = error {
            self.status.set_text(&e);
            self.status.set_visible(true);
        }
        update.changed || !update.events.is_empty()
    }
    fn receive_frame(&self, area: &gtk::DrawingArea) -> Result<(), String> {
        let reply = self.remote.borrow_mut().as_mut().and_then(|r| r.receive());
        let Some(reply) = reply else { return Ok(()) };
        match reply? {
            Reply::Cursor(pointer) => area.set_cursor_from_name(pointer.then_some("pointer")),
            Reply::Frame {
                width,
                height,
                pixels,
                upper,
                scroll,
                link,
                error,
            } => {
                let image = cairo::ImageSurface::create_for_data(
                    pixels,
                    cairo::Format::ARgb32,
                    width,
                    height,
                    width * 4,
                )
                .map_err(|e| e.to_string())?;
                *self.frame.borrow_mut() = Some(image);
                self.adjusting.set(true);
                let h = height as f64;
                self.scroll
                    .configure(scroll, 0., upper.max(h), 48., h * 0.9, h);
                self.adjusting.set(false);
                area.queue_draw();
                if !error.is_empty() {
                    self.status.set_text(&error);
                    self.status.set_visible(true);
                }
                if !link.is_empty() {
                    self.navigate(Source::address(&link)?, None, false);
                }
            }
        }
        Ok(())
    }
}

fn viewer(
    app: &gtk::Application,
    source: Source,
    extra: Arc<Vec<String>>,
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
    let worker_css = extra.clone();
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
            let result = if matches!(job.source.url.scheme(), "http" | "https") {
                Remote::open(&mut loader, &job.source, &worker_css, &cancelled)
                    .map(Box::new)
                    .map(Ready::Remote)
            } else {
                loader
                    .load(job.source, &cancelled)
                    .map(Box::new)
                    .map(Ready::Local)
            };
            if !cancelled() && tx.send((job.id, job.index, result)).is_err() {
                break;
            }
        }
    });
    let browser = Rc::new(Browser {
        current: RefCell::new(None),
        remote: RefCell::new(None),
        frame: RefCell::new(None),
        adjusting: Cell::new(false),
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
            if let Err(e) = b.receive_frame(&canvas) {
                status.set_text(&e);
                status.set_visible(true);
            }
            if let Ok((id, index, result)) = results.try_recv()
                && id == b.generation.load(Ordering::Relaxed)
            {
                match result {
                    Ok(ready) => {
                        let (source, title, warning) = match &ready {
                            Ready::Local(data) => (
                                data.source.clone(),
                                data.doc
                                    .by_tag("title")
                                    .next()
                                    .map(|id| data.doc.text_content(id))
                                    .unwrap_or_else(|| data.source.url.to_string()),
                                data.warnings.first().cloned().unwrap_or_default(),
                            ),
                            Ready::Remote(r) => {
                                (r.source.clone(), r.title.clone(), r.warning.clone())
                            }
                        };
                        let mut history = b.history.borrow_mut();
                        history.commit(source.clone(), index);
                        back.set_sensitive(history.pos > 0);
                        forward.set_sensitive(history.pos + 1 < history.entries.len());
                        address.set_text(source.url.as_str());
                        window.set_title(Some(&format!(
                            "{} — OpenBSS {}",
                            title.trim(),
                            env!("CARGO_PKG_VERSION")
                        )));
                        status.set_visible(!warning.is_empty());
                        status.set_text(&warning);
                        b.current.borrow_mut().take();
                        b.remote.borrow_mut().take();
                        b.frame.borrow_mut().take();
                        b.scroll.set_value(0.);
                        match ready {
                            Ready::Remote(r) => {
                                *b.remote.borrow_mut() = Some(r);
                                b.resize(&canvas, canvas.width(), canvas.height());
                            }
                            Ready::Local(data) => {
                                let (w, h) = (canvas.width() as f64, canvas.height() as f64);
                                let page =
                                    Page::from_loaded_at(*data, &crate::sheets(&extra), w, h);
                                let tree = page.layout(w, h);
                                b.scroll
                                    .configure(0., 0., tree.scroll_height(), 48., h * 0.9, h);
                                if let Some(r) = page
                                    .url
                                    .fragment()
                                    .and_then(|v| page.doc.get_element_by_id(v))
                                    .and_then(|id| tree.element_rect(id))
                                {
                                    b.scroll.set_value(r.y);
                                }
                                *b.current.borrow_mut() = Some((page, tree));
                            }
                        }
                        canvas.grab_focus();
                        canvas.queue_draw();
                    }
                    Err(e) => {
                        let history = b.history.borrow();
                        if let Some(current) = history.entries.get(history.pos) {
                            address.set_text(current.url.as_str());
                        }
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
        let browser = browser.clone();
        canvas.set_draw_func(move |_, cr, _, _| {
            if let Some(frame) = browser.frame.borrow().as_ref() {
                if let Err(e) = cr
                    .set_source_surface(frame, 0., 0.)
                    .and_then(|_| cr.paint())
                {
                    eprintln!("OpenBSS: {e}");
                }
                return;
            }
            if let Some((page, tree)) = browser.current.borrow().as_ref()
                && let Err(e) = page.draw_scrolled(tree, cr, browser.scroll.value())
            {
                eprintln!("OpenBSS: {e}");
            }
        });
    }
    let weak = canvas.downgrade();
    let weak_browser = Rc::downgrade(&browser);
    scroll.connect_value_changed(move |_| {
        if let Some(canvas) = weak.upgrade() {
            if let Some(b) = weak_browser.upgrade()
                && !b.adjusting.get()
                && b.remote.borrow().is_some()
            {
                b.resize(&canvas, canvas.width(), canvas.height());
            }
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
    let click = gtk::GestureClick::new();
    click.set_button(1);
    let b = browser.clone();
    let weak = canvas.downgrade();
    click.connect_released(move |_, _, x, y| {
        let Some(area) = weak.upgrade() else { return };
        area.grab_focus();
        if let Some(remote) = b.remote.borrow_mut().as_mut() {
            remote.send(format!("click {} {}", x as u32, y as u32));
            return;
        }
        let hit = b
            .current
            .borrow()
            .as_ref()
            .and_then(|(p, t)| p.hit_test(t, x, y, b.scroll.value()));
        b.apply(&area, hit.map_or(Action::Blur, Action::Click));
    });
    canvas.add_controller(click);
    let motion = gtk::EventControllerMotion::new();
    let b = browser.clone();
    let weak = canvas.downgrade();
    motion.connect_motion(move |_, x, y| {
        if let Some(area) = weak.upgrade() {
            if let Some(remote) = b.remote.borrow_mut().as_mut() {
                remote.send(format!("hover {} {}", x as u32, y as u32));
                return;
            }
            let target = b
                .current
                .borrow()
                .as_ref()
                .and_then(|(p, t)| p.action_target(p.hit_test(t, x, y, b.scroll.value())?));
            area.set_cursor_from_name(target.map(|_| "pointer"));
        }
    });
    canvas.add_controller(motion);
    let keys = gtk::EventControllerKey::new();
    let adjustment = scroll.clone();
    let weak = canvas.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if mods.contains(gdk::ModifierType::CONTROL_MASK) {
            if key == gdk::Key::l {
                browser.address.grab_focus();
                browser.address.select_region(0, -1);
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        let action = match key {
            gdk::Key::Return | gdk::Key::KP_Enter => Some(Action::Enter),
            gdk::Key::BackSpace => Some(Action::Backspace),
            gdk::Key::Escape => Some(Action::Blur),
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab => Some(Action::Tab {
                backwards: mods.contains(gdk::ModifierType::SHIFT_MASK),
            }),
            gdk::Key::Down => Some(Action::Next),
            gdk::Key::Up => Some(Action::Previous),
            _ => key.to_unicode().map(Action::Character),
        };
        if let Some(action) = action
            && let Some(area) = weak.upgrade()
            && browser.apply(&area, action)
        {
            return glib::Propagation::Stop;
        }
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
        let (window, canvas, adj) = viewer(&app, Source::demo(), Arc::new(vec![]), 800, 450);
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

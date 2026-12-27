use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use openbss::paint::Page;
use std::{cell::RefCell, rc::Rc};

pub fn show(page: Page, width: i32, height: i32) -> Result<(), String> {
    gtk::init().map_err(|e| {
        format!("Не удалось открыть дисплей: {e}. Для экспорта используйте --png файл.png")
    })?;
    let app = gtk::Application::builder()
        .application_id("org.openbss.Viewer")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let page = Rc::new(page);
    app.connect_activate(move |app| {
        let (window, canvas, _) = viewer(app, page.clone(), width, height);
        window.present();
        canvas.grab_focus();
    });
    app.run_with_args(&["openbss"]);
    Ok(())
}

fn viewer(
    app: &gtk::Application,
    page: Rc<Page>,
    width: i32,
    height: i32,
) -> (gtk::ApplicationWindow, gtk::DrawingArea, gtk::Adjustment) {
    let title = page
        .doc
        .by_tag("title")
        .next()
        .map(|id| page.doc.text_content(id))
        .unwrap_or_else(|| "Локальная страница".into());
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(format!("{title} — OpenBSS 0.4"))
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
    window.set_child(Some(&row));
    let cache = Rc::new(RefCell::new(None));
    {
        let (page, scroll, cache) = (page.clone(), scroll.clone(), cache.clone());
        canvas.connect_resize(move |area, w, h| {
            if w <= 0 || h <= 0 {
                return;
            }
            let tree = page.layout(w as f64, h as f64);
            let upper = tree.scroll_height();
            *cache.borrow_mut() = Some(tree);
            scroll.configure(
                scroll.value().min(upper - h as f64),
                0.,
                upper,
                48.,
                h as f64 * 0.9,
                h as f64,
            );
            area.queue_draw();
        });
    }
    {
        let (page, scroll) = (page.clone(), scroll.clone());
        canvas.set_draw_func(move |_, cr, _, _| {
            if let Some(tree) = cache.borrow().as_ref() {
                cr.translate(0., -scroll.value());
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
    window.add_controller(keys);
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
        let page = Rc::new(Page::new(
            openbss::parse(include_str!("../demo.html")),
            &[],
            None,
        ));
        let (window, canvas, adj) = viewer(&app, page, 800, 450);
        window.present();
        let ctx = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while canvas.width() == 0 && std::time::Instant::now() < deadline {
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

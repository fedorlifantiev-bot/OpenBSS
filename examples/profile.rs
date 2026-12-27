//! Reproducible headless workload; run with `cargo run --release --example profile`.
use openbss::{css, layout, paint::Page, parse};
use std::time::Instant;

fn main() {
    let fragment = "<article><b>OpenBSS</b> — <span>текст для профилирования</span></article>";
    let input = format!(
        "<style>article{{color:#123;line-height:18px}}span{{color:#456}}</style>{}",
        fragment.repeat(1000)
    );
    let now = Instant::now();
    let doc = parse(&input);
    let parse_time = now.elapsed();
    let now = Instant::now();
    let styles = css::compute(&doc, &[]);
    let style_time = now.elapsed();
    let now = Instant::now();
    let tree = layout::compute(&doc, &styles, 800., 600.);
    let layout_time = now.elapsed();
    println!(
        "{} styles, {:.0}px: parse={parse_time:.2?} style={style_time:.2?} layout={layout_time:.2?}",
        styles.len(),
        tree.scroll_height()
    );
    drop((doc, styles, tree));
    let page = Page::new(parse(&input), &[], None);
    let tree = page.layout(800., 600.);
    let now = Instant::now();
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 800, 600).unwrap();
    page.draw_scrolled(&tree, &cairo::Context::new(&surface).unwrap(), 9000.)
        .unwrap();
    println!("viewport={:.2?}", now.elapsed());
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(line) = status.lines().find(|l| l.starts_with("VmHWM:"))
    {
        println!("{line}");
    }
}

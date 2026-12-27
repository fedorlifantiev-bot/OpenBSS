use openbss::{paint::Page, parse};
use std::path::Path;

fn pixel(surface: &mut cairo::ImageSurface, x: usize, y: usize) -> u32 {
    let pos = y * surface.stride() as usize + x * 4;
    u32::from_ne_bytes(surface.data().unwrap()[pos..pos + 4].try_into().unwrap())
}

#[test]
fn border_radius_and_hidden_boxes() {
    let doc = parse(
        "<body style='margin:0;background:white'><div style='width:40px;height:40px;background:blue;border-radius:12px;border:4px solid red'></div><div style='visibility:hidden;height:20px;background:black'></div>",
    );
    let page = Page::new(doc, &[], None);
    let mut surface = page.raster(&page.layout(100., 10.)).unwrap();
    assert_eq!(surface.height(), 68);
    assert_eq!(pixel(&mut surface, 0, 0), 0xffffffff);
    assert_eq!(pixel(&mut surface, 20, 2), 0xffff0000);
    assert_eq!(pixel(&mut surface, 20, 20), 0xff0000ff);
    assert_eq!(pixel(&mut surface, 20, 55), 0xffffffff);
}

#[test]
fn local_images_scale_and_missing_image_uses_alt() {
    let doc = parse(
        "<style>body{margin:0}img{display:block}</style><img src='peak.png' width=72><img src='lake.jpg' width=390><img src='missing.jpg' alt='Ошибка'>",
    );
    let page = Page::new(doc, &[], Some(Path::new(env!("CARGO_MANIFEST_DIR"))));
    let tree = page.layout(400., 100.);
    let body = &tree.children[0].children[0];
    assert_eq!(body.children[0].content.height, 72.);
    assert_eq!(body.children[1].content.height, 140.);
    assert!(tree.dump(&page.doc).contains("Ошибка"));
    let mut surface = page.raster(&tree).unwrap();
    assert_eq!(pixel(&mut surface, 0, 0), 0xffffffff);
    assert_ne!(pixel(&mut surface, 36, 36), 0xffffffff);
    assert_ne!(pixel(&mut surface, 120, 120), 0xffffffff);
}

#[test]
fn viewport_scroll_matches_full_export() {
    let page = Page::new(
        parse(
            "<style>body{margin:0}div{height:50px;background:red}p{margin:0;height:50px;background:blue}</style><div></div><p></p>",
        ),
        &[],
        None,
    );
    let tree = page.layout(100., 40.);
    let mut full = page.raster(&tree).unwrap();
    let mut view = cairo::ImageSurface::create(cairo::Format::ARgb32, 100, 40).unwrap();
    let cr = cairo::Context::new(&view).unwrap();
    cr.translate(0., -40.);
    page.draw(&tree, &cr).unwrap();
    drop(cr);
    for y in [5, 20, 35] {
        assert_eq!(pixel(&mut view, 20, y), pixel(&mut full, 20, y + 40));
    }
}

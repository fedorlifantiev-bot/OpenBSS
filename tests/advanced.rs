use openbss::{
    layout::{BoxKind, LayoutBox},
    paint::Page,
    parse,
};

fn find<'a>(page: &Page, b: &'a LayoutBox, key: &str) -> &'a LayoutBox {
    let mut stack = vec![b];
    while let Some(b) = stack.pop() {
        if !matches!(b.kind, BoxKind::Text(_) | BoxKind::Line)
            && page.doc.node(b.node).attr("id") == Some(key)
        {
            return b;
        }
        stack.extend(&b.children);
    }
    panic!("missing {key}")
}

#[test]
fn flex_reflows_on_media_change() {
    let mut page = Page::new(
        parse(
            "<style>body{margin:0}main{display:flex;gap:10px}div{flex:1;height:24px}#b{flex:2}@media screen and (max-width: 400px){main{flex-direction:column}div,#b{flex:none}}</style><main><div id=a>A</div><div id=b>B</div></main>",
        ),
        &[],
        None,
    );
    let wide = page.reflow(610., 200.);
    assert_eq!(find(&page, &wide, "a").content.width, 200.);
    assert_eq!(find(&page, &wide, "b").content.x, 210.);
    let narrow = page.reflow(320., 200.);
    assert_eq!(find(&page, &narrow, "b").content.y, 34.);
    assert_eq!(find(&page, &narrow, "b").content.width, 320.);
}

#[test]
fn positioned_bounds_clipping_stacking_and_scroll() {
    let page = Page::new(
        parse(
            "<style>body{margin:0}main{position:relative;left:10px;height:35px;overflow:hidden}div{position:absolute;left:5px;top:5px;width:80px;height:120px;background:red}#a{z-index:1;background:blue}aside{position:fixed;right:1px;top:0;width:10px;height:10px;background:green}</style><main><div id=a></div><div></div></main><aside></aside>",
        ),
        &[],
        None,
    );
    let tree = page.layout(100., 60.);
    assert_eq!(tree.scroll_height(), 60.);
    assert_eq!(find(&page, &tree, "a").content.x, 15.);
    let mut surf = cairo::ImageSurface::create(cairo::Format::ARgb32, 100, 60).unwrap();
    page.draw_scrolled(&tree, &cairo::Context::new(&surf).unwrap(), 10.)
        .unwrap();
    let data = surf.data().unwrap();
    let pixel = |x: usize, y: usize| {
        let at = 4 * (100 * y + x);
        u32::from_ne_bytes(data[at..at + 4].try_into().unwrap())
    };
    assert_eq!(pixel(16, 15), 0xff0000ff);
    assert_eq!(pixel(16, 30), 0xffffffff);
    assert_eq!(pixel(95, 5), 0xff008000);
}

#[test]
fn table_controls_and_background() {
    let page = Page::new(
        parse(
            "<style>body{margin:0}section{height:40px;background:url('peak.png') center/cover no-repeat}td{font:italic 600 15px/2 sans-serif}</style><section></section><table><tr><td id=x>1<td id=y>2</tr></table><input type=checkbox checked><select><option>A<option selected>Bee</select>",
        ),
        &[],
        None,
    );
    let tree = page.layout(200., 200.);
    assert_eq!(find(&page, &tree, "y").border_box().x, 100.);
    assert_eq!(find(&page, &tree, "x").content.height, 30.);
    assert!(tree.dump(&page.doc).contains("Bee"));
    assert!(tree.dump(&page.doc).contains('✓'));
    let mut surface = page.raster(&tree).unwrap();
    assert_ne!(
        &surface.data().unwrap()[16400..16404],
        &[255, 255, 255, 255]
    );
}

use openbss::{
    css,
    layout::{self, BoxKind, LayoutBox, Rect},
    parse,
};

fn body(input: &str) -> LayoutBox {
    let doc = parse(&format!("<style>body{{margin:0}}</style>{input}"));
    let styles = css::compute(&doc, &[]);
    layout::compute(&doc, &styles, 400., 600.)
        .children
        .remove(0)
        .children
        .remove(0)
}

#[test]
fn centered_border_box_with_percent_padding() {
    let b = body(
        "<div style='width:80%;max-width:300px;box-sizing:border-box; margin:10px auto;padding:5%;border:3px solid blue;border-left-width:5px;height:100px'></div>",
    );
    let item = &b.children[0];
    assert_eq!(
        item.border_box(),
        Rect {
            x: 50.,
            y: 10.,
            width: 300.,
            height: 100.
        }
    );
    assert_eq!(
        item.content,
        Rect {
            x: 75.,
            y: 33.,
            width: 252.,
            height: 54.
        }
    );
    assert_eq!(b.content.height, 120.);
}

#[test]
fn heights_and_mixed_margins() {
    let b = body(
        "<div style='height:100px;margin-bottom:15px'><div style='height:50%'></div></div>\n<div hidden>no</div><div style='margin-top:-5px;min-height:25px'></div>",
    );
    assert_eq!(b.children.len(), 2);
    assert_eq!(b.children[0].children[0].content.height, 50.);
    assert_eq!(b.children[1].content.y, 110.);
    assert_eq!(b.content.height, 135.);
}

#[test]
fn viewport_percentage_and_auto_height() {
    let b = body(
        "<style>html,body{height:50%}</style><div style='height:50%'></div><div><div style='height:50%;min-height:8px'></div></div>",
    );
    assert_eq!(b.content.height, 150.);
    assert_eq!(b.children[0].content.height, 75.);
    assert_eq!(b.children[1].content.height, 8.);
}

#[test]
fn inline_content_and_breaks() {
    let b = body(
        "<div style='line-height:30px;text-align:center'>Привет   <b>Rust</b>!<br><br>мир</div>",
    );
    let lines = &b.children[0].children;
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].children.len(), 3);
    assert_eq!(lines[0].content.x, (400. - lines[0].content.width) / 2.);
    assert_eq!(lines[2].content.y, 60.);
    assert_eq!(b.content.height, 90.);
}

#[test]
fn inline_blocks_wrap_as_units() {
    let b = body(
        "<style>span{display:inline-block;width:220px;height:40px;padding:2px}</style><span>a</span><span>b</span>",
    );
    assert_eq!(b.children.len(), 2);
    let item = &b.children[1].children[0];
    assert_eq!(item.kind, BoxKind::InlineBlock);
    assert_eq!(item.border_box().y, 44.);
    assert_eq!(item.children[0].children[0].content.y, 46.);
}

#[test]
fn resize_reflows_same_dom_and_escapes_svg() {
    let doc = parse("<main>Слова для переноса &lt;tag&gt; &amp; текст</main>");
    let styles = css::compute(&doc, &[]);
    let wide = layout::compute(&doc, &styles, 1200., 300.);
    let narrow = layout::compute(&doc, &styles, 100., 300.);
    assert!(narrow.children[0].content.height > wide.children[0].content.height);
    let svg = narrow.wireframe(&styles);
    assert!(svg.contains("&lt;tag&gt;") && svg.contains("&amp;"));
}

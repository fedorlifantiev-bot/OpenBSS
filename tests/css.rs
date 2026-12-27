use openbss::{
    css::{ComputedStyle, Stylesheet, compute},
    parse,
};

fn target(html: &str, css: &str) -> ComputedStyle {
    let doc = parse(html);
    let id = doc.get_element_by_id("x").unwrap();
    compute(&doc, &[Stylesheet::parse(css)])
        .remove(&id)
        .unwrap()
}

#[test]
fn specificity_and_source_order() {
    let s = target(
        "<style>#x{color:blue;width:8px}</style><p class='a b' id=x>",
        "#other, .a.b {color:red} p {width:9px} #x{width:10px} .b {height:2em} .a {height:3em}",
    );
    assert_eq!(s["color"], "#0000ff");
    assert_eq!(s["width"], "10px");
    assert_eq!(s["height"], "48px");
}

#[test]
fn repeated_rules_preserve_specificity_inheritance_and_overrides() {
    let doc = parse(
        "<style>#first, span{color:blue}.item{color:red}</style>
        <div style='font-size:12px'><span class=item id=first></span><span class=item></span>
        <span class=item style='color:green'></span><span class=item></span></div>
        <div style='font-size:24px'><span class=item></span></div>
        <img width=15><img width=21><img>",
    );
    let styles = compute(&doc, &[]);
    let spans: Vec<_> = doc.by_tag("span").map(|id| &styles[&id]).collect();
    assert_eq!(spans[0]["color"], "#0000ff");
    assert_eq!(spans[1]["color"], "#ff0000");
    assert_eq!(spans[2]["color"], "#008000");
    assert_eq!(spans[3]["font-size"], "12px");
    assert_eq!(spans[4]["font-size"], "24px");
    let widths: Vec<_> = doc
        .by_tag("img")
        .map(|id| styles[&id]["width"].as_str())
        .collect();
    assert_eq!(widths, ["15px", "21px", "auto"]);
}

#[test]
fn demo_important_and_inheritance() {
    let d = parse(include_str!("../demo.html"));
    let styles = compute(&d, &[]);
    let strong = &styles[&d.by_tag("strong").next().unwrap()];
    assert_eq!(strong["color"], "#0e7855");
    assert_eq!(strong["font-weight"], "700");
    let s = target(
        "<div id=x style='color:red !IMPORTANT;width:33%'>",
        "#x { color:blue ! important; width: 20px }",
    );
    assert_eq!(s["color"], "#ff0000");
    assert_eq!(s["width"], "33%");
}

#[test]
fn combinators_and_attributes() {
    let s = target(
        "<main><div><section><p>one</p> text <!-- gap --><b></b><i id=x data-a='a;b'></i></section></div></main>",
        "main section > p:first-child ~ i[data-a='a;b']:last-child{width:1in} p + b + i {height:5pt} main > i{width:0}",
    );
    assert_eq!(s["width"], "96px");
    assert_eq!(s["height"], "6.666667px");
}

#[test]
fn relative_sizes_and_box_shorthand() {
    let s = target(
        "<div><p id=x>",
        ":root {font-size:1.25rem} div{font-size:150%} p{font-size:.5em;padding:1em 2rem 10% 0;margin:1px auto; margin-left:-2px;line-height:120%}",
    );
    assert_eq!(s["font-size"], "15px");
    assert_eq!(s["line-height"], "18px");
    assert_eq!(s["padding-top"], "15px");
    assert_eq!(s["padding-right"], "40px");
    assert_eq!(s["padding-bottom"], "10%");
    assert_eq!(s["margin-left"], "-2px");
    assert_eq!(s["margin-right"], "auto");
}

#[test]
fn keywords_invalid_declarations_and_at_rules() {
    let s = target(
        "<div><span id=x>",
        "div{width:50%;color:#abc;font-style:italic} @media print{span{color:blue}} span{color:unset; background:currentColor; width:inherit;font-style:initial;padding:2px; padding:4px -1px; width:bad; color:rgb(2,3)}",
    );
    assert_eq!(s["background-color"], "#aabbcc");
    assert_eq!(s["font-style"], "normal");
    assert_eq!(s["width"], "50%");
    assert_eq!(s["padding-top"], "2px");
}

#[test]
fn ua_defaults_and_author_origin() {
    let s = target(
        "<h1 id=x>",
        "*{font-weight:normal; color:rgba(255, 0, 0, .5); /* ignored */}",
    );
    assert_eq!(s["display"], "block");
    assert_eq!(s["font-size"], "32px");
    assert_eq!(s["font-weight"], "400");
    assert_eq!(s["color"], "#ff000080");
}

#[test]
#[ignore = "requires local WPT checkout"]
fn wpt_specificity_colors() {
    let path = std::env::var("WPT").unwrap_or_else(|_| "../LuchEngine/resources/wpt".into());
    for n in [1, 2, 3, 4, 7] {
        let file = format!("{path}/css/CSS2/cascade/specificity-{n:03}.xht");
        let d = parse(&std::fs::read_to_string(&file).unwrap());
        let id = d.by_tag("div").last().unwrap();
        assert_eq!(compute(&d, &[])[&id]["color"], "#008000", "{file}");
    }
}

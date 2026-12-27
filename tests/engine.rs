use openbss::{Kind, Token, parse, tokenize};

#[test]
fn implicit_structure_and_parents() {
    let d = parse("<!doctype html><title>A &amp; B</title><P ID='x' id=y>Привет <b>мир</b><p>ещё");
    let first = d.get_element_by_id("x").unwrap();
    assert_eq!(d.text_content(first), "Привет мир");
    assert_eq!(d.by_tag("p").count(), 2);
    assert_eq!(d.node(first).parent, d.by_tag("body").next());
    let head = d.by_tag("head").next().unwrap();
    assert_eq!(d.text_content(head), "A & B");
    for (id, _) in d.walk(d.root()) {
        for child in &d.node(id).children {
            assert_eq!(d.node(*child).parent, Some(id));
        }
    }
}

#[test]
fn raw_text_and_references() {
    let d = parse("<script>if(a<b) x='&amp;'</SCRIPT><textarea><b>&copy; &#x1f680;</textarea>");
    assert_eq!(d.by_tag("b").count(), 0);
    assert_eq!(d.text_content(d.root()), "if(a<b) x='&amp;'<b>© 🚀");
    assert_eq!(
        tokenize("&notit; &#128; &#0;"),
        [Token::Text("¬it; € �".into())]
    );
}

#[test]
fn nested_lists_and_void_elements() {
    let d = parse("<ul><li id=a>A<img><ul><li>B</ul><li>C</ul>");
    assert_eq!(d.text_content(d.get_element_by_id("a").unwrap()), "AB");
    assert!(d.node(d.by_tag("img").next().unwrap()).children.is_empty());
    assert_eq!(d.by_tag("li").count(), 3);
}

#[test]
fn malformed_and_deep() {
    let d = parse(&format!("{}OK<!-- unfinished", "<div>".repeat(5000)));
    assert_eq!(d.text_content(d.root()), "OK");
    assert!(
        matches!(&d.node(d.walk(d.root()).last().unwrap().0).kind,Kind::Comment(s) if s==" unfinished")
    );
    assert!(tokenize("<a f='missing").is_empty());
}

use openbss::{
    events::Action,
    net::{Loader, Source},
    paint::Page,
};

#[test]
fn reading_list_survives_resize_and_handles_form_in_place() {
    let source = Source::inline(include_str!("../examples/interactive.html"));
    let loaded = Loader::default().load(source, &|| false).unwrap();
    let mut page = Page::from_loaded_at(loaded, &[], 800., 600.);
    let book = page.doc.get_element_by_id("book").unwrap();
    let status = page.doc.get_element_by_id("status").unwrap();
    let toggle = page.doc.get_element_by_id("toggle").unwrap();
    let input = page.doc.query_selector("form > input").unwrap();
    let wide = page.layout(800., 600.);
    let rect = wide.element_rect(toggle).unwrap();
    let hit = page
        .hit_test(
            &wide,
            rect.x + rect.width / 2.,
            rect.y + rect.height / 2.,
            0.,
        )
        .unwrap();
    let click = page.interact(Action::Click(hit));
    assert!(click.changed && click.error.is_none(), "{click:?}");
    let mobile = page.reflow(360., 640.);
    assert_eq!(page.doc.text_content(status), "Прочитано");
    assert_eq!(page.styles[&book]["background-color"], "#daf4e5");
    let rect = mobile.element_rect(input).unwrap();
    assert!(rect.x >= 0. && rect.x + rect.width <= 360.);
    let hit = page
        .hit_test(&mobile, rect.x + 5., rect.y + 5., 0.)
        .unwrap();
    assert_eq!(hit, input);
    page.interact(Action::Click(hit));
    for c in "Новая книга".chars() {
        page.interact(Action::Character(c));
    }
    let submit = page.interact(Action::Enter);
    assert!(
        submit.error.is_none() && submit.navigate.is_none(),
        "{submit:?}"
    );
    assert!(submit.events.iter().any(|event| event.name == "submit"));
    let tree = page.reflow(360., 640.);
    assert_eq!(page.doc.text_content(book), "Новая книга");
    assert_eq!(page.doc.text_content(status), "В планах");
    assert_eq!(page.doc.node(input).attr("value"), Some(""));
    assert_eq!(page.styles[&book]["background-color"], "#eaf0fb");
    assert_eq!(page.raster(&tree).unwrap().width(), 360);
    assert!(page.script_messages().is_empty());
}

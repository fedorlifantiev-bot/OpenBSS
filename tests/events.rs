use openbss::{events::Action, paint::Page, parse};

#[test]
fn links_hit_testing_and_clipping() {
    let mut page = Page::new(
        parse(
            "<base href='https://example.org/a/b/'><body style='margin:0'><div style='height:10px;overflow:hidden'><a href='../test'><b>hello</b></a></div><button style='position:fixed;top:30px;left:0'>go</button>",
        ),
        &[],
        None,
    );
    let tree = page.layout(300., 100.);
    let hit = page.hit_test(&tree, 3., 3., 0.).unwrap();
    assert_eq!(page.doc.node(hit).tag(), Some("b"));
    assert_eq!(
        page.interact(Action::Click(hit)).navigate.unwrap().as_str(),
        "https://example.org/a/test"
    );
    assert_ne!(page.hit_test(&tree, 3., 15., 0.), Some(hit));
    let fixed = page.hit_test(&tree, 3., 35., 75.).unwrap();
    assert_eq!(page.doc.node(fixed).tag(), Some("button"));
}

#[test]
fn keyboard_radio_change_and_get_submission() {
    let mut page = Page::new(
        parse(
            "<form action='https://example.org/find'><input name=q maxlength=3><input type=radio name=a value=1 checked><input id=r type=radio name=a value=2><input id=c type=checkbox name=c><select name=sort id=s><option value=old>Old<option value=new>New</select><input disabled name=skip><button id=b>Go</button></form>",
        ),
        &[],
        None,
    );
    page.interact(Action::Tab { backwards: false });
    for ch in ['Я', ' ', 'a', 'b'] {
        page.interact(Action::Character(ch));
    }
    let r = page.doc.get_element_by_id("r").unwrap();
    let update = page.interact(Action::Click(r));
    assert_eq!(
        update.events.iter().map(|e| e.name).collect::<Vec<_>>(),
        ["change", "click", "change"]
    );
    for id in ["c", "s"] {
        page.interact(Action::Click(page.doc.get_element_by_id(id).unwrap()));
    }
    let submit = page.interact(Action::Click(page.doc.get_element_by_id("b").unwrap()));
    assert_eq!(submit.events.last().unwrap().name, "submit");
    assert_eq!(
        submit.navigate.unwrap().as_str(),
        "https://example.org/find?q=%D0%AF+a&a=2&c=on&sort=new"
    );
    let tree = page.reflow(600., 400.);
    assert!(tree.dump(&page.doc).contains("New"));
}

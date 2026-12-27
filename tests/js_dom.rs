use openbss::{events::Action, paint::Page, parse};

#[test]
fn script_updates_dom_cascade_and_handler_state() {
    let mut page = Page::new(
        parse(
            r#"<style>.active{width:120px}</style>
        <section><p id='out'>old</p></section><button id='b'>Go</button>
        <script>
        const out=document.querySelector('section > #out');
        out.textContent='ready';out.setAttribute('data-test','yes');
        let n=0; document.getElementById('b').addEventListener('click', e=>{
        n++;out.textContent=e.target.id + n;out.classList.add('active');out.style.backgroundColor='red';
        });
        </script>"#,
        ),
        &[],
        None,
    );
    let out = page.doc.get_element_by_id("out").unwrap();
    assert!(
        page.script_messages().is_empty(),
        "{:?}",
        page.script_messages()
    );
    assert_eq!(page.doc.text_content(out), "ready");
    assert_eq!(page.doc.node(out).attr("data-test"), Some("yes"));
    let b = page.doc.get_element_by_id("b").unwrap();
    for _ in 0..2 {
        let result = page.interact(Action::Click(b));
        assert!(result.error.is_none(), "{result:?}");
        assert!(result.changed);
    }
    let tree = page.reflow(320., 240.);
    assert_eq!(page.doc.text_content(out), "b2");
    assert_eq!(tree.element_rect(out).unwrap().width, 120.);
    assert_eq!(page.styles[&out]["background-color"], "#ff0000");
}

#[test]
fn prevent_default_change_and_inline_event() {
    let mut page = Page::new(
        parse(
            "<form action='https://example.org/'><input type=checkbox onchange='document.body.setAttribute(\"data-v\", this.checked)'><button><b>send</b></button></form><script>document.querySelector('form').onsubmit=function(e){e.preventDefault();document.body.className=e.type;};</script>",
        ),
        &[],
        None,
    );
    let check = page.doc.by_tag("input").next().unwrap();
    let body = page.doc.by_tag("body").next().unwrap();
    page.interact(Action::Click(check));
    assert_eq!(page.doc.node(body).attr("data-v"), Some("true"));
    let button = page.doc.by_tag("b").next().unwrap();
    let update = page.interact(Action::Click(button));
    assert!(update.navigate.is_none());
    assert_eq!(page.doc.node(body).attr("class"), Some("submit"));
}

#[test]
fn broken_or_runaway_script_does_not_remove_page() {
    let mut page = Page::new(
        parse(
            "<script type='application/json'>{}</script><script>missing();</script><button onclick='while(true){}'>Run</button>",
        ),
        &[],
        None,
    );
    assert_eq!(page.script_messages().len(), 1);
    let b = page.doc.by_tag("button").next().unwrap();
    assert!(
        page.interact(Action::Click(b))
            .error
            .unwrap()
            .contains("Лимит")
    );
    assert!(page.reflow(150., 60.).dump(&page.doc).contains("Run"));
}

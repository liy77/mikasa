#[path = "../std/embedded_browser.rs"]
mod adapter;

use adapter::embedded_browser::Page;
use serde_json::{json, Value};
use std::cell::RefCell;

#[test]
fn scoped_click_requires_consent_and_repeats_the_resolved_destination() {
    let calls = RefCell::new(Vec::new());
    let page = Page::attach(4, "https://example.org/".into(), |request: Value| {
        assert_eq!(request["tab"], 4);
        assert_eq!(request["url"], "https://example.org/");
        calls.borrow_mut().push(request["op"].clone());
        Ok(match request["op"].as_str().unwrap() {
            "read" => json!({"text":"Hello"}),
            "resolve" => json!({"href":"https://example.org/info", "document":"11"}),
            "click" => {
                assert_eq!(request["target"], "https://example.org/info");
                assert_eq!(request["document"], "11");
                json!({"clicked":true})
            }
            _ => panic!(),
        })
    })
    .unwrap();
    assert_eq!(page.text().unwrap(), "Hello");
    assert!(page.click_link("", |_| true).is_err());
    assert!(page.click_link("Info", |_| false).is_err());
    page.click_link("Info", |url| url == "https://example.org/info")
        .unwrap();
    assert_eq!(*calls.borrow(), vec!["read", "resolve", "resolve", "click"]);
}

#[test]
fn controls_bind_the_document_and_never_send_a_value_before_consent() {
    let calls = RefCell::new(Vec::new());
    let page = Page::attach(3, "https://example.org/".into(), |r: Value| {
        calls.borrow_mut().push(r["op"].clone());
        Ok(match r["op"].as_str().unwrap() {
            "identify" => {
                assert_eq!(r["target"], "fill");
                assert!(!r.to_string().contains("Ana"));
                json!({"label":"Name","document":"D1","token":"T"})
            }
            "fill" => {
                assert_eq!(r["document"], "D1");
                let v: Value = serde_json::from_str(r["target"].as_str().unwrap()).unwrap();
                assert_eq!(v, json!({"token":"T","value":"Ana"}));
                json!({"result":"filled"})
            }
            "scroll" => json!({"result":"scrolled"}),
            _ => panic!(),
        })
    })
    .unwrap();
    assert!(page.interact("fill", "Name", "Ana", |_| false).is_err());
    assert_eq!(
        page.interact("fill", "Name", "Ana", |label| label == "Name")
            .unwrap(),
        "filled"
    );
    assert_eq!(
        page.interact("scroll", "up", "", |_| false).unwrap(),
        "scrolled"
    );
    assert!(page.interact("scroll", "diagonal", "", |_| true).is_err());
    assert!(page.interact("press", "button", "bad", |_| true).is_err());
    assert_eq!(
        *calls.borrow(),
        vec!["identify", "identify", "fill", "scroll"]
    );
}

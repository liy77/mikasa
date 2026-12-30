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

use __mikasa_browser_host::State;
use std::sync::{Arc, Mutex};
type BrowserHost = Arc<Mutex<State>>;
#[derive(Clone)]
pub struct Browser {
    host: BrowserHost,
    handle: i64,
}
#[allow(non_snake_case)]
impl Browser {
    pub fn valid(&self) -> bool {
        self.host.lock().unwrap().info(self.handle, 0, 1) == 1
    }
    pub fn status(&self) -> i64 {
        self.host.lock().unwrap().info(self.handle, 0, 0)
    }
    pub fn error(&self) -> String {
        self.host
            .lock()
            .unwrap()
            .text(self.handle, 0)
            .unwrap_or_default()
    }
    pub fn close(&self, timeout: i64) -> i64 {
        self.host.lock().unwrap().close(self.handle, 0, timeout)
    }
    pub fn launch(executable: &str) -> Self {
        Self::launch_with_options(executable, true, 10_000)
    }
    pub fn launch_with_options(executable: &str, headless: bool, timeout: i64) -> Self {
        let mut host = State::default();
        let handle = host.launch(executable, headless, timeout);
        Self {
            host: Arc::new(Mutex::new(host)),
            handle,
        }
    }
    pub fn new_page(&self, timeout: i64) -> Page {
        let handle = self.host.lock().unwrap().new_page(self.handle, timeout);
        Page {
            host: self.host.clone(),
            handle,
        }
    }
}
#[derive(Clone)]
pub struct Page {
    host: BrowserHost,
    handle: i64,
}
#[allow(non_snake_case)]
impl Page {
    pub fn valid(&self) -> bool {
        self.host.lock().unwrap().info(self.handle, 1, 1) == 1
    }
    pub fn status(&self) -> i64 {
        self.host.lock().unwrap().info(self.handle, 1, 0)
    }
    pub fn error(&self) -> String {
        self.host
            .lock()
            .unwrap()
            .text(self.handle, 1)
            .unwrap_or_default()
    }
    pub fn close(&self, timeout: i64) -> i64 {
        self.host.lock().unwrap().close(self.handle, 1, timeout)
    }
    pub fn locator(&self, selector: &str) -> Locator {
        let handle = self.host.lock().unwrap().locator(self.handle, selector);
        Locator {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn navigate(&self, url: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 0, url, "", timeout)
    }
    pub fn wait_for_selector(&self, selector: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 1, selector, "", timeout)
    }
    pub fn click(&self, selector: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 2, selector, "", timeout)
    }
    pub fn hover(&self, selector: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 6, selector, "", timeout)
    }
    pub fn focus(&self, selector: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 7, selector, "", timeout)
    }
    pub fn scroll_into_view(&self, selector: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 8, selector, "", timeout)
    }
    pub fn type_text(&self, selector: &str, text: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 3, selector, text, timeout)
    }
    pub fn fill(&self, selector: &str, text: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 4, selector, text, timeout)
    }
    pub fn screenshot(&self, path: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 5, path, "", timeout)
    }
    pub fn text(&self, selector: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 10, selector, "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn count(&self, selector: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 15, selector, "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn all_text_contents(&self, selector: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 16, selector, "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn input_value(&self, selector: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 17, selector, "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn is_visible(&self, selector: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 18, selector, "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn attribute(&self, selector: &str, name: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 11, selector, name, timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn title(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 12, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn evaluate(&self, expression: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 13, expression, "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn url(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 14, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
}
#[derive(Clone)]
pub struct Locator {
    host: BrowserHost,
    handle: i64,
}
#[allow(non_snake_case)]
impl Locator {
    pub fn valid(&self) -> bool {
        self.host.lock().unwrap().info(self.handle, 2, 1) == 1
    }
    pub fn status(&self) -> i64 {
        self.host.lock().unwrap().info(self.handle, 2, 0)
    }
    pub fn error(&self) -> String {
        self.host
            .lock()
            .unwrap()
            .text(self.handle, 1)
            .unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        self.host.lock().unwrap().close(self.handle, 2, 1000)
    }
    pub fn wait_for_selector(&self, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 1, "", "", timeout)
    }
    pub fn click(&self, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 2, "", "", timeout)
    }
    pub fn hover(&self, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 6, "", "", timeout)
    }
    pub fn focus(&self, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 7, "", "", timeout)
    }
    pub fn scroll_into_view(&self, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 8, "", "", timeout)
    }
    pub fn type_text(&self, text: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 3, "", text, timeout)
    }
    pub fn fill(&self, text: &str, timeout: i64) -> i64 {
        self.host
            .lock()
            .unwrap()
            .action(self.handle, 4, "", text, timeout)
    }
    pub fn text(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 10, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn count(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 15, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn all_text_contents(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 16, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn input_value(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 17, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn is_visible(&self, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 18, "", "", timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
    pub fn attribute(&self, name: &str, timeout: i64) -> BrowserValue {
        let handle = self
            .host
            .lock()
            .unwrap()
            .value(self.handle, 11, "", name, timeout);
        BrowserValue {
            host: self.host.clone(),
            handle,
        }
    }
}
#[derive(Clone)]
pub struct BrowserValue {
    host: BrowserHost,
    handle: i64,
}
#[allow(non_snake_case)]
impl BrowserValue {
    pub fn valid(&self) -> bool {
        self.host.lock().unwrap().info(self.handle, 3, 1) == 1
    }
    pub fn status(&self) -> i64 {
        self.host.lock().unwrap().info(self.handle, 3, 0)
    }
    pub fn error(&self) -> String {
        self.host
            .lock()
            .unwrap()
            .text(self.handle, 2)
            .unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        self.host.lock().unwrap().close(self.handle, 3, 1000)
    }
    pub fn text(&self) -> String {
        self.host
            .lock()
            .unwrap()
            .text(self.handle, 3)
            .unwrap_or_default()
    }
    pub fn json(&self) -> String {
        self.host
            .lock()
            .unwrap()
            .text(self.handle, 4)
            .unwrap_or_default()
    }
}

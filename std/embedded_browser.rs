/// @browser Rust host adapter for a page owned by the embedder.
/// No browser discovery, OS input, script evaluation or launch fallback.
pub mod embedded_browser {
    use serde_json::{json, Value};
    pub struct Page<F> {
        tab: i64,
        url: String,
        transport: F,
    }
    impl<F: Fn(Value) -> Result<Value, String>> Page<F> {
        pub fn attach(tab: i64, url: String, transport: F) -> Result<Self, String> {
            if tab <= 0 || !url.starts_with("https://") {
                return Err("Expected an HTTPS tab".into());
            }
            Ok(Self {
                tab,
                url,
                transport,
            })
        }
        fn request(
            &self,
            op: &str,
            name: &str,
            target: &str,
            document: &str,
        ) -> Result<Value, String> {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?;
            let r = (self.transport)(
                json!({"do":"dock","op":op,"name":name,"target":target,"document":document,
                "tab":self.tab,"url":self.url,"expires":now.as_millis() as u64+3000}),
            )?;
            if let Some(error) = r["error"].as_str() {
                return Err(error.to_owned());
            }
            Ok(r)
        }
        pub fn text(&self) -> Result<String, String> {
            self.request("read", "", "", "")?["text"]
                .as_str()
                .map(str::to_owned)
                .ok_or("Missing text".into())
        }
        /// Dispatch a bounded operation in the selected document. The host sees
        /// the resolved label before allowing a mutation. Never retry a click.
        pub fn interact(
            &self,
            op: &str,
            name: &str,
            value: &str,
            approve: impl FnOnce(&str) -> bool,
        ) -> Result<String, String> {
            if op == "scroll"
                && matches!(name, "up" | "down" | "top" | "bottom")
                && value.is_empty()
            {
                return self.request("scroll", name, "", "")?["result"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("Scroll not acknowledged".into());
            }
            if !matches!(op, "press" | "fill")
                || name.trim().is_empty()
                || name.len() > 200
                || value.len() > 1024
                || (op == "fill") != !value.is_empty()
                || name.chars().chain(value.chars()).any(char::is_control)
            {
                return Err("Invalid browser action".into());
            }
            let r = self.request("identify", name, op, "")?;
            let doc = r["document"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing document")?;
            let token = r["token"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing control")?;
            let label = r["label"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 240 && !s.chars().any(char::is_control))
                .ok_or("Invalid label")?;
            if !approve(label) {
                return Err("Action declined".into());
            }
            let target = json!({"token":token,"value":value}).to_string();
            self.request(op, name, &target, doc)?["result"]
                .as_str()
                .map(str::to_owned)
                .ok_or("Action not acknowledged".into())
        }
        pub fn click_link(
            &self,
            name: &str,
            approve: impl FnOnce(&str) -> bool,
        ) -> Result<(), String> {
            if name.trim().is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
                return Err("Invalid link name".into());
            }
            let r = self.request("resolve", name, "", "")?;
            let url = r["href"]
                .as_str()
                .filter(|s| s.starts_with("https://"))
                .ok_or("Invalid link")?;
            let doc = r["document"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing document")?;
            if !approve(url) {
                return Err("Link not approved".into());
            }
            if self.request("click", name, url, doc)?["clicked"] != true {
                return Err("Click not acknowledged".into());
            }
            Ok(())
        }
    }
}

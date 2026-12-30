# Browser automation — `@browser`

[Português (Brasil)](../pt-br/native-browser.md)

Control an explicitly installed Chromium-based browser from Mikasa using a native Rust Chrome DevTools Protocol (CDP) connection. No Node, Playwright process, remote debugging service, browser download, or existing browser profile is required. Chromium, Chrome and Edge are supported when installed and compatible with CDP. Via CDP, Firefox, WebKit, Playwright-specific selectors and full browser-context parity are not implemented.

The Rust host of `@browser` also exposes `embedded_browser::Page::attach(tab, url, transport)` for applications that own a web view. Supply a private transport that verifies the selected document and implements read, resolve and click. The host supplies an approval callback for each link. This adapter does not launch Firefox or attach to personal profiles.

```mikasa
import { Browser, Page, Locator, BrowserValue } from @browser

func main() {
    browser = Browser::launch("edge")
    if !browser.valid() {
        println(browser.error())
        return
    }

    page = browser.new_page(5000)
    if page.navigate("https://example.com", 10000) == 0 {
        heading = page.locator("h1")
        result = heading.text(5000)
        if result.valid() { println(result.text()) }
        result.close()
        heading.close()
        page.screenshot("example.png", 5000)
    }
    page.close(5000)
    browser.close(5000)
}
```

Choose `"chrome"`, `"chromium"`, `"edge"`, a trusted browser command found on an absolute PATH entry, or an explicit absolute executable path. `Browser::launch` defaults to headless with a 10-second startup deadline. `Browser::launch_with_options(executable, headless, timeout)` can open a visible **new, isolated** browser. It never attaches to a currently signed-in browser.

## API

* **Browser**: `launch`, `launch_with_options`, `valid`, `status`, `error`, `new_page(timeout)`, `close(timeout)`.
* **Page**: `navigate(url, timeout)`, `wait_for_selector(css, timeout)`, `click(css, timeout)`, `type_text(css, text, timeout)`, `fill(css, text, timeout)`, `text(css, timeout)`, `attribute(css, name, timeout)`, `title(timeout)`, `url(timeout)`, `evaluate(expression, timeout)`, `screenshot(path, timeout)`, `locator(css)`, `close(timeout)`, `valid/status/error`.
* **Locator**: `wait_for_selector(timeout)`, `click(timeout)`, `type_text(text, timeout)`, `fill(text, timeout)`, `text(timeout)`, `attribute(name, timeout)`, `close()`, `valid/status/error`.
* **BrowserValue**: `valid()`, `status()`, `error()`, `text()` (string or serialized JSON), `json()` (serialized JSON), `close()`. Value types must be JSON-transferable; remote JS objects are not exposed.

Actions return zero on success, negative status on failure. Timeouts are milliseconds, 1–60,000. CSS waits detect DOM attachment, not all Playwright actionability conditions; clicks use real CDP pointer events, text entry uses browser input, and fill selects current editable text first. `evaluate` executes explicitly supplied JavaScript in the page: only use trusted code. Navigation accepts HTTP, HTTPS and about:blank. Screenshots are PNG of the current viewport and create a new file, never overwrite an existing path. Relative paths are relative to the project when started through Mikasa.

The host owns a unique temporary browser profile, validates its loopback CDP endpoint, bounds request/response sizes and handles, closes only its own browser and deletes only its own profile. It does not bypass the browser sandbox. It requires the installed browser to be runnable on the host. Supported execution paths are VM, checked/owned VM, hosted native AOT (`mikasa run --services`), generated Rust, and optional JIT when compiled with support. Freestanding AOT cannot automate a browser without a host service.

## Form and result handling

Once a Page is open on your web app, use independent locators for controls and read the result only when its status indicates success:

```mikasa
name = page.locator("#name")
submit = page.locator("button[type=submit]")
if name.wait_for_selector(5000) == 0 {
    if name.fill("Mikasa", 5000) == 0 {
        submit.click(5000)
    }
}
message = page.text("#message", 5000)
if message.valid() { println(message.text()) }
else { println(message.error()) }
message.close()
name.close()
submit.close()

metric = page.evaluate("({width: innerWidth, height: innerHeight})", 5000)
if metric.valid() { println(metric.json()) }
metric.close()
```

An attribute not present is JSON `null`; do not confuse it with a failed operation. An undefined JavaScript result also maps to JSON null. Values such as BigInt or Infinity that cannot be represented by JSON fail explicitly. Handles are bounded per service: up to eight browser instances, 64 pages, 1,024 locators and 1,024 value objects; close results and locators when no longer needed. Returned JSON is capped at 64 KiB, CDP messages at 16 MiB, and screenshots use the native browser viewport.

| Status | Meaning |
|---|---|
| 0 | Action succeeded |
| -1 | Invalid argument or timeout |
| -2 | Browser executable not found |
| -3 | Executable permission denied |
| -5 | Process/file/network I/O failure |
| -7 | Closed or invalid handle |
| -8 | Deadline exceeded |
| -9 | Resource/size limit |
| -12 | CDP, DOM or JavaScript error |

A failed launch preserves its error on the Browser object so you can inspect it and close it. If `new_page` fails, inspect the owning browser's error. If a page action fails, inspect `page.error()`; a query result reports its own error. A timeout or closed connection is not permission to retry a state-changing click blindly.

Navigation timeout diagnostics include the CDP stage (for example `Page.navigate`, top-level loader or `document.readyState`) and elapsed milliseconds. A navigation may have reached the server even when the deadline expires; inspect the page or error before deciding whether to start another navigation.

## DOM controls and snapshots

Page and Locator support `hover`, `focus` and `scroll_into_view` with a timeout in milliseconds. Pass the CSS selector first on Page. Use `count`, `all_text_contents`, `input_value` and `is_visible` for immediate BrowserValue snapshots. Read `.json()` and call `.close()` on each result. Missing matches yield 0, [], null and false respectively. Visibility checks layout and CSS visibility, without testing overlap or opacity. Use `wait_for_selector` first for dynamic content. Batch text reads use a single browser command and share the 64 KiB result limit.

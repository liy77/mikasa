#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]


// Programmatic Mocida host binding shared by Astra and generated Rust.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
// Validated programmatic properties for actual MUI runtime controls. No raw
// source, expressions, callbacks or property identifiers enter from the caller.
use serde_json::{Map, Value};
use std::fmt::Write as _;

fn widget_kind(kind: &str, container: bool) -> bool {
    if container {
        matches!(
            kind,
            "Stack"
                | "HStack"
                | "VStack"
                | "ZStack"
                | "Grid"
                | "Scroll"
                | "ListView"
                | "GridView"
                | "Rectangle"
                | "Glass"
                | "Dialog"
                | "Popup"
                | "TabBar"
                | "SegmentedControl"
                | "NavBar"
        )
    } else {
        matches!(
            kind,
            "Text"
                | "Button"
                | "Input"
                | "TextArea"
                | "Checkbox"
                | "RadioButton"
                | "Switch"
                | "Slider"
                | "ProgressBar"
                | "Spinner"
                | "Image"
                | "Icon"
                | "Spacer"
                | "Divider"
                | "Link"
                | "Video"
                | "WebView"
                | "Rectangle"
                | "TabItem"
                | "Segment"
                | "NavItem"
        )
    }
}
fn is_stack(kind: &str) -> bool {
    matches!(kind, "Stack" | "HStack" | "VStack" | "ZStack")
}
fn inset_prop(name: &str, base: &str) -> bool {
    name.strip_prefix(base)
        .is_some_and(|suffix| matches!(suffix, "X" | "Y" | "Top" | "Right" | "Bottom" | "Left"))
}
fn allowed(kind: &str, name: &str) -> bool {
    // Tab/segment declaration children are consumed by their parent rather
    // than going through build_element; don't advertise generic widget FX.
    if matches!(kind, "TabItem" | "Segment" | "NavItem") {
        return matches!(name, "id" | "width" | "height" | "x" | "y" | "opacity")
            || match kind {
                "TabItem" | "Segment" => matches!(name, "symbol" | "icon"),
                _ => name == "value",
            };
    }
    // Specialized rectangle, stack and text gradient paths use two stops.
    if matches!(name, "colors" | "gradientMid")
        && (kind == "Rectangle" || kind == "Text" || is_stack(kind))
    {
        return false;
    }

    // These are actual shared MUI placement/layout properties. Some native
    // desktop preflight profiles reject advanced properties rather than
    // approximating them; the builder does not select a renderer backend.
    if matches!(
        name,
        "id" | "width"
            | "height"
            | "x"
            | "y"
            | "opacity"
            | "anchor"
            | "align"
            | "margin"
            | "minWidth"
            | "maxWidth"
            | "minHeight"
            | "maxHeight"
            | "aspectRatio"
            | "flexGrow"
            | "flexShrink"
            | "grow"
            | "shrink"
            | "position"
            | "top"
            | "right"
            | "bottom"
            | "left"
            | "colSpan"
            | "rowSpan"
            | "gridColumnSpan"
            | "gridRowSpan"
            | "propagatingEvents"
            | "overflow"
            | "overflowClip"
            | "clipRadius"
            | "scale"
            | "scaleX"
            | "scaleY"
            | "translateX"
            | "translateY"
            | "transformOriginX"
            | "transformOriginY"
            | "blendMode"
            | "hoverOpacity"
            | "hoverScale"
            | "focusRingColor"
            | "focusRingWidth"
            | "transitionMs"
            | "transitionEase"
            | "animateIn"
            | "fadeIn"
            | "fadeOut"
            | "backdropBlur"
            | "filterBlur"
            | "sheen"
            | "reflect"
            | "reflectHeight"
            | "reflectOpacity"
            | "gradientFrom"
            | "gradientTo"
            | "gradientMid"
            | "gradientDir"
            | "colors"
    ) || inset_prop(name, "margin")
        || ((is_stack(kind)
            || matches!(kind, "Rectangle" | "Grid" | "Text" | "Input" | "TextArea"))
            && inset_prop(name, "padding"))
    {
        return true;
    }
    match kind {
        "Stack" | "HStack" | "VStack" | "ZStack" => matches!(
            name,
            "orientation"
                | "gap"
                | "spacing"
                | "padding"
                | "alignment"
                | "freeLayout"
                | "background"
                | "radius"
                | "borderColor"
                | "borderWidth"
                | "align"
                | "justify"
                | "wrap"
                | "rowGap"
                | "columnGap"
                | "paddingLeft"
                | "paddingRight"
                | "paddingTop"
                | "paddingBottom"
        ),
        "Rectangle" => matches!(
            name,
            "background"
                | "fill"
                | "color"
                | "radius"
                | "radiusTL"
                | "radiusTR"
                | "radiusBL"
                | "radiusBR"
                | "borderColor"
                | "borderWidth"
                | "borderTopWidth"
                | "borderRightWidth"
                | "borderBottomWidth"
                | "borderLeftWidth"
                | "borderStyle"
                | "padding"
                | "gap"
                | "visible"
                | "zIndex"
        ),
        "Popup" => matches!(
            name,
            "background"
                | "radius"
                | "borderColor"
                | "borderWidth"
                | "padding"
                | "gap"
                | "zIndex"
                | "visible"
        ),
        "Glass" => matches!(
            name,
            "background"
                | "radius"
                | "tint"
                | "tintOpacity"
                | "blur"
                | "refraction"
                | "noise"
                | "padding"
                | "gap"
                | "orientation"
                | "align"
                | "justify"
                | "visible"
        ),
        "Dialog" => matches!(
            name,
            "cardWidth"
                | "cardHeight"
                | "cardColor"
                | "backdropColor"
                | "radius"
                | "dismissOnBackdrop"
                | "visible"
        ),
        "Grid" => matches!(name, "columns" | "gap" | "cellHeight" | "padding"),
        "Scroll" => matches!(
            name,
            "direction"
                | "gap"
                | "wheelSpeed"
                | "dragScroll"
                | "scrollbar"
                | "scrollbarColor"
                | "scrollbarTrackColor"
                | "scrollbarWidth"
        ),
        "ListView" => name == "itemHeight",
        "GridView" => matches!(name, "columns" | "cellWidth" | "cellHeight"),
        "Text" => matches!(
            name,
            "size"
                | "fontSize"
                | "color"
                | "fontFamily"
                | "weight"
                | "textAlign"
                | "hAlign"
                | "vAlign"
                | "wrap"
                | "lineHeight"
                | "visibleChars"
                | "padding"
                | "bold"
                | "italic"
                | "underline"
                | "strikethrough"
        ),
        "Button" => matches!(
            name,
            "size"
                | "fontSize"
                | "background"
                | "hoverBackground"
                | "textColor"
                | "radius"
                | "borderWidth"
                | "fontFamily"
                | "weight"
                | "textAlign"
                | "bold"
                | "italic"
                | "underline"
                | "strikethrough"
                | "enabled"
                | "cursor"
        ),
        "Input" => matches!(
            name,
            "value"
                | "placeholder"
                | "size"
                | "fontSize"
                | "fontFamily"
                | "background"
                | "textColor"
                | "placeholderColor"
                | "caretColor"
                | "selectionColor"
                | "borderColor"
                | "borderColorFocused"
                | "borderWidth"
                | "radius"
                | "padding"
                | "maxLength"
                | "password"
                | "autofocus"
        ),
        "TextArea" => matches!(
            name,
            "value"
                | "placeholder"
                | "size"
                | "fontSize"
                | "fontFamily"
                | "background"
                | "textColor"
                | "selectionColor"
                | "borderColor"
                | "borderWidth"
                | "radius"
                | "padding"
                | "maxLength"
                | "lineSpacing"
                | "lineNumbers"
                | "cursor"
                | "highlight"
                | "wrap"
        ),
        "Checkbox" => matches!(
            name,
            "value"
                | "size"
                | "background"
                | "checkColor"
                | "borderColor"
                | "borderWidth"
                | "radius"
                | "labelSize"
                | "textColor"
        ),
        "RadioButton" => matches!(
            name,
            "selected"
                | "group"
                | "size"
                | "boxColor"
                | "dotColor"
                | "borderColor"
                | "borderWidth"
                | "labelSize"
                | "textColor"
                | "enabled"
        ),
        "Switch" => matches!(
            name,
            "value"
                | "onColor"
                | "offColor"
                | "knobColor"
                | "borderColor"
                | "borderWidth"
                | "labelSize"
                | "textColor"
        ),
        "Slider" => matches!(
            name,
            "min"
                | "max"
                | "value"
                | "trackColor"
                | "fillColor"
                | "knobColor"
                | "trackHeight"
                | "knobRadius"
        ),
        "ProgressBar" => matches!(
            name,
            "value" | "max" | "trackColor" | "fillColor" | "radius" | "indeterminate"
        ),
        "Spinner" => matches!(name, "radius" | "color" | "thickness" | "speed"),
        "Spacer" => name == "minLength",
        "Divider" => matches!(name, "thickness" | "color" | "background"),
        "Link" => matches!(
            name,
            "href"
                | "size"
                | "fontSize"
                | "color"
                | "textColor"
                | "fontFamily"
                | "weight"
                | "bold"
                | "italic"
                | "underline"
                | "strikethrough"
        ),
        "Video" => matches!(
            name,
            "fillMode" | "radius" | "repeat" | "muted" | "volume" | "autoplay"
        ),
        "WebView" => matches!(name, "url" | "radius" | "borderColor" | "borderWidth"),
        "Image" => matches!(name, "fillMode" | "radius"),
        "Icon" => matches!(name, "glyph" | "fontFamily" | "size" | "tint" | "fallback"),
        "TabBar" | "SegmentedControl" => matches!(
            name,
            "selected"
                | "background"
                | "selectedColor"
                | "selectedBackground"
                | "textColor"
                | "selectedTextColor"
                | "borderColor"
                | "borderWidth"
                | "radius"
                | "iconSize"
                | "fontSize"
        ),
        "NavBar" => matches!(
            name,
            "brand"
                | "selected"
                | "background"
                | "titleColor"
                | "textColor"
                | "selectedTextColor"
                | "fontSize"
                | "brandSize"
                | "fontFamily"
                | "borderColor"
                | "borderWidth"
        ),
        "TabItem" | "Segment" => matches!(name, "symbol" | "icon"),
        "NavItem" => name == "value",
        _ => false,
    }
}
fn asset(s: &str) -> Option<String> {
    let path = std::fs::canonicalize(s).ok()?;
    if !path.is_file() {
        return None;
    }
    Some(
        path.to_str()?
            .trim_start_matches(r"\\?\")
            .replace('\\', "/"),
    )
}
fn anchor_token(value: &str) -> bool {
    matches!(
        value,
        "center"
            | "middle"
            | "top"
            | "bottom"
            | "left"
            | "right"
            | "topLeft"
            | "topCenter"
            | "topRight"
            | "centerLeft"
            | "centerRight"
            | "bottomLeft"
            | "bottomCenter"
            | "bottomRight"
    )
}
fn enum_token(kind: &str, name: &str, value: &str) -> bool {
    match name {
        "orientation" => matches!(value, "horizontal" | "vertical"),
        "direction" => matches!(value, "horizontal" | "vertical" | "both"),
        "anchor" => anchor_token(value),
        "alignment" | "align" if kind == "ZStack" => {
            anchor_token(value)
                || matches!(
                    value,
                    "topLeading"
                        | "topTrailing"
                        | "bottomLeading"
                        | "bottomTrailing"
                        | "leading"
                        | "trailing"
                )
        }
        "align" | "alignment" if is_stack(kind) || kind == "Glass" => matches!(
            value,
            "start"
                | "center"
                | "end"
                | "stretch"
                | "left"
                | "right"
                | "top"
                | "bottom"
                | "leading"
                | "trailing"
                | "middle"
        ),
        "align" => matches!(
            value,
            "start" | "center" | "end" | "left" | "right" | "top" | "bottom" | "middle"
        ),
        "position" => matches!(value, "absolute" | "fixed" | "sticky"),
        "overflow" => matches!(value, "hidden" | "clip"),
        "blendMode" => matches!(value, "normal" | "add" | "multiply" | "screen"),
        "gradientDir" if kind == "Text" => matches!(
            value,
            "vertical" | "horizontal" | "diagonal" | "diagonalAlt"
        ),
        "gradientDir" => matches!(
            value,
            "vertical" | "horizontal" | "diagonal" | "diagonalAlt" | "radial" | "conic"
        ),
        "borderStyle" => matches!(value, "solid" | "dashed" | "dotted"),
        "hAlign" => matches!(value, "left" | "center" | "right" | "start" | "end"),
        "vAlign" => matches!(value, "top" | "center" | "bottom"),
        "justify" => matches!(value, "start" | "center" | "end" | "spaceBetween"),
        "textAlign" => matches!(value, "left" | "center" | "right"),
        "weight" => matches!(value, "normal" | "bold" | "light" | "medium" | "semibold"),
        "cursor" => matches!(
            value,
            "default" | "pointer" | "text" | "ewResize" | "nsResize" | "move" | "crosshair"
        ),
        "fillMode" => matches!(
            value,
            "none"
                | "stretch"
                | "scale"
                | "tile"
                | "center"
                | "fit"
                | "fitwidth"
                | "fitheight"
                | "cover"
        ),
        _ => false,
    }
}
fn color_prop(name: &str) -> bool {
    name.ends_with("Color")
        || matches!(
            name,
            "color"
                | "background"
                | "hoverBackground"
                | "selectedBackground"
                | "borderColorFocused"
                | "tint"
                | "fill"
                | "gradientFrom"
                | "gradientTo"
                | "gradientMid"
        )
}
fn rgba(value: &Value) -> Option<String> {
    if let Some(n) = value.as_u64().filter(|&n| n <= 0xffffff) {
        return Some(format!("#{n:06x}"));
    }
    let s = value.as_str()?;
    let h = s.strip_prefix('#')?;
    if matches!(h.len(), 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_owned())
    } else {
        None
    }
}
fn render_property(kind: &str, name: &str, value: &Value) -> Option<String> {
    // Only these two expression spellings are emitted unquoted. Do not
    // interpret a general expression or caller-supplied MUI source.
    if matches!(name, "width" | "height") && value.is_string() {
        let token = value.as_str()?;
        return matches!(
            (name, token),
            ("width", "Window.width") | ("height", "Window.height")
        )
        .then(|| token.to_owned());
    }
    if matches!(name, "padding" | "margin") && value.is_array() {
        if name == "padding"
            && !(is_stack(kind)
                || matches!(kind, "Rectangle" | "Grid" | "Text" | "Input" | "TextArea"))
        {
            return None;
        }
        let numbers = value.as_array()?;
        if (1..=4).contains(&numbers.len())
            && numbers
                .iter()
                .all(|n| n.as_f64().is_some_and(|v| (0.0..=256.0).contains(&v)))
        {
            return Some(value.to_string());
        }
        return None;
    }
    if name == "colors" {
        let colors = value.as_array()?;
        if !(2..=4).contains(&colors.len()) {
            return None;
        }
        let tokens = colors.iter().map(rgba).collect::<Option<Vec<_>>>()?;
        return Some(format!("[{}]", tokens.join(", ")));
    }
    if kind == "Text" && name == "wrap" {
        let v = value.as_str()?;
        return matches!(v, "word" | "none" | "char" | "fit" | "ellipsis").then(|| v.to_owned());
    }
    if kind == "TextArea" && name == "wrap" {
        let v = value.as_str()?;
        return matches!(v, "word" | "none" | "char").then(|| v.to_owned());
    }
    if name == "href" || name == "url" {
        let v = value.as_str()?;
        // Transport only explicit web URLs, not file:, shell:, javascript:,
        // or an implicit URL inferred from visible label text.
        let rest = v
            .strip_prefix("https://")
            .or_else(|| v.strip_prefix("http://"))?;
        return (valid(v)
            && !v.chars().any(|c| c.is_whitespace() || c.is_control())
            && !rest.is_empty()
            && !rest.starts_with('/')
            && !rest.starts_with('#'))
        .then(|| quote(v));
    }
    if name == "animateIn" {
        let v = value.as_str()?;
        return matches!(v, "fadeIn" | "popIn" | "slideUp").then(|| quote(v));
    }
    if name == "highlight" {
        let v = value.as_str()?;
        return (valid(v) && v.len() <= 64).then(|| quote(v));
    }
    if color_prop(name) {
        return rgba(value);
    }
    if matches!(
        name,
        "orientation"
            | "direction"
            | "align"
            | "justify"
            | "textAlign"
            | "weight"
            | "cursor"
            | "fillMode"
            | "anchor"
            | "alignment"
            | "position"
            | "overflow"
            | "blendMode"
            | "gradientDir"
            | "borderStyle"
            | "hAlign"
            | "vAlign"
    ) {
        let token = value.as_str()?;
        return enum_token(kind, name, token).then(|| token.to_owned());
    }
    if matches!(
        name,
        "id" | "fontFamily"
            | "placeholder"
            | "group"
            | "glyph"
            | "symbol"
            | "brand"
            | "icon"
            | "fallback"
    ) || name == "value" && matches!(kind, "Input" | "TextArea" | "NavItem")
    {
        let s = value.as_str()?;
        if !valid(s) {
            return None;
        }
        if name == "id"
            && (s.is_empty()
                || s.len() > 128
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
        {
            return None;
        }
        if matches!(name, "icon" | "fallback") {
            return Some(quote(&asset(s)?));
        }
        return Some(quote(s));
    }
    if matches!(
        name,
        "wrap"
            | "dragScroll"
            | "scrollbar"
            | "dismissOnBackdrop"
            | "visible"
            | "enabled"
            | "password"
            | "autofocus"
            | "indeterminate"
            | "lineNumbers"
            | "freeLayout"
            | "propagatingEvents"
            | "overflowClip"
            | "reflect"
            | "bold"
            | "italic"
            | "underline"
            | "strikethrough"
            | "repeat"
            | "muted"
            | "autoplay"
    ) || (matches!(kind, "Checkbox" | "Switch") && name == "value")
        || (kind == "RadioButton" && name == "selected")
    {
        return Some(value.as_bool()?.to_string());
    }
    let n = value.as_f64()?;
    if !n.is_finite() {
        return None;
    }
    let valid = match name {
        "width" | "height" | "cardWidth" | "cardHeight" | "cellWidth" | "cellHeight"
        | "itemHeight" => (1.0..=8192.0).contains(&n),
        "columns" | "colSpan" | "rowSpan" | "gridColumnSpan" | "gridRowSpan" => {
            (1.0..=64.0).contains(&n) && n.fract() == 0.0
        }
        "minWidth" | "maxWidth" | "minHeight" | "maxHeight" => (0.0..=8192.0).contains(&n),
        "aspectRatio" => (0.01..=100.0).contains(&n),
        "scale" | "scaleX" | "scaleY" | "hoverScale" => (0.01..=16.0).contains(&n),
        "translateX" | "translateY" | "top" | "right" | "bottom" | "left" => {
            (-8192.0..=8192.0).contains(&n)
        }
        "transitionMs" | "fadeIn" | "fadeOut" => (0.0..=120000.0).contains(&n) && n.fract() == 0.0,
        "transitionEase" => (0.0..=2.0).contains(&n) && n.fract() == 0.0,
        "visibleChars" => (0.0..=4096.0).contains(&n) && n.fract() == 0.0,
        "lineHeight" => (0.5..=8.0).contains(&n),
        "opacity" | "tintOpacity" | "hoverOpacity" | "reflectOpacity" | "transformOriginX"
        | "transformOriginY" | "volume" => (0.0..=1.0).contains(&n),
        "x" | "y" | "zIndex" => (-8192.0..=8192.0).contains(&n),
        "min" | "max" | "value" => (-1000000.0..=1000000.0).contains(&n),
        "size" | "fontSize" | "labelSize" | "iconSize" => (1.0..=128.0).contains(&n),
        "selected" => (0.0..=63.0).contains(&n) && n.fract() == 0.0,
        "maxLength" => (1.0..=4096.0).contains(&n) && n.fract() == 0.0,
        _ => (0.0..=256.0).contains(&n),
    };
    valid.then(|| value.to_string())
}
fn element_props(kind: &str, props: &str) -> Option<Map<String, Value>> {
    if props.len() > 16384 {
        return None;
    }
    let Value::Object(map) = serde_json::from_str(props).ok()? else {
        return None;
    };
    if map.len() > 32
        || map.iter().any(|(name, value)| {
            name != "eventId"
                && (!allowed(kind, name) || render_property(kind, name, value).is_none())
        })
    {
        return None;
    }
    for (lo, hi) in [("minWidth", "maxWidth"), ("minHeight", "maxHeight")] {
        if let (Some(lo), Some(hi)) = (
            map.get(lo).and_then(Value::as_f64),
            map.get(hi).and_then(Value::as_f64),
        ) {
            if hi > 0.0 && lo > hi {
                return None;
            }
        }
    }
    if ["top", "right", "bottom", "left"]
        .iter()
        .any(|k| map.contains_key(*k))
        && !map.contains_key("position")
    {
        return None;
    }
    if map.contains_key("gradientMid")
        && !(map.contains_key("gradientFrom") && map.contains_key("gradientTo"))
    {
        return None;
    }
    if (kind == "Link" && !map.contains_key("href"))
        || (kind == "WebView" && !map.contains_key("url"))
    {
        return None;
    }
    Some(map)
}
fn content_argument(kind: &str, label: &str) -> Option<String> {
    if !valid(label) {
        return None;
    }
    if matches!(kind, "Image" | "Video") {
        return Some(quote(&asset(label)?));
    }
    if kind == "Icon" && !label.is_empty() {
        return Some(quote(label));
    }
    if matches!(
        kind,
        "Text"
            | "Button"
            | "Link"
            | "Checkbox"
            | "RadioButton"
            | "Switch"
            | "TextArea"
            | "TabItem"
            | "Segment"
            | "NavItem"
    ) {
        return Some(quote(label));
    }
    if kind == "Input" && !label.is_empty() {
        return None;
    }
    label.is_empty().then(String::new)
}
fn prop_string(kind: &str, props: &Map<String, Value>) -> Option<String> {
    let mut out = String::new();
    for (name, value) in props {
        if name == "eventId" {
            continue;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        write!(&mut out, "{name}: {}", render_property(kind, name, value)?).ok()?;
    }
    Some(out)
}

const HANDLE: i64 = -2;
const INVALID: i64 = -3;
const IO: i64 = -1;
const STATE: i64 = -7;
const LIMIT: i64 = -11;
const TIMEOUT: i64 = -12;
const GLASS_UNSUPPORTED: i64 = -13;
const MAX_WAIT: i64 = 120_000;
fn dim(n: i64) -> bool {
    (1..=8192).contains(&n)
}
fn rgb(n: i64) -> bool {
    (0..=0xffffff).contains(&n)
}
fn valid(s: &str) -> bool {
    s.len() <= 4096 && !s.contains('\0')
}

fn quote(s: &str) -> String {
    // MUI byte escapes keep text separate from the generated source.
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\x24"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                use std::fmt::Write as _;
                if (ch as u32) <= 127 {
                    let _ = write!(out, "\\x{:02x}", ch as u32);
                } else {
                    out.push('\u{fffd}');
                }
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
struct WorkDir(PathBuf, Vec<PathBuf>);
impl WorkDir {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..64 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("mikasa-uikit-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path, Vec::new())),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "UIKit directory collision",
        ))
    }
}
impl Drop for WorkDir {
    fn drop(&mut self) {
        // These are the only files we own. Never recursively delete a directory
        // or use a path supplied by the program for cleanup.
        for path in &self.1 {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_file(self.0.join("app.mika"));
        let _ = fs::remove_file(self.0.join("next.mika"));
        let _ = fs::remove_file(self.0.join("capture.png"));
        let _ = fs::remove_dir(&self.0);
    }
}
#[derive(Clone, Debug, PartialEq)]
enum SignalMessage {
    Ready,
    Reply {
        seq: i64,
        status: i64,
        value: i32,
    },
    StringReply {
        seq: i64,
        status: i64,
        value: String,
    },
}
fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
fn decode_hex_utf8(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(2) || hex.len() > 8192 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let nib = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    for pair in bytes.as_chunks::<2>().0 {
        out.push((nib(pair[0])? << 4) | nib(pair[1])?);
    }
    String::from_utf8(out).ok()
}
fn signal_message(line: &str) -> Option<SignalMessage> {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(backend) = line.strip_prefix("__MIKASA_SIGNAL_READY__:1:") {
        let expected = if cfg!(windows) {
            "win32"
        } else if cfg!(target_os = "macos") {
            "appkit"
        } else if cfg!(target_os = "linux") {
            "gtk3"
        } else {
            "none"
        };
        return (backend == expected && expected != "none").then_some(SignalMessage::Ready);
    }
    if let Some(rest) = line.strip_prefix("__MIKASA_SIGNAL_SREPLY__:1:") {
        let mut parts = rest.splitn(3, ':');
        let seq = parts.next()?.parse::<i64>().ok()?;
        let status = parts.next()?.parse::<i64>().ok()?;
        let hex = parts.next()?;
        if seq <= 0 || !matches!(status, -3..=0) || (status != 0 && !hex.is_empty()) {
            return None;
        }
        let value = decode_hex_utf8(hex)?;
        return Some(SignalMessage::StringReply { seq, status, value });
    }
    let mut parts = line.strip_prefix("__MIKASA_SIGNAL_REPLY__:1:")?.split(':');
    let seq = parts.next()?.parse::<i64>().ok()?;
    let status = parts.next()?.parse::<i64>().ok()?;
    let value = parts.next()?.parse::<i32>().ok()?;
    if seq <= 0
        || !matches!(status, -3..=0)
        || parts.next().is_some()
        || (status != 0 && value != 0)
    {
        return None;
    }
    Some(SignalMessage::Reply { seq, status, value })
}
struct SignalPipe {
    stdin: ChildStdin,
    replies: mpsc::Receiver<SignalMessage>,
    next: i64,
}
struct Renderer {
    child: Child,
    dir: WorkDir,
    events: Option<mpsc::Receiver<(u64, i64, i64)>>,
    dropped: Arc<AtomicU64>,
    reader: Option<thread::JoinHandle<()>>,
    signals: Option<SignalPipe>,
    content: Arc<Mutex<Content>>,
    shown: Arc<AtomicU64>,
}
/// Events accepted from the document currently on screen. Each replacement
/// gets a new generation, so a click on the previous content is ignored.
struct Content {
    generation: u64,
    events: BTreeSet<i64>,
    /// The replacement the renderer has not acknowledged yet.
    next: Option<(u64, BTreeSet<i64>)>,
}
fn event_prefix(generation: u64) -> String {
    if generation == 0 {
        "__MIKASA_UI_EVENT__:".into()
    } else {
        format!("__MIKASA_UI_EVENT_{generation}__:")
    }
}
impl Renderer {
    /// Hand a new document to the renderer's hot reload and wait until that
    /// document reports that it is running.
    fn replace(&mut self, source: &str, generation: u64, events: BTreeSet<i64>, ms: i64) -> i64 {
        let path = self.dir.0.join("app.mika");
        let staged = self.dir.0.join("next.mika");
        let Ok(previous) = fs::read(&path) else {
            return IO;
        };
        let publish = |bytes: &[u8]| -> std::io::Result<()> {
            fs::write(&staged, bytes)?;
            fs::rename(&staged, &path)
        };
        match self.content.lock() {
            Ok(mut content) => content.next = Some((generation, events)),
            Err(_) => return IO,
        }
        let mut result = IO;
        if publish(source.as_bytes()).is_ok() {
            let deadline = Instant::now() + Duration::from_millis(ms as u64);
            loop {
                if self.shown.load(Ordering::Acquire) == generation {
                    result = 0;
                    break;
                }
                if !matches!(self.child.try_wait(), Ok(None)) {
                    break;
                }
                if Instant::now() >= deadline {
                    result = TIMEOUT;
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        if result == 0 {
            return 0;
        }
        if let Ok(mut content) = self.content.lock() {
            if content.generation == generation {
                return 0;
            }
            content.next = None;
        }
        let _ = publish(&previous);
        result
    }
    fn request_signal(&mut self, id: i64, value: Option<i32>) -> i64 {
        let Some(pipe) = self.signals.as_mut() else {
            return STATE;
        };
        let Some(seq) = pipe.next.checked_add(1) else {
            return LIMIT;
        };
        pipe.next = seq;
        let line = if let Some(value) = value {
            format!("SET {seq} {id} {value}\n")
        } else {
            format!("GET {seq} {id}\n")
        };
        let reply = if pipe
            .stdin
            .write_all(line.as_bytes())
            .and_then(|_| pipe.stdin.flush())
            .is_ok()
        {
            pipe.replies.recv_timeout(Duration::from_secs(3))
        } else {
            Err(mpsc::RecvTimeoutError::Disconnected)
        };
        match reply {
            Ok(SignalMessage::Reply {
                seq: actual,
                status,
                value: actual_value,
            }) if actual == seq => {
                if status != 0 {
                    return status;
                }
                if let Some(wanted) = value {
                    if actual_value == wanted {
                        return 0;
                    }
                } else {
                    // Encode all i32 values as positive i64; status codes never
                    // collide with valid negative signal values.
                    return i64::from(actual_value) - i64::from(i32::MIN) + 1;
                }
            }
            _ => {}
        }
        // A timed-out or invalid ACK poisons the connection. Kill this child
        // rather than allow a late response to acknowledge a later request.
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.signals = None;
        if matches!(reply, Err(mpsc::RecvTimeoutError::Timeout)) {
            TIMEOUT
        } else {
            IO
        }
    }
    fn request_string_signal(&mut self, id: i64, value: Option<&str>) -> Result<String, i64> {
        let Some(pipe) = self.signals.as_mut() else {
            return Err(STATE);
        };
        let Some(seq) = pipe.next.checked_add(1) else {
            return Err(LIMIT);
        };
        pipe.next = seq;
        let line = if let Some(value) = value {
            format!("SETS {seq} {id} {}\n", encode_hex(value.as_bytes()))
        } else {
            format!("GETS {seq} {id}\n")
        };
        let reply = if pipe
            .stdin
            .write_all(line.as_bytes())
            .and_then(|_| pipe.stdin.flush())
            .is_ok()
        {
            pipe.replies.recv_timeout(Duration::from_secs(3))
        } else {
            Err(mpsc::RecvTimeoutError::Disconnected)
        };
        match reply {
            Ok(SignalMessage::StringReply {
                seq: actual,
                status,
                value: ref actual_value,
            }) if actual == seq => {
                if status != 0 {
                    return Err(status);
                }
                if let Some(wanted) = value {
                    if actual_value == wanted {
                        return Ok(actual_value.clone());
                    }
                } else {
                    return Ok(actual_value.clone());
                }
            }
            _ => {}
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.signals = None;
        if matches!(reply, Err(mpsc::RecvTimeoutError::Timeout)) {
            Err(TIMEOUT)
        } else {
            Err(IO)
        }
    }
    fn request_named_signal(&mut self, name: &str, value: Option<i32>) -> Result<i32, i64> {
        let Some(pipe) = self.signals.as_mut() else {
            return Err(STATE);
        };
        let Some(seq) = pipe.next.checked_add(1) else {
            return Err(LIMIT);
        };
        pipe.next = seq;
        let line = if let Some(value) = value {
            format!("SETN {seq} {name} {value}\n")
        } else {
            format!("GETN {seq} {name}\n")
        };
        let reply = if pipe
            .stdin
            .write_all(line.as_bytes())
            .and_then(|_| pipe.stdin.flush())
            .is_ok()
        {
            pipe.replies.recv_timeout(Duration::from_secs(3))
        } else {
            Err(mpsc::RecvTimeoutError::Disconnected)
        };
        match reply {
            Ok(SignalMessage::Reply {
                seq: actual,
                status,
                value: actual_value,
            }) if actual == seq => {
                if status != 0 {
                    return Err(status);
                }
                if let Some(wanted) = value {
                    if actual_value == wanted {
                        return Ok(actual_value);
                    }
                } else {
                    return Ok(actual_value);
                }
            }
            _ => {}
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.signals = None;
        if matches!(reply, Err(mpsc::RecvTimeoutError::Timeout)) {
            Err(TIMEOUT)
        } else {
            Err(IO)
        }
    }
    fn request_named_string_signal(
        &mut self,
        name: &str,
        value: Option<&str>,
    ) -> Result<String, i64> {
        let Some(pipe) = self.signals.as_mut() else {
            return Err(STATE);
        };
        let Some(seq) = pipe.next.checked_add(1) else {
            return Err(LIMIT);
        };
        pipe.next = seq;
        let line = if let Some(value) = value {
            format!("SETSN {seq} {name} {}\n", encode_hex(value.as_bytes()))
        } else {
            format!("GETSN {seq} {name}\n")
        };
        let reply = if pipe
            .stdin
            .write_all(line.as_bytes())
            .and_then(|_| pipe.stdin.flush())
            .is_ok()
        {
            pipe.replies.recv_timeout(Duration::from_secs(3))
        } else {
            Err(mpsc::RecvTimeoutError::Disconnected)
        };
        match reply {
            Ok(SignalMessage::StringReply {
                seq: actual,
                status,
                value: ref actual_value,
            }) if actual == seq => {
                if status != 0 {
                    return Err(status);
                }
                if let Some(wanted) = value {
                    if actual_value == wanted {
                        return Ok(actual_value.clone());
                    }
                } else {
                    return Ok(actual_value.clone());
                }
            }
            _ => {}
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.signals = None;
        if matches!(reply, Err(mpsc::RecvTimeoutError::Timeout)) {
            Err(TIMEOUT)
        } else {
            Err(IO)
        }
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        // Do not block close if the host inherited a stdout descriptor into another process.
        if let Some(reader) = self.reader.take().filter(|r| r.is_finished()) {
            let _ = reader.join();
        }
    }
}
struct Tree {
    title: String,
    width: i64,
    height: i64,
    background: i64,
    body: String,
    root: String,
    declarations: String,
    timers: String,
    parents: Vec<String>,
    ids: BTreeSet<String>,
    event_ids: BTreeSet<i64>,
    signal_ids: BTreeMap<i64, (i64, i64)>,
    string_signal_ids: BTreeSet<i64>,
    external_mui: Option<PathBuf>,
    native_scenes: usize,
    native_shadow_map: bool,
    scene_assets: Vec<SceneAsset>,
    last_event: i64,
    count: usize,
    depth: usize,
    renderer: Option<Renderer>,
}
impl Tree {
    fn source(&self) -> String {
        if self.native_scenes > 0 {
            let root = if self.root == "Stack(orientation: vertical, gap: 12, padding: 16)" {
                "VStack(width: Window.width, height: Window.height, alignment: stretch, spacing: 12, padding: 16)"
            } else {
                self.root.as_str()
            };
            return format!(
                "App() {{\n title: {}\n width: {}\n height: {}\n background: #{:06x}\n entry: UIKitRoot\n}}\nview UIKitRoot() {{\n{}{} {} {{\n{} }}\n}}\n",
                quote(&self.title),self.width,self.height,self.background,self.declarations,self.timers,root,self.body);
        }
        format!(
            "App() {{\n name: {}\n width: {}\n height: {}\n background: #{:06x}\n mainContent: UIKitRoot\n}}\nview UIKitRoot() {{\n{}{} {} {{\n{} }}\n}}\n",
            quote(&self.title),
            self.width,
            self.height,
            self.background,
            self.declarations,
            self.timers,
            self.root,
            self.body
        )
    }
    fn replaceable(&self) -> bool {
        self.external_mui.is_none()
            && self.signal_ids.is_empty()
            && self.string_signal_ids.is_empty()
            && self.native_scenes == 0
    }
    /// This content inside the window of `host`, tagged with `generation`.
    fn replacement(&self, host: &Tree, generation: u64) -> String {
        let tag = |text: &str| {
            text.replace("mika_ui_value_", &format!("mika_ui_value_{generation}_"))
                .replace(
                    "mika_ui_previous_",
                    &format!("mika_ui_previous_{generation}_"),
                )
                .replace(
                    "\"__MIKASA_UI_EVENT__:",
                    &format!("\"{}", event_prefix(generation)),
                )
        };
        // Generated handlers follow the last quoted text of each line.
        let mut body = String::with_capacity(self.body.len());
        for line in self.body.lines() {
            let at = line
                .rfind("onClick: { println!(\"__MIKASA_UI_EVENT__:")
                .or_else(|| {
                    let at = line.rfind("onChange: { |v| mika_ui_value_")?;
                    line[..at]
                        .rfind("value: mika_ui_value_")
                        .or_else(|| line[..at].rfind("selected: mika_ui_value_"))
                });
            match at {
                Some(at) if line.ends_with("})") || line.ends_with("}) {") => {
                    body.push_str(&line[..at]);
                    body.push_str(&tag(&line[at..]));
                }
                _ => body.push_str(line),
            }
            body.push('\n');
        }
        let content = format!(
            "{}{} {} {{\n{body} }}\n",
            tag(&self.declarations),
            tag(&self.timers),
            self.root
        );
        let ack = format!("mika_ui_shown_{generation}");
        format!(
            "App() {{\n name: {}\n width: {}\n height: {}\n background: #{:06x}\n mainContent: UIKitRoot\n}}\nview UIKitRoot() {{\n mut {ack} = signal(0)\n Timer(interval: 20, onTick: {{ if {ack} == 0 {{ {ack} = 1; println!(\"__MIKASA_UI_SHOWN__:{generation}\") }} }})\n{content}}}\n",
            quote(&host.title),
            host.width,
            host.height,
            self.background,
        )
    }
    fn ready(&self) -> bool {
        self.external_mui.is_some() || (self.depth == 0 && self.count > 0)
    }
    fn editable(&self) -> bool {
        self.renderer.is_none()
    }
}
fn binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("MUI_DEV_BIN") {
        return fs::canonicalize(path).ok().filter(|p| p.is_file());
    }
    let name = if cfg!(windows) {
        "mui-dev.exe"
    } else {
        "mui-dev"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(path) = exe.parent().map(|p| p.join(name)).filter(|p| p.is_file()) {
            return Some(path);
        }
    }
    if let Some(root) = std::env::var_os("MOCIDA_RS_DIR") {
        for profile in ["release", "debug"] {
            let path = PathBuf::from(&root).join("target").join(profile).join(name);
            if path.is_file() {
                return fs::canonicalize(path).ok();
            }
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths).filter(|dir| dir.is_absolute()) {
            let path = dir.join(name);
            if path.is_file() {
                return fs::canonicalize(path).ok();
            }
        }
    }
    None
}
fn signal_binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("MUI_SIGNAL_HOST_BIN") {
        return fs::canonicalize(path).ok().filter(|p| p.is_file());
    }
    let name = if cfg!(windows) {
        "mui-signal-host.exe"
    } else {
        "mui-signal-host"
    };
    if let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join(name)))
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    if let Some(root) = std::env::var_os("MOCIDA_RS_DIR") {
        for profile in ["native", "release", "debug"] {
            let path = PathBuf::from(&root).join("target").join(profile).join(name);
            if path.is_file() {
                return fs::canonicalize(path).ok();
            }
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(name))
            .find(|p| p.is_file())
    })
}
fn launch(tree: &Tree, shot: bool) -> std::io::Result<Renderer> {
    let bridge = tree.external_mui.is_some()
        || !tree.signal_ids.is_empty()
        || !tree.string_signal_ids.is_empty();
    if bridge && shot {
        return Err(std::io::Error::other(
            "signal bridge does not support capture",
        ));
    }
    let host = (if bridge { signal_binary() } else { binary() }).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            if bridge {
                "set MUI_SIGNAL_HOST_BIN to Mocida mui-signal-host (signal protocol v1)"
            } else {
                "set MUI_DEV_BIN to the installed Mocida mui-dev renderer"
            },
        )
    })?;
    let strict_scene = tree.native_scenes > 0;
    if strict_scene && (bridge || shot) {
        return Err(std::io::Error::other(
            "strict Scene3D does not support bridge or legacy screenshot transport",
        ));
    }
    let mut dir = WorkDir::new()?;
    for asset in &tree.scene_assets {
        let path = dir.0.join(&asset.name);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        dir.1.push(path);
        file.write_all(&asset.bytes)?;
    }
    let source = if let Some(ext) = &tree.external_mui {
        ext.clone()
    } else {
        let s = dir.0.join("app.mika");
        fs::write(&s, tree.source())?;
        s
    };
    let mut cmd = Command::new(host);
    if strict_scene {
        cmd.args(["--ui-backend", "native"])
            .stderr(Stdio::piped())
            .env_remove("MOCIDA_WINDOW_HIDDEN");
    }
    if bridge {
        cmd.arg("--signal-bridge-v1");
    }
    cmd.arg(source)
        .stdin(if bridge {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if shot { Stdio::null() } else { Stdio::piped() });
    if !strict_scene {
        cmd.stderr(Stdio::inherit());
    }
    if shot {
        cmd.env("MOCIDA_WINDOW_HIDDEN", "1")
            .env("MOCIDA_SHOT_FRAME", "8")
            .env("MOCIDA_SHOT_PATH", dir.0.join("capture.png"));
    }
    let mut child = cmd.spawn()?;
    let strict_ready = if strict_scene {
        let (tx, rx) = mpsc::sync_channel(1);
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| std::io::Error::other("native Scene3D readiness pipe missing"))?;
        thread::spawn(move || {
            let mut input = BufReader::new(stderr);
            let mut notified = false;
            let mut oversized = false;
            loop {
                let mut bytes = Vec::new();
                let Ok(n) = (&mut input).take(4097).read_until(b'\n', &mut bytes) else {
                    break;
                };
                if n == 0 {
                    break;
                }
                let complete = bytes.last() == Some(&b'\n');
                if oversized || !complete || n > 4096 {
                    oversized = !complete;
                    continue;
                }
                {
                    let line = String::from_utf8_lossy(&bytes);
                    eprint!("{line}");
                    if !notified && strict_scene_ready(&line) {
                        notified = true;
                        let _ = tx.try_send(());
                    }
                }
            }
        });
        Some(rx)
    } else {
        None
    };
    let dropped = Arc::new(AtomicU64::new(0));
    let (signal_tx, signal_rx) = mpsc::sync_channel(4);
    let content = Arc::new(Mutex::new(Content {
        generation: 0,
        events: tree.event_ids.clone(),
        next: None,
    }));
    let shown = Arc::new(AtomicU64::new(0));
    let (events, reader) = if let Some(stdout) = child.stdout.take() {
        let (tx, rx) = mpsc::sync_channel(256);
        let dropped_thread = dropped.clone();
        let content = content.clone();
        let shown = shown.clone();
        let reader = thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            let mut oversized = false;
            // A 4096-byte UTF-8 signal is encoded as 8192 hex bytes plus framing.
            let line_limit = if bridge { 8320 } else { 4096 };
            loop {
                let mut line = Vec::new();
                let Ok(size) = (&mut input)
                    .take(line_limit + 1)
                    .read_until(b'\n', &mut line)
                else {
                    break;
                };
                if size == 0 {
                    break;
                }
                let complete = line.last() == Some(&b'\n');
                if oversized || !complete || size as u64 > line_limit {
                    oversized = !complete;
                    continue;
                }
                let Ok(line) = std::str::from_utf8(&line) else {
                    continue;
                };
                if bridge {
                    if let Some(message) = signal_message(line) {
                        if signal_tx.try_send(message).is_err() {
                            break;
                        }
                        continue;
                    }
                    // Lines with a malformed protocol prefix are fatal.
                    if line.starts_with("__MIKASA_SIGNAL_") {
                        break;
                    }
                }
                let line = line.trim_end_matches(['\r', '\n']);
                if !line.starts_with("__MIKASA_UI_") {
                    continue;
                }
                let Ok(mut content) = content.lock() else {
                    break;
                };
                if let Some(generation) = line.strip_prefix("__MIKASA_UI_SHOWN__:") {
                    if content
                        .next
                        .as_ref()
                        .is_some_and(|(next, _)| generation.parse() == Ok(*next))
                    {
                        if let Some((next, events)) = content.next.take() {
                            content.generation = next;
                            content.events = events;
                            shown.store(next, Ordering::Release);
                        }
                    }
                    continue;
                }
                let Some((id, value)) = line
                    .strip_prefix(event_prefix(content.generation).as_str())
                    .and_then(|s| s.split_once(':'))
                else {
                    continue;
                };
                let (Ok(id), Ok(value)) = (id.parse::<i64>(), value.parse::<i64>()) else {
                    continue;
                };
                if !content.events.contains(&id) {
                    continue;
                }
                match tx.try_send((content.generation, id, value)) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {
                        dropped_thread.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
            }
        });
        (Some(rx), Some(reader))
    } else {
        (None, None)
    };
    let stdin = child.stdin.take();
    let mut renderer = Renderer {
        child,
        dir,
        events,
        dropped,
        reader,
        signals: None,
        content,
        shown,
    };
    if let Some(ready) = strict_ready {
        if ready.recv_timeout(Duration::from_secs(8)).is_err()
            || !matches!(renderer.child.try_wait(), Ok(None))
        {
            return Err(std::io::Error::other(
                "Mocida strict native Scene3D did not report a mounted native host",
            ));
        }
    }
    if bridge {
        let Some(stdin) = stdin else {
            return Err(std::io::Error::other("signal host stdin missing"));
        };
        match signal_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(SignalMessage::Ready) => {
                renderer.signals = Some(SignalPipe {
                    stdin,
                    replies: signal_rx,
                    next: 0,
                })
            }
            _ => {
                return Err(std::io::Error::other(
                    "signal host did not negotiate native protocol v1",
                ));
            }
        }
    }
    if let Some(&id) = tree.string_signal_ids.iter().next() {
        renderer.request_string_signal(id, None).map_err(|_| {
            std::io::Error::other("signal host lacks declared UTF-8 signal support")
        })?;
    }
    if tree.external_mui.is_some() {
        let probe = "__mikasa_capability_probe__";
        if !matches!(
            renderer.request_named_signal(probe, None),
            Ok(_) | Err(HANDLE) | Err(INVALID)
        ) || !matches!(
            renderer.request_named_string_signal(probe, None),
            Ok(_) | Err(HANDLE) | Err(INVALID)
        ) {
            return Err(std::io::Error::other(
                "signal host lacks named/UTF-8 signal support",
            ));
        }
    }
    Ok(renderer)
}
fn complete_png(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0; 8];
    let mut end = [0; 12];
    f.read_exact(&mut header).is_ok()
        && header == *b"\x89PNG\r\n\x1a\n"
        && f.seek(SeekFrom::End(-12)).is_ok()
        && f.read_exact(&mut end).is_ok()
        && end == *b"\x00\x00\x00\x00IEND\xaeB\x60\x82"
}
// Separate, app-owned layered native glass renderer. No desktop pixels or
// foreign HWNDs are returned to any Mikasa backend.
fn glass_binary() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    if let Some(path) = std::env::var_os("MUI_GLASS_HOST_BIN") {
        return fs::canonicalize(path).ok().filter(|p| p.is_file());
    }
    let name = "mui-glass-host.exe";
    if let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join(name)))
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    if let Some(root) = std::env::var_os("MOCIDA_RS_DIR") {
        for profile in ["release", "debug"] {
            let path = PathBuf::from(&root).join("target").join(profile).join(name);
            if path.is_file() {
                return fs::canonicalize(path).ok();
            }
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(name))
            .find(|p| p.is_file())
    })
}

#[derive(Clone, Copy)]
struct GlassGeometry {
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    radius: i64,
}
impl GlassGeometry {
    fn new(x: i64, y: i64, width: i64, height: i64) -> Option<Self> {
        if !(-32768..=32767).contains(&x)
            || !(-32768..=32767).contains(&y)
            || !(1..=2048).contains(&width)
            || !(1..=2048).contains(&height)
            || width * height > 1_048_576
        {
            return None;
        }
        Some(Self {
            x,
            y,
            width,
            height,
            radius: 16.min(width.min(height) / 2),
        })
    }
}
struct GlassChild {
    child: Child,
    lease: Option<ChildStdin>,
}
impl Drop for GlassChild {
    fn drop(&mut self) {
        // EOF is the graceful close message for the app-owned glass window.
        // Do not leave a persistent overlay after the creator exits.
        self.lease.take();
        let until = Instant::now() + Duration::from_millis(250);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(10)),
                _ => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
struct GlassTree {
    geometry: GlassGeometry,
    renderer: Option<GlassChild>,
}

fn launch_glass(geometry: GlassGeometry) -> Result<GlassChild, i64> {
    let host = glass_binary().ok_or(GLASS_UNSUPPORTED)?;
    launch_glass_at(&host, geometry)
}
fn launch_glass_at(host: &Path, geometry: GlassGeometry) -> Result<GlassChild, i64> {
    let g = geometry;
    let child = Command::new(host)
        .arg("--desktop-glass-v1")
        .args([
            g.x.to_string(),
            g.y.to_string(),
            g.width.to_string(),
            g.height.to_string(),
            g.radius.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|_| IO)?;
    let mut renderer = GlassChild { child, lease: None };
    renderer.lease = renderer.child.stdin.take();
    let stdout = renderer.child.stdout.take().ok_or(IO)?;
    // Bounded exact handshake after real layered presentation. An old or
    // incompatible binary cannot return success just by spawning.
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut buf = Vec::new();
        let result = BufReader::new(stdout.take(96))
            .read_until(b'\n', &mut buf)
            .map(|_| {
                buf == b"__MIKASA_GLASS_READY__:1:win32:live\n"
                    || buf == b"__MIKASA_GLASS_READY__:1:win32:live\r\n"
            });
        let _ = tx.send(result);
    });
    match rx.recv_timeout(Duration::from_secs(7)) {
        Ok(Ok(true)) if matches!(renderer.child.try_wait(), Ok(None)) => Ok(renderer),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(TIMEOUT),
        _ => Err(IO),
    }
}

#[derive(Default)]
pub(crate) struct UiState {
    windows: BTreeMap<i64, Tree>,
    glass: BTreeMap<i64, GlassTree>,
    scenes: BTreeMap<i64, SceneDraft>,
    next: i64,
}
// Named signals are whitespace-delimited in the renderer IPC protocol.
// Reject line breaks, delimiters and controls before sending a request.
fn valid_named_signal(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && name
            .as_bytes()
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

impl UiState {
    pub(crate) fn glass_available(&self) -> i64 {
        i64::from(glass_binary().is_some())
    }
    pub(crate) fn glass_create(&mut self, x: i64, y: i64, width: i64, height: i64) -> i64 {
        let Some(geometry) = GlassGeometry::new(x, y, width, height) else {
            return INVALID;
        };
        if glass_binary().is_none() {
            return GLASS_UNSUPPORTED;
        }
        if self.glass.len() >= 4 {
            return LIMIT;
        }
        let Some(id) = self.next.checked_add(1) else {
            return LIMIT;
        };
        self.next = id;
        self.glass.insert(
            id,
            GlassTree {
                geometry,
                renderer: None,
            },
        );
        id
    }
    pub(crate) fn glass_radius(&mut self, id: i64, radius: i64) -> i64 {
        let Some(tree) = self.glass.get_mut(&id) else {
            return HANDLE;
        };
        if tree.renderer.is_some() {
            return STATE;
        }
        if !(0..=tree.geometry.width.min(tree.geometry.height) / 2).contains(&radius) {
            return INVALID;
        }
        tree.geometry.radius = radius;
        0
    }
    pub(crate) fn glass_show(&mut self, id: i64) -> i64 {
        let Some(tree) = self.glass.get_mut(&id) else {
            return HANDLE;
        };
        if tree.renderer.is_some() {
            return STATE;
        }
        match launch_glass(tree.geometry) {
            Ok(renderer) => {
                tree.renderer = Some(renderer);
                0
            }
            Err(code) => code,
        }
    }
    pub(crate) fn glass_wait(&mut self, id: i64, ms: i64) -> i64 {
        if !(0..=MAX_WAIT).contains(&ms) {
            return INVALID;
        }
        let Some(tree) = self.glass.get_mut(&id) else {
            return HANDLE;
        };
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            match renderer.child.try_wait() {
                Ok(Some(status)) => return if status.success() { 0 } else { IO },
                Ok(None) if Instant::now() >= deadline => return TIMEOUT,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => return IO,
            }
        }
    }
    pub(crate) fn glass_close(&mut self, id: i64) -> i64 {
        if self.glass.remove(&id).is_some() {
            0
        } else {
            HANDLE
        }
    }
    pub(crate) fn glass_status(&mut self, id: i64) -> i64 {
        let Some(tree) = self.glass.get_mut(&id) else {
            return HANDLE;
        };
        match tree.renderer.as_mut() {
            None => 0,
            Some(renderer) => match renderer.child.try_wait() {
                Ok(None) => 1,
                Ok(Some(status)) if status.success() => 2,
                _ => IO,
            },
        }
    }

    pub(crate) fn create(&mut self, title: &str, width: i64, height: i64) -> i64 {
        if title.is_empty() || !valid(title) || !dim(width) || !dim(height) {
            return INVALID;
        }
        if self.windows.len() >= 16 {
            return LIMIT;
        }
        let Some(id) = self.next.checked_add(1) else {
            return LIMIT;
        };
        self.next = id;
        self.windows.insert(
            id,
            Tree {
                title: title.into(),
                width,
                height,
                background: 0x171b24,
                body: String::new(),
                root: "Stack(orientation: vertical, gap: 12, padding: 16)".into(),
                declarations: String::new(),
                timers: String::new(),
                parents: Vec::new(),
                ids: BTreeSet::new(),
                event_ids: BTreeSet::new(),
                signal_ids: BTreeMap::new(),
                string_signal_ids: BTreeSet::new(),
                external_mui: None,
                native_scenes: 0,
                native_shadow_map: false,
                scene_assets: Vec::new(),
                last_event: 0,
                count: 0,
                depth: 0,
                renderer: None,
            },
        );
        id
    }
    pub(crate) fn widget(&mut self, id: i64, kind: i64, text: &str, a: i64, b: i64, c: i64) -> i64 {
        use std::fmt::Write as _;
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if t.count >= 256 {
            return LIMIT;
        }
        if t.parents
            .last()
            .is_some_and(|p| matches!(p.as_str(), "TabBar" | "SegmentedControl" | "NavBar"))
        {
            return STATE;
        }
        if !valid(text)
            || !match kind {
                1 => (1..=128).contains(&a) && rgb(b),
                2 | 3 | 5 | 6 => dim(a) && dim(b),
                4 => dim(a) && dim(b) && rgb(c),
                7 => (-1_000_000..=1_000_000).contains(&a),
                8 => (0..=1).contains(&a),
                9 => {
                    a < b
                        && (-1_000_000..=1_000_000).contains(&a)
                        && (-1_000_000..=1_000_000).contains(&b)
                        && (a..=b).contains(&c)
                }
                10 => (0..=256).contains(&a),
                11 => rgb(a),
                _ => false,
            }
        {
            return INVALID;
        }
        let asset;
        let text = if kind == 6 {
            let Ok(path) = fs::canonicalize(text) else {
                return INVALID;
            };
            if !path.is_file() {
                return INVALID;
            }
            asset = path
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .replace('\\', "/");
            asset.as_str()
        } else {
            text
        };
        let s = quote(text);
        let n = t.count;
        match kind {
            1 => {
                let _ = writeln!(t.body, " Text({s}, size: {a}, color: #{b:06x})");
            }
            2 => {
                let _ = writeln!(t.body, " Button({s}, width: {a}, height: {b})");
            }
            3 => {
                let _ = writeln!(t.body, " Input(placeholder: {s}, width: {a}, height: {b})");
            }
            4 => {
                let _ = writeln!(
                    t.body,
                    " Rectangle(width: {a}, height: {b}, background: #{c:06x}, radius: 8)"
                );
            }
            5 => {
                let _ = writeln!(t.body, " TextArea(value: {s}, width: {a}, height: {b})");
            }
            6 => {
                let _ = writeln!(t.body, " Image({s}, width: {a}, height: {b})");
            }
            7 => {
                let dollar = '$';
                let _ = writeln!(t.declarations, " mut count{n} = signal({a})");
                let _ = writeln!(
                    t.body,
                    " Stack(orientation: horizontal, gap: 12) {{\n Text({s}, size: 18, color: #eeeeee)\n Button(\"-\", onClick: {{ count{n} -= 1 }})\n Text(\"{dollar}{{count{n}}}\", size: 20, color: #ffffff)\n Button(\"+\", onClick: {{ count{n} += 1 }})\n }}"
                );
            }
            8 => {
                let value = a == 1;
                let _ = writeln!(
                    t.body,
                    " Stack(orientation: horizontal, gap: 12) {{\n Text({s}, size: 18, color: #eeeeee)\n Switch(value: {value})\n }}"
                );
            }
            9 => {
                let _ = writeln!(t.declarations, " mut slider{n} = signal({c})");
                let _ = writeln!(t.body, " Slider(min: {a}, max: {b}, value: slider{n})");
            }
            10 => {
                let _ = writeln!(
                    t.body,
                    " Rectangle(width: {a}, height: {a}, background: #00000000)"
                );
            }
            11 => {
                let _ = writeln!(
                    t.body,
                    " Rectangle(width: 240, height: 1, background: #{a:06x})"
                );
            }
            _ => unreachable!(),
        }
        t.count += 1;
        0
    }
    pub(crate) fn begin(&mut self, id: i64, horizontal: bool, gap: i64, padding: i64) -> i64 {
        use std::fmt::Write as _;
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if t.count >= 256 || t.depth >= 16 {
            return LIMIT;
        }
        if t.parents
            .last()
            .is_some_and(|p| matches!(p.as_str(), "TabBar" | "SegmentedControl" | "NavBar"))
        {
            return STATE;
        }
        if !(0..=256).contains(&gap) || !(0..=256).contains(&padding) {
            return INVALID;
        }
        let d = if horizontal { "horizontal" } else { "vertical" };
        let _ = writeln!(
            t.body,
            " Stack(orientation: {d}, gap: {gap}, padding: {padding}) {{"
        );
        t.depth += 1;
        t.parents.push("Stack".into());
        t.count += 1;
        0
    }
    pub(crate) fn end(&mut self, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() || t.depth == 0 {
            return STATE;
        }
        t.depth -= 1;
        t.parents.pop();
        t.body.push_str(" }\n");
        0
    }
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn test_source(&self, id: i64) -> String {
        self.windows[&id].source()
    }
    pub(crate) fn root_layout(&mut self, id: i64, kind: &str, properties: &str) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() || t.count != 0 || t.depth != 0 {
            return STATE;
        }
        if !is_stack(kind) {
            return INVALID;
        }
        let Some(props) = element_props(kind, properties) else {
            return INVALID;
        };
        if props.contains_key("id") || props.contains_key("eventId") {
            return INVALID;
        }
        let Some(properties) = prop_string(kind, &props) else {
            return INVALID;
        };
        t.root = format!("{kind}({properties})");
        0
    }
    pub(crate) fn element(
        &mut self,
        id: i64,
        kind: &str,
        label: &str,
        properties: &str,
        container: bool,
    ) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if t.count >= 256 || (container && t.depth >= 16) {
            return LIMIT;
        }
        if !widget_kind(kind, container) {
            return INVALID;
        }
        let required_parent = match kind {
            "TabItem" => Some("TabBar"),
            "Segment" => Some("SegmentedControl"),
            "NavItem" => Some("NavBar"),
            _ => None,
        };
        let parent = t.parents.last().map(String::as_str);
        if (required_parent.is_some()
            || parent.is_some_and(|p| matches!(p, "TabBar" | "SegmentedControl" | "NavBar")))
            && required_parent != parent
        {
            return STATE;
        }
        let raw_label = label;
        let Some(mut label) = content_argument(kind, label) else {
            return INVALID;
        };
        let Some(mut props) = element_props(kind, properties) else {
            return INVALID;
        };
        if kind == "TextArea" {
            if !raw_label.is_empty() && !props.contains_key("value") {
                props.insert("value".into(), Value::String(raw_label.into()));
            }
            label.clear();
        }
        if kind == "Text" {
            // The MUI Text renderer uses align/hAlign, while Button uses
            // textAlign. Preserve the existing public Text spelling and
            // lower it to the actual inner horizontal-alignment property.
            if let Some(align) = props.remove("textAlign") {
                if props.get("hAlign").is_some_and(|v| v != &align) {
                    return INVALID;
                }
                props.entry("hAlign".to_owned()).or_insert(align);
            }
            if let Some(size) = props.remove("fontSize") {
                props.entry("size".to_owned()).or_insert(size);
            }
        }
        let ui_id = props.get("id").and_then(Value::as_str).map(str::to_owned);
        if ui_id.as_ref().is_some_and(|s| t.ids.contains(s)) {
            return INVALID;
        }
        let event = match props.remove("eventId") {
            Some(v) => match v.as_i64() {
                Some(n)
                    if (1..=i64::from(i32::MAX)).contains(&n)
                        && !t.event_ids.contains(&n)
                        && matches!(kind, "Button" | "Slider" | "TabBar" | "SegmentedControl") =>
                {
                    Some(n)
                }
                _ => return INVALID,
            },
            None => None,
        };
        if kind == "Slider" {
            let min = props.get("min").and_then(Value::as_f64).unwrap_or(0.0);
            let max = props.get("max").and_then(Value::as_f64).unwrap_or(100.0);
            let val = props.get("value").and_then(Value::as_f64).unwrap_or(min);
            if min >= max
                || val < min
                || val > max
                || event.is_some() && [min, max, val].iter().any(|v| v.fract() != 0.0)
            {
                return INVALID;
            }
        }
        if kind == "ProgressBar" {
            let max = props.get("max").and_then(Value::as_f64).unwrap_or(1.0);
            let val = props.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            if max <= 0.0 || val < 0.0 || val > max {
                return INVALID;
            }
        }
        let mut event_props = String::new();
        let mut declarations = String::new();
        let mut timer = String::new();
        if let Some(event) = event {
            if kind == "Button" {
                event_props = format!("onClick: {{ println!(\"__MIKASA_UI_EVENT__:{event}:1\") }}");
            } else {
                let field = if kind == "Slider" {
                    "value"
                } else {
                    "selected"
                };
                let initial = props
                    .remove(field)
                    .and_then(|v| v.as_f64())
                    .unwrap_or_else(|| props.get("min").and_then(Value::as_f64).unwrap_or(0.0))
                    as i32;
                let sig = format!("mika_ui_value_{}", t.count);
                let old = format!("mika_ui_previous_{}", t.count);
                declarations =
                    format!(" mut {sig} = signal({initial})\n mut {old} = signal({initial})\n");
                event_props = format!("{field}: {sig}, onChange: {{ |v| {sig} = v }}");
                timer = format!(
                    " Timer(interval: 50, onTick: {{ if {sig} != {old} {{ println!(\"__MIKASA_UI_EVENT__:{event}:{{}}\", {sig}); {old} = {sig} }} }})\n"
                );
            }
        }
        let Some(properties) = prop_string(kind, &props) else {
            return INVALID;
        };
        let args = [label.as_str(), properties.as_str(), event_props.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        t.body.push_str(&format!(
            " {kind}({args}){}\n",
            if container { " {" } else { "" }
        ));
        t.declarations.push_str(&declarations);
        t.timers.push_str(&timer);
        t.count += 1;
        if let Some(ui_id) = ui_id {
            t.ids.insert(ui_id);
        }
        if let Some(event) = event {
            t.event_ids.insert(event);
        }
        if container {
            t.depth += 1;
            t.parents.push(kind.into());
        }
        0
    }
    pub(crate) fn convenience(
        &mut self,
        id: i64,
        kind: i64,
        label: &str,
        [a, b, c, d]: [i64; 4],
    ) -> i64 {
        use serde_json::json;
        let (kind, props, container) = match kind {
            1 if (0..=1).contains(&a) => ("Checkbox", json!({"value":a==1}), false),
            2 => (
                "ProgressBar",
                json!({"value":a,"max":b,"width":c,"height":d}),
                false,
            ),
            3 => ("Spinner", json!({"radius":a,"color":b}), false),
            4 => ("Button", json!({"width":a,"height":b,"eventId":c}), false),
            5 => (
                "Slider",
                json!({"min":a,"max":b,"value":c,"eventId":d}),
                false,
            ),
            6 => ("Grid", json!({"columns":a,"gap":b,"cellHeight":c}), true),
            7 => ("Scroll", json!({"width":a,"height":b,"gap":c}), true),
            8 => (
                "ListView",
                json!({"width":a,"height":b,"itemHeight":c}),
                true,
            ),
            9 => (
                "TabBar",
                json!({"width":a,"height":b,"selected":c,"eventId":d}),
                true,
            ),
            10 => ("TabItem", json!({}), false),
            11 => ("Spacer", json!({"minLength":a}), false),
            12 => ("Divider", json!({"thickness":a,"color":b}), false),
            13 if (0..=1).contains(&a) => {
                let kind = if a == 1 { "HStack" } else { "VStack" };
                return self.element(
                    id,
                    kind,
                    "",
                    &json!({"spacing":b,"padding":c,"alignment":label}).to_string(),
                    true,
                );
            }

            14 => return self.declare_signal(id, a, b, c, d, true),
            15 => {
                return self.declare_signal(
                    id,
                    a,
                    i64::from(i32::MIN),
                    i64::from(i32::MAX),
                    b,
                    false,
                );
            }
            16..=21 => {
                let layout = (kind - 16) % 3;
                let name = ["HStack", "VStack", "ZStack"][layout as usize];
                let alignment = [
                    "start",
                    "center",
                    "end",
                    "stretch",
                    "topLeading",
                    "top",
                    "topTrailing",
                    "leading",
                    "trailing",
                    "bottomLeading",
                    "bottom",
                    "bottomTrailing",
                ];
                let chosen = if c >= 0 {
                    alignment.get(c as usize)
                } else {
                    None
                };
                let Some(alignment) = chosen else {
                    return INVALID;
                };
                if !(0..=256).contains(&b)
                    || (layout == 2
                        && (!(1..=16384).contains(&d)
                            || !(0..=16384).contains(&a)
                            || c == 0
                            || c == 2
                            || c == 3))
                    || (layout != 2
                        && (!(0..=256).contains(&a)
                            || c > 3
                            || !(d == 0 || (d == -1 && kind >= 19))))
                {
                    return INVALID;
                }
                let mut props = if layout == 2 {
                    json!({"height":d,"padding":b,"alignment":alignment})
                } else {
                    json!({"spacing":a,"padding":b,"alignment":alignment})
                };
                if layout == 2 && a > 0 {
                    props["width"] = json!(a);
                }
                if layout != 2 && d == -1 {
                    props["width"] = json!("Window.width");
                    props["height"] = json!("Window.height");
                }
                return if kind >= 19 {
                    self.root_layout(id, name, &props.to_string())
                } else {
                    self.element(id, name, "", &props.to_string(), true)
                };
            }
            22 => (
                "Text",
                json!({"size":a,"color":b,"width":c,"height":d,"align":"center"}),
                false,
            ),
            23 => (
                "Rectangle",
                json!({"width":a,"height":b,"background":c,"radius":d}),
                false,
            ),
            30 => {
                let Some((anchor, margin)) = decode_anchor(c) else {
                    return INVALID;
                };
                (
                    "Text",
                    json!({"size":a,"color":b,"anchor":anchor,"margin":margin}),
                    false,
                )
            }
            31 => {
                if d < 0 || d / 4096 > 256 {
                    return INVALID;
                }
                let Some((anchor, margin)) = decode_anchor(d % 4096) else {
                    return INVALID;
                };
                (
                    "Rectangle",
                    json!({"width":a,"height":b,"background":c,"radius":d/4096,"anchor":anchor,"margin":margin}),
                    false,
                )
            }
            32 if (1..=256).contains(&a) && (0..=1).contains(&b) => (
                "RadioButton",
                json!({"group":format!("typed_group_{a}"),"selected":b==1}),
                false,
            ),
            33 => ("Text", json!({"size":a,"color":b,"weight":"bold"}), false),
            34 => (
                "SegmentedControl",
                json!({"width":a,"height":b,"selected":c,"eventId":d}),
                true,
            ),
            35 => ("Segment", json!({}), false),
            36 => ("NavBar", json!({"width":a,"height":b,"selected":c}), true),
            37 => ("NavItem", json!({}), false),
            // GridView reserves 12px insets, a 10px gutter and a scrollbar.
            38 if (1..=16).contains(&a) && (1..=4096).contains(&b) => (
                "GridView",
                json!({"columns":a,"width":a*b+10*(a-1)+50,"cellWidth":b,"cellHeight":c,"height":d}),
                true,
            ),
            24 => return self.declare_string_signal(id, a, label),
            _ => return INVALID,
        };
        self.element(id, kind, label, &props.to_string(), container)
    }
    fn declare_signal(
        &mut self,
        window: i64,
        id: i64,
        min: i64,
        max: i64,
        initial: i64,
        slider: bool,
    ) -> i64 {
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        if !tree.editable() || tree.depth != 0 {
            return STATE;
        }
        if tree.count > 254 || tree.signal_ids.len() + tree.string_signal_ids.len() >= 256 {
            return LIMIT;
        }
        if !(1..=256).contains(&id)
            || min >= max
            || !(min..=max).contains(&initial)
            || i32::try_from(min).is_err()
            || i32::try_from(max).is_err()
            || (slider && (min < -32767 || max > 32767))
            || tree.signal_ids.contains_key(&id)
            || tree.string_signal_ids.contains(&id)
        {
            return INVALID;
        }
        // The generated names contain only a validated decimal ID. All
        // presentation comes from the real native MUI signal binding.
        let name = format!("mika_bridge_{id}");
        if tree.root == "Stack(orientation: vertical, gap: 12, padding: 16)" {
            tree.root = "VStack(width: Window.width, height: Window.height, alignment: stretch, spacing: 12, padding: 16)".into();
        }
        let _ = writeln!(tree.declarations, " mut {name} = signal({initial})");
        let _ = writeln!(tree.body, " Text(\"${{{name}}}\")");
        tree.count += 1;
        if slider {
            let _ = writeln!(tree.body, " Slider(bind: {name}, min: {min}, max: {max})");
            tree.count += 1;
        }
        tree.signal_ids.insert(id, (min, max));
        0
    }
    pub(crate) fn signal_get(&mut self, window: i64, id: i64) -> i64 {
        self.signal_request(window, id, None)
    }
    pub(crate) fn signal_set(&mut self, window: i64, id: i64, value: i64) -> i64 {
        let Ok(value) = i32::try_from(value) else {
            return INVALID;
        };
        self.signal_request(window, id, Some(value))
    }
    fn signal_request(&mut self, window: i64, id: i64, value: Option<i32>) -> i64 {
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        let Some(&(min, max)) = tree.signal_ids.get(&id) else {
            return HANDLE;
        };
        if value.is_some_and(|v| !(min..=max).contains(&i64::from(v))) {
            return INVALID;
        }
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        renderer.request_signal(id, value)
    }
    fn declare_string_signal(&mut self, window: i64, id: i64, initial: &str) -> i64 {
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        if !tree.editable() || tree.depth != 0 {
            return STATE;
        }
        if tree.count > 254
            || tree.signal_ids.len() + tree.string_signal_ids.len() >= 256
            || initial.len() > 4096
        {
            return LIMIT;
        }
        if !(1..=256).contains(&id)
            || tree.signal_ids.contains_key(&id)
            || tree.string_signal_ids.contains(&id)
        {
            return INVALID;
        }
        let name = format!("mika_bridge_{id}");
        if tree.root == "Stack(orientation: vertical, gap: 12, padding: 16)" {
            tree.root = "VStack(width: Window.width, height: Window.height, alignment: stretch, spacing: 12, padding: 16)".into();
        }
        if initial.contains('\0') || initial.chars().any(|ch| ch.is_control() && ch as u32 > 127) {
            return INVALID;
        }
        let escaped = quote(initial);
        let _ = writeln!(tree.declarations, " mut {name} = signal({escaped})");
        let _ = writeln!(tree.body, " Text(\"${{{name}}}\")");
        tree.count += 1;
        tree.string_signal_ids.insert(id);
        0
    }
    pub(crate) fn signal_get_string(&mut self, window: i64, id: i64, out: &mut [u8]) -> i64 {
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        if !tree.string_signal_ids.contains(&id) {
            return HANDLE;
        }
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        match renderer.request_string_signal(id, None) {
            Ok(value) => {
                let bytes = value.as_bytes();
                if bytes.len() > out.len() {
                    return LIMIT;
                }
                out[..bytes.len()].copy_from_slice(bytes);
                bytes.len() as i64
            }
            Err(code) => code,
        }
    }
    pub(crate) fn signal_set_string(&mut self, window: i64, id: i64, value: &str) -> i64 {
        if value.len() > 4096 {
            return LIMIT;
        }
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        if !tree.string_signal_ids.contains(&id) {
            return HANDLE;
        }
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        match renderer.request_string_signal(id, Some(value)) {
            Ok(_) => 0,
            Err(code) => code,
        }
    }
    pub(crate) fn open_mui(&mut self, path: &str) -> i64 {
        if path.is_empty() || path.len() > 4096 || path.contains('\0') {
            return INVALID;
        }
        let mut p = PathBuf::from(path);
        if p.is_relative() {
            match std::env::current_dir() {
                Ok(dir) => p = dir.join(p),
                Err(_) => return IO,
            }
        }
        if !p.is_file() {
            return IO;
        }
        if self.windows.len() >= 16 {
            return LIMIT;
        }
        let Some(id) = self.next.checked_add(1) else {
            return LIMIT;
        };
        self.next = id;
        self.windows.insert(
            id,
            Tree {
                title: String::new(),
                width: 800,
                height: 600,
                background: 0x0c0e14,
                body: String::new(),
                root: String::new(),
                declarations: String::new(),
                timers: String::new(),
                parents: Vec::new(),
                ids: BTreeSet::new(),
                event_ids: BTreeSet::new(),
                signal_ids: BTreeMap::new(),
                string_signal_ids: BTreeSet::new(),
                external_mui: Some(p),
                native_scenes: 0,
                native_shadow_map: false,
                scene_assets: Vec::new(),
                last_event: 0,
                count: 0,
                depth: 0,
                renderer: None,
            },
        );
        id
    }
    pub(crate) fn signal_get_named(&mut self, window: i64, name: &str) -> i64 {
        if !valid_named_signal(name) {
            return INVALID;
        }
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        match renderer.request_named_signal(name, None) {
            Ok(v) => i64::from(v) + 2_147_483_649,
            Err(code) => code,
        }
    }
    pub(crate) fn signal_set_named(&mut self, window: i64, name: &str, value: i64) -> i64 {
        if !valid_named_signal(name) {
            return INVALID;
        }
        let Ok(v) = i32::try_from(value) else {
            return INVALID;
        };
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        match renderer.request_named_signal(name, Some(v)) {
            Ok(_) => 0,
            Err(code) => code,
        }
    }
    pub(crate) fn signal_get_named_string(
        &mut self,
        window: i64,
        name: &str,
        out: &mut [u8],
    ) -> i64 {
        if !valid_named_signal(name) {
            return INVALID;
        }
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        match renderer.request_named_string_signal(name, None) {
            Ok(value) => {
                let bytes = value.as_bytes();
                if bytes.len() > out.len() {
                    return LIMIT;
                }
                out[..bytes.len()].copy_from_slice(bytes);
                bytes.len() as i64
            }
            Err(code) => code,
        }
    }
    pub(crate) fn signal_set_named_string(&mut self, window: i64, name: &str, value: &str) -> i64 {
        if !valid_named_signal(name) || value.len() > 4096 {
            return INVALID;
        }
        let Some(tree) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        let Some(renderer) = tree.renderer.as_mut() else {
            return STATE;
        };
        match renderer.request_named_string_signal(name, Some(value)) {
            Ok(_) => 0,
            Err(code) => code,
        }
    }
    pub(crate) fn poll_event(&mut self, id: i64, timeout: i64) -> i64 {
        if !(0..=MAX_WAIT).contains(&timeout) {
            return INVALID;
        }
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        let Some(receiver) = t.renderer.as_ref().and_then(|r| r.events.as_ref()) else {
            return STATE;
        };
        let event = if timeout == 0 {
            receiver.try_recv().ok()
        } else {
            receiver
                .recv_timeout(Duration::from_millis(timeout as u64))
                .ok()
        };
        let generation = t
            .renderer
            .as_ref()
            .map_or(0, |r| r.shown.load(Ordering::Acquire));
        if let Some((_, event, value)) = event.filter(|(from, ..)| *from == generation) {
            t.last_event = value;
            event
        } else {
            0
        }
    }
    pub(crate) fn event_value(&self, id: i64) -> i64 {
        self.windows
            .get(&id)
            .map(|t| t.last_event)
            .unwrap_or(HANDLE)
    }
    pub(crate) fn event_dropped(&self, id: i64) -> i64 {
        self.windows
            .get(&id)
            .and_then(|t| t.renderer.as_ref())
            .map(|r| r.dropped.load(Ordering::Relaxed).min(i64::MAX as u64) as i64)
            .unwrap_or(STATE)
    }
    pub(crate) fn background(&mut self, id: i64, value: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if !rgb(value) {
            return INVALID;
        }
        t.background = value;
        0
    }
    pub(crate) fn show(&mut self, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.ready() || !t.editable() {
            return STATE;
        }
        match launch(t, false) {
            Ok(r) => {
                t.renderer = Some(r);
                0
            }
            Err(e) => {
                eprintln!("UIKit: {e}");
                IO
            }
        }
    }
    /// Show the content built in `draft` inside the running window `id`.
    /// The draft stays usable; the window keeps its handle, title and size.
    pub(crate) fn replace_content(&mut self, id: i64, draft: i64, ms: i64) -> i64 {
        static GENERATION: AtomicU64 = AtomicU64::new(1);
        if !(100..=MAX_WAIT).contains(&ms) {
            return INVALID;
        }
        let (Some(host), Some(next)) = (self.windows.get(&id), self.windows.get(&draft)) else {
            return HANDLE;
        };
        if host.renderer.is_none()
            || !next.editable()
            || !next.ready()
            || !host.replaceable()
            || !next.replaceable()
        {
            return STATE;
        }
        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        let source = next.replacement(host, generation);
        let events = next.event_ids.clone();
        let Some(host) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        let Some(renderer) = host.renderer.as_mut() else {
            return STATE;
        };
        if !matches!(renderer.child.try_wait(), Ok(None)) {
            return IO;
        }
        let result = renderer.replace(&source, generation, events, ms);
        if result == 0 {
            host.last_event = 0;
        }
        result
    }
    pub(crate) fn wait(&mut self, id: i64, ms: i64) -> i64 {
        if !(0..=MAX_WAIT).contains(&ms) {
            return INVALID;
        }
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        let Some(r) = &mut t.renderer else {
            return STATE;
        };
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            match r.child.try_wait() {
                Ok(Some(s)) => return s.code().map(i64::from).unwrap_or(IO),
                Ok(None) if Instant::now() >= deadline => return TIMEOUT,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => return IO,
            }
        }
    }
    pub(crate) fn close(&mut self, id: i64) -> i64 {
        if self.windows.remove(&id).is_some() {
            0
        } else {
            HANDLE
        }
    }
    pub(crate) fn capture(&mut self, id: i64, path: &str, ms: i64) -> i64 {
        if !valid(path) || path.is_empty() || !(100..=MAX_WAIT).contains(&ms) {
            return INVALID;
        }
        let Some(t) = self.windows.get(&id) else {
            return HANDLE;
        };
        if t.native_scenes > 0 {
            return GLASS_UNSUPPORTED;
        }
        if !t.ready() || !t.editable() {
            return STATE;
        }
        let path = Path::new(path);
        if path.exists() {
            return STATE;
        }
        let mut r = match launch(t, true) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("UIKit: {e}");
                return IO;
            }
        };
        let shot = r.dir.0.join("capture.png");
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            if complete_png(&shot) {
                let mut dst = match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                {
                    Ok(f) => f,
                    Err(_) => return IO,
                };
                let result = fs::File::open(&shot)
                    .and_then(|mut src| std::io::copy(&mut src, &mut dst))
                    .and_then(|_| dst.flush());
                if result.is_err() {
                    drop(dst);
                    let _ = fs::remove_file(path);
                    return IO;
                }
                return 0;
            }
            match r.child.try_wait() {
                Ok(Some(_)) | Err(_) => return IO,
                Ok(None) if Instant::now() >= deadline => return TIMEOUT,
                Ok(None) => thread::sleep(Duration::from_millis(20)),
            }
        }
    }
    pub(crate) fn status(&mut self, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        match &mut t.renderer {
            None => 0,
            Some(r) => match r.child.try_wait() {
                Ok(None) => 1,
                Ok(Some(s)) if s.success() => 2,
                _ => IO,
            },
        }
    }
}

fn decode_anchor(value: i64) -> Option<(&'static str, i64)> {
    if value < 0 {
        return None;
    }
    let names = [
        "center",
        "top",
        "bottom",
        "left",
        "right",
        "topLeft",
        "topCenter",
        "topRight",
        "centerLeft",
        "centerRight",
        "bottomLeft",
        "bottomCenter",
        "bottomRight",
    ];
    names
        .get((value / 257) as usize)
        .map(|name| (*name, value % 257))
}
fn with_ui<T>(f: impl FnOnce(&mut UiState) -> T) -> T {
    // UI handles belong to the creating thread. A normal thread exit drops
    // the state and reaps its renderer(s) even if close was omitted.
    thread_local! { static SHARED: std::cell::RefCell<UiState> = std::cell::RefCell::new(UiState::default()); }
    SHARED.with(|state| f(&mut state.borrow_mut()))
}
// A one-shot typed descriptor; cloning never duplicates ownership.
type WidgetDescriptor = (i64, i64, String, [i64; 4]);
#[derive(Clone)]
pub struct Widget(std::rc::Rc<std::cell::RefCell<Option<WidgetDescriptor>>>);
impl Widget {
    fn component(route: i64, kind: i64, label: impl AsRef<str>, a: [i64; 4]) -> Self {
        let label = label.as_ref();
        Self(std::rc::Rc::new(std::cell::RefCell::new(
            (label.len() <= 4096).then(|| (route, kind, label.to_owned(), a)),
        )))
    }
    pub fn valid(&self) -> bool {
        self.0.borrow().is_some()
    }
    pub fn close(&self) -> i64 {
        if self.0.borrow_mut().take().is_some() {
            0
        } else {
            -7
        }
    }
}
pub struct Text;
#[allow(non_snake_case)]
impl Text {
    pub fn anchored(label: impl AsRef<str>, size: i64, color: i64, anchor: Anchor) -> Widget {
        Widget::component(2, 30, label, [size, color, anchor.code(), 0])
    }
    pub fn bold(label: impl AsRef<str>, size: i64, color: i64) -> Widget {
        Widget::component(2, 33, label, [size, color, 0, 0])
    }
    pub fn centered(
        label: impl AsRef<str>,
        size: i64,
        color: i64,
        width: i64,
        height: i64,
    ) -> Widget {
        Widget::component(2, 22, label, [size, color, width, height])
    }
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, size: i64, color: i64) -> Widget {
        Widget::component(1, 1, label, [size, color, 0, 0])
    }
}
pub struct Button;
#[allow(non_snake_case)]
impl Button {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, width: i64, height: i64) -> Widget {
        Widget::component(1, 2, label, [width, height, 0, 0])
    }
}
pub struct Input;
#[allow(non_snake_case)]
impl Input {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, width: i64, height: i64) -> Widget {
        Widget::component(1, 3, label, [width, height, 0, 0])
    }
}
pub struct Rectangle;
#[allow(non_snake_case)]
impl Rectangle {
    pub fn anchored(width: i64, height: i64, color: i64, anchor: Anchor) -> Widget {
        Widget::component(2, 31, "", [width, height, color, anchor.code()])
    }
    pub fn anchored_rounded(
        width: i64,
        height: i64,
        color: i64,
        radius: i64,
        anchor: Anchor,
    ) -> Widget {
        let code = anchor.code();
        let packed = if code >= 0 && (0..=256).contains(&radius) {
            radius * 4096 + code
        } else {
            -1
        };
        Widget::component(2, 31, "", [width, height, color, packed])
    }
    pub fn rounded(width: i64, height: i64, color: i64, radius: i64) -> Widget {
        Widget::component(2, 23, "", [width, height, color, radius])
    }
    #[allow(clippy::new_ret_no_self)]
    pub fn new(width: i64, height: i64, color: i64) -> Widget {
        Widget::component(1, 4, "", [width, height, color, 0])
    }
}
pub struct TextArea;
#[allow(non_snake_case)]
impl TextArea {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, width: i64, height: i64) -> Widget {
        Widget::component(1, 5, label, [width, height, 0, 0])
    }
}
pub struct Image;
#[allow(non_snake_case)]
impl Image {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(path: impl AsRef<str>, width: i64, height: i64) -> Widget {
        Widget::component(1, 6, path, [width, height, 0, 0])
    }
}
pub struct Counter;
#[allow(non_snake_case)]
impl Counter {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, initial: i64) -> Widget {
        Widget::component(1, 7, label, [initial, 0, 0, 0])
    }
}
pub struct Toggle;
#[allow(non_snake_case)]
impl Toggle {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, checked: bool) -> Widget {
        Widget::component(1, 8, label, [i64::from(checked), 0, 0, 0])
    }
}
pub struct Slider;
#[allow(non_snake_case)]
impl Slider {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(minimum: i64, maximum: i64, value: i64) -> Widget {
        Widget::component(1, 9, "", [minimum, maximum, value, 0])
    }
}
pub struct Spacer;
#[allow(non_snake_case)]
impl Spacer {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(length: i64) -> Widget {
        Widget::component(1, 10, "", [length, 0, 0, 0])
    }
}
pub struct Divider;
#[allow(non_snake_case)]
impl Divider {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(color: i64) -> Widget {
        Widget::component(1, 11, "", [color, 0, 0, 0])
    }
}
pub struct Checkbox;
#[allow(non_snake_case)]
impl Checkbox {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, checked: bool) -> Widget {
        Widget::component(2, 1, label, [i64::from(checked), 0, 0, 0])
    }
}
pub struct ProgressBar;
#[allow(non_snake_case)]
impl ProgressBar {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(value: i64, maximum: i64, width: i64, height: i64) -> Widget {
        Widget::component(2, 2, "", [value, maximum, width, height])
    }
}
pub struct Spinner;
#[allow(non_snake_case)]
impl Spinner {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(radius: i64, color: i64) -> Widget {
        Widget::component(2, 3, "", [radius, color, 0, 0])
    }
}
pub struct ButtonEvent;
#[allow(non_snake_case)]
impl ButtonEvent {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, width: i64, height: i64, event_id: i64) -> Widget {
        Widget::component(2, 4, label, [width, height, event_id, 0])
    }
}
pub struct SliderEvent;
#[allow(non_snake_case)]
impl SliderEvent {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(minimum: i64, maximum: i64, value: i64, event_id: i64) -> Widget {
        Widget::component(2, 5, "", [minimum, maximum, value, event_id])
    }
}
pub struct FlexSpacer;
#[allow(non_snake_case)]
impl FlexSpacer {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(min_length: i64) -> Widget {
        Widget::component(2, 11, "", [min_length, 0, 0, 0])
    }
}
pub struct StretchDivider;
#[allow(non_snake_case)]
impl StretchDivider {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(thickness: i64, color: i64) -> Widget {
        Widget::component(2, 12, "", [thickness, color, 0, 0])
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    kind: i64,
    spacing: i64,
    padding: i64,
    alignment: i64,
    height: i64,
}
pub struct HStack;
impl HStack {
    pub fn fill(spacing: i64, padding: i64, alignment: i64) -> Layout {
        Layout {
            kind: 16,
            spacing,
            padding,
            alignment,
            height: -1,
        }
    }
    #[allow(clippy::new_ret_no_self)]
    pub fn new(spacing: i64, padding: i64, alignment: i64) -> Layout {
        Layout {
            kind: 16,
            spacing,
            padding,
            alignment,
            height: 0,
        }
    }
}
pub struct VStack;
impl VStack {
    pub fn fill(spacing: i64, padding: i64, alignment: i64) -> Layout {
        Layout {
            kind: 17,
            spacing,
            padding,
            alignment,
            height: -1,
        }
    }
    #[allow(clippy::new_ret_no_self)]
    pub fn new(spacing: i64, padding: i64, alignment: i64) -> Layout {
        Layout {
            kind: 17,
            spacing,
            padding,
            alignment,
            height: 0,
        }
    }
}
pub struct ZStack;
impl ZStack {
    pub fn sized(width: i64, height: i64, alignment: i64, padding: i64) -> Layout {
        Layout {
            kind: 18,
            spacing: if width > 0 { width } else { -1 },
            padding,
            alignment,
            height,
        }
    }
    #[allow(clippy::new_ret_no_self)]
    pub fn new(height: i64, alignment: i64, padding: i64) -> Layout {
        Layout {
            kind: 18,
            spacing: 0,
            padding,
            alignment,
            height,
        }
    }
}
pub struct Grid;
impl Grid {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(columns: i64, gap: i64, cell_height: i64) -> Layout {
        Layout {
            kind: 6,
            spacing: columns,
            padding: gap,
            alignment: cell_height,
            height: 0,
        }
    }
}
pub struct Scroll;
impl Scroll {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(width: i64, height: i64, gap: i64) -> Layout {
        Layout {
            kind: 7,
            spacing: width,
            padding: height,
            alignment: gap,
            height: 0,
        }
    }
}
pub struct ListView;
impl ListView {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(width: i64, height: i64, item_height: i64) -> Layout {
        Layout {
            kind: 8,
            spacing: width,
            padding: height,
            alignment: item_height,
            height: 0,
        }
    }
}
pub struct TabBar;
impl TabBar {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(width: i64, height: i64, selected: i64, event_id: i64) -> Layout {
        Layout {
            kind: 9,
            spacing: width,
            padding: height,
            alignment: selected,
            height: event_id,
        }
    }
}
pub struct TabItem;
impl TabItem {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>) -> Widget {
        Widget::component(2, 10, label, [0, 0, 0, 0])
    }
}
pub struct Align;
#[allow(non_snake_case)]
impl Align {
    pub fn start() -> i64 {
        0
    }
    pub fn center() -> i64 {
        1
    }
    pub fn end() -> i64 {
        2
    }
    pub fn stretch() -> i64 {
        3
    }
    pub fn top_leading() -> i64 {
        4
    }
    pub fn top() -> i64 {
        5
    }
    pub fn top_trailing() -> i64 {
        6
    }
    pub fn leading() -> i64 {
        7
    }
    pub fn trailing() -> i64 {
        8
    }
    pub fn bottom_leading() -> i64 {
        9
    }
    pub fn bottom() -> i64 {
        10
    }
    pub fn bottom_trailing() -> i64 {
        11
    }
}
pub struct Color;
impl Color {
    pub fn rgb(r: i64, g: i64, b: i64) -> i64 {
        if [r, g, b].iter().any(|x| !(0..=255).contains(x)) {
            return -1;
        }
        r * 65536 + g * 256 + b
    }
    pub fn black() -> i64 {
        Self::rgb(0, 0, 0)
    }
    pub fn white() -> i64 {
        Self::rgb(255, 255, 255)
    }
    pub fn red() -> i64 {
        Self::rgb(255, 0, 0)
    }
    pub fn green() -> i64 {
        Self::rgb(0, 255, 0)
    }
    pub fn blue() -> i64 {
        Self::rgb(0, 0, 255)
    }
    pub fn gray() -> i64 {
        Self::rgb(128, 128, 128)
    }
    pub fn cyan() -> i64 {
        Self::rgb(0, 255, 255)
    }
    pub fn orange() -> i64 {
        Self::rgb(255, 165, 0)
    }
    pub fn purple() -> i64 {
        Self::rgb(128, 0, 128)
    }
    pub fn yellow() -> i64 {
        Self::rgb(255, 255, 0)
    }
    pub fn pink() -> i64 {
        Self::rgb(255, 105, 180)
    }
}
#[derive(Clone, Copy)]
pub struct Anchor {
    position: i64,
    margin: i64,
}
#[allow(non_snake_case)]
impl Anchor {
    fn code(&self) -> i64 {
        if !(0..=12).contains(&self.position) || !(0..=256).contains(&self.margin) {
            -1
        } else {
            self.position * 257 + self.margin
        }
    }
    pub fn center(margin: i64) -> Self {
        Self {
            position: 0,
            margin,
        }
    }
    pub fn top(margin: i64) -> Self {
        Self {
            position: 1,
            margin,
        }
    }
    pub fn bottom(margin: i64) -> Self {
        Self {
            position: 2,
            margin,
        }
    }
    pub fn left(margin: i64) -> Self {
        Self {
            position: 3,
            margin,
        }
    }
    pub fn right(margin: i64) -> Self {
        Self {
            position: 4,
            margin,
        }
    }
    pub fn top_left(margin: i64) -> Self {
        Self {
            position: 5,
            margin,
        }
    }
    pub fn top_center(margin: i64) -> Self {
        Self {
            position: 6,
            margin,
        }
    }
    pub fn top_right(margin: i64) -> Self {
        Self {
            position: 7,
            margin,
        }
    }
    pub fn center_left(margin: i64) -> Self {
        Self {
            position: 8,
            margin,
        }
    }
    pub fn center_right(margin: i64) -> Self {
        Self {
            position: 9,
            margin,
        }
    }
    pub fn bottom_left(margin: i64) -> Self {
        Self {
            position: 10,
            margin,
        }
    }
    pub fn bottom_center(margin: i64) -> Self {
        Self {
            position: 11,
            margin,
        }
    }
    pub fn bottom_right(margin: i64) -> Self {
        Self {
            position: 12,
            margin,
        }
    }
}
pub struct RadioButton;
#[allow(non_snake_case)]
impl RadioButton {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(label: impl AsRef<str>, group: i64, selected: bool) -> Widget {
        Widget::component(2, 32, label, [group, i64::from(selected), 0, 0])
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub handle: i64,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
#[allow(non_snake_case)]
impl Window {
    pub fn new(title: impl AsRef<str>, width: i64, height: i64) -> Self {
        Self {
            handle: with_ui(|ui| ui.create(title.as_ref(), width, height)),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn status(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else {
            with_ui(|ui| ui.status(self.handle))
        }
    }
    pub fn valid(&self) -> bool {
        self.status() >= 0
    }
    pub fn background(&self, color: i64) -> i64 {
        with_ui(|ui| ui.background(self.handle, color))
    }
    pub fn text(&self, text: impl AsRef<str>, size: i64, color: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 1, text.as_ref(), size, color, 0))
    }
    pub fn button(&self, text: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 2, text.as_ref(), width, height, 0))
    }
    pub fn input(&self, text: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 3, text.as_ref(), width, height, 0))
    }
    pub fn rectangle(&self, width: i64, height: i64, color: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 4, "", width, height, color))
    }
    pub fn text_area(&self, text: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 5, text.as_ref(), width, height, 0))
    }
    pub fn image(&self, path: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 6, path.as_ref(), width, height, 0))
    }
    pub fn counter(&self, text: impl AsRef<str>, initial: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 7, text.as_ref(), initial, 0, 0))
    }
    pub fn toggle(&self, text: impl AsRef<str>, checked: bool) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 8, text.as_ref(), i64::from(checked), 0, 0))
    }
    pub fn slider(&self, min: i64, max: i64, value: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 9, "", min, max, value))
    }
    pub fn spacer(&self, length: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 10, "", length, 0, 0))
    }
    pub fn divider(&self, color: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 11, "", color, 0, 0))
    }
    pub fn begin_stack(&self, horizontal: bool, gap: i64, padding: i64) -> i64 {
        with_ui(|ui| ui.begin(self.handle, horizontal, gap, padding))
    }
    pub fn end_stack(&self) -> i64 {
        with_ui(|ui| ui.end(self.handle))
    }
    pub fn checkbox(&self, label: impl AsRef<str>, checked: bool) -> i64 {
        with_ui(|ui| {
            ui.convenience(
                self.handle,
                1,
                label.as_ref(),
                [i64::from(checked), 0, 0, 0],
            )
        })
    }
    pub fn progress(&self, value: i64, max: i64, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 2, "", [value, max, width, height]))
    }
    pub fn spinner(&self, radius: i64, color: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 3, "", [radius, color, 0, 0]))
    }
    pub fn button_event(
        &self,
        label: impl AsRef<str>,
        width: i64,
        height: i64,
        event_id: i64,
    ) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 4, label.as_ref(), [width, height, event_id, 0]))
    }
    pub fn slider_event(&self, min: i64, max: i64, value: i64, event_id: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 5, "", [min, max, value, event_id]))
    }
    pub fn begin_grid(&self, columns: i64, gap: i64, cell_height: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 6, "", [columns, gap, cell_height, 0]))
    }
    pub fn begin_scroll(&self, width: i64, height: i64, gap: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 7, "", [width, height, gap, 0]))
    }
    pub fn begin_list(&self, width: i64, height: i64, item_height: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 8, "", [width, height, item_height, 0]))
    }
    pub fn begin_tabs(&self, width: i64, height: i64, selected: i64, event_id: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 9, "", [width, height, selected, event_id]))
    }
    pub fn tab(&self, label: impl AsRef<str>) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 10, label.as_ref(), [0, 0, 0, 0]))
    }
    pub fn widget(&self, component: Widget) -> i64 {
        let Some((route, kind, label, args)) = component.0.borrow_mut().take() else {
            return -7;
        };
        if route == 1 {
            with_ui(|ui| ui.widget(self.handle, kind, &label, args[0], args[1], args[2]))
        } else {
            with_ui(|ui| ui.convenience(self.handle, kind, &label, args))
        }
    }
    pub fn begin(&self, layout: Layout) -> i64 {
        if !(16..=18).contains(&layout.kind) && !(6..=9).contains(&layout.kind) {
            return -3;
        }
        with_ui(|ui| {
            ui.convenience(
                self.handle,
                layout.kind,
                "",
                [
                    layout.spacing,
                    layout.padding,
                    layout.alignment,
                    layout.height,
                ],
            )
        })
    }
    pub fn layout(&self, layout: Layout) -> i64 {
        if !(16..=18).contains(&layout.kind) {
            return -3;
        }
        with_ui(|ui| {
            ui.convenience(
                self.handle,
                layout.kind + 3,
                "",
                [
                    layout.spacing,
                    layout.padding,
                    layout.alignment,
                    layout.height,
                ],
            )
        })
    }
    pub fn end(&self) -> i64 {
        with_ui(|ui| ui.end(self.handle))
    }
    pub fn widget_json(
        &self,
        kind: impl AsRef<str>,
        label: impl AsRef<str>,
        properties_json: impl AsRef<str>,
    ) -> i64 {
        with_ui(|ui| {
            ui.element(
                self.handle,
                kind.as_ref(),
                label.as_ref(),
                properties_json.as_ref(),
                false,
            )
        })
    }
    pub fn root_layout(&self, kind: impl AsRef<str>, properties_json: impl AsRef<str>) -> i64 {
        with_ui(|ui| ui.root_layout(self.handle, kind.as_ref(), properties_json.as_ref()))
    }
    pub fn begin_hstack(&self, properties_json: impl AsRef<str>) -> i64 {
        self.begin_container("HStack", properties_json)
    }
    pub fn begin_vstack(&self, properties_json: impl AsRef<str>) -> i64 {
        self.begin_container("VStack", properties_json)
    }
    pub fn begin_zstack(&self, properties_json: impl AsRef<str>) -> i64 {
        self.begin_container("ZStack", properties_json)
    }
    pub fn begin_stack_aligned(
        &self,
        horizontal: bool,
        spacing: i64,
        padding: i64,
        alignment: impl AsRef<str>,
    ) -> i64 {
        with_ui(|ui| {
            ui.convenience(
                self.handle,
                13,
                alignment.as_ref(),
                [i64::from(horizontal), spacing, padding, 0],
            )
        })
    }
    pub fn flex_spacer(&self, min_length: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 11, "", [min_length, 0, 0, 0]))
    }
    pub fn stretch_divider(&self, thickness: i64, color: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 12, "", [thickness, color, 0, 0]))
    }
    pub fn begin_container(&self, kind: impl AsRef<str>, properties_json: impl AsRef<str>) -> i64 {
        with_ui(|ui| {
            ui.element(
                self.handle,
                kind.as_ref(),
                "",
                properties_json.as_ref(),
                true,
            )
        })
    }
    pub fn end_container(&self) -> i64 {
        self.end_stack()
    }
    pub fn signal_slider(&self, signal: i64, minimum: i64, maximum: i64, value: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 14, "", [signal, minimum, maximum, value]))
    }
    pub fn signal_int(&self, signal: i64, initial: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 15, "", [signal, initial, 0, 0]))
    }
    pub fn signal_bool(&self, signal: i64, initial: bool) -> i64 {
        self.signal_int(signal, i64::from(initial))
    }
    pub fn signal_string(&self, signal: i64, initial: impl AsRef<str>) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 24, initial.as_ref(), [signal, 0, 0, 0]))
    }
    pub fn open_mui(path: impl AsRef<str>) -> Self {
        Self {
            handle: with_ui(|ui| ui.open_mui(path.as_ref())),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn get_named_i32(&self, name: impl AsRef<str>) -> SignalRead {
        SignalRead::from_raw(with_ui(|ui| {
            ui.signal_get_named(self.handle, name.as_ref())
        }))
    }
    pub fn set_named_i32(&self, name: impl AsRef<str>, value: i64) -> i64 {
        with_ui(|ui| ui.signal_set_named(self.handle, name.as_ref(), value))
    }
    pub fn get_named_bool(&self, name: impl AsRef<str>) -> bool {
        let r = self.get_named_i32(name);
        r.ok() && r.value() != 0
    }
    pub fn set_named_bool(&self, name: impl AsRef<str>, value: bool) -> i64 {
        self.set_named_i32(name, i64::from(value))
    }
    pub fn get_named_string(&self, name: impl AsRef<str>) -> SignalText {
        SignalText::read(|out| {
            with_ui(|ui| ui.signal_get_named_string(self.handle, name.as_ref(), out))
        })
    }
    pub fn set_named_string(&self, name: impl AsRef<str>, value: impl AsRef<str>) -> i64 {
        with_ui(|ui| ui.signal_set_named_string(self.handle, name.as_ref(), value.as_ref()))
    }
    pub fn progress_percent(&self, value: i64, width: i64, height: i64) -> i64 {
        if !(0..=100).contains(&value) {
            return -3;
        }
        self.progress(value, 100, width, height)
    }
    pub fn try_poll_event(&self) -> i64 {
        self.poll_event(0)
    }
    pub fn poll_event(&self, timeout: i64) -> i64 {
        with_ui(|ui| ui.poll_event(self.handle, timeout))
    }
    pub fn event_value(&self) -> i64 {
        with_ui(|ui| ui.event_value(self.handle))
    }
    pub fn dropped_events(&self) -> i64 {
        with_ui(|ui| ui.event_dropped(self.handle))
    }
    pub fn show(&self) -> i64 {
        with_ui(|ui| ui.show(self.handle))
    }
    pub fn replace_content(&self, draft: Window, timeout: i64) -> i64 {
        with_ui(|ui| ui.replace_content(self.handle, draft.handle, timeout))
    }
    pub fn wait(&self, timeout: i64) -> i64 {
        with_ui(|ui| ui.wait(self.handle, timeout))
    }
    pub fn capture(&self, path: impl AsRef<str>, timeout: i64) -> i64 {
        with_ui(|ui| ui.capture(self.handle, path.as_ref(), timeout))
    }
    pub fn close(&self) -> i64 {
        with_ui(|ui| ui.close(self.handle))
    }
}
/// A typed read result; inspect status before using value. No cached value
/// is returned when the renderer is incompatible, closed or times out.
#[derive(Clone, Copy, Debug)]
pub struct SignalRead {
    code: i64,
    number: i64,
}
impl SignalRead {
    fn from_raw(raw: i64) -> Self {
        if raw > 0 && raw <= 4294967296 {
            Self {
                code: 0,
                number: raw - 2147483649,
            }
        } else {
            Self {
                code: if raw < 0 { raw } else { IO },
                number: 0,
            }
        }
    }
    pub fn status(&self) -> i64 {
        self.code
    }
    pub fn value(&self) -> i64 {
        self.number
    }
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}
#[derive(Clone, Copy, Debug)]
pub struct SignalBridge {
    window: Window,
    signal: i64,
}
impl SignalBridge {
    pub fn bind(window: Window, signal: i64) -> Self {
        Self { window, signal }
    }
    pub fn bind_named(window: Window, name: impl AsRef<str>) -> NamedSignalBridge {
        NamedSignalBridge::bind(window, name)
    }
    pub fn get_i32(&self) -> SignalRead {
        SignalRead::from_raw(with_ui(|ui| ui.signal_get(self.window.handle, self.signal)))
    }
    pub fn set_i32(&self, value: i64) -> i64 {
        with_ui(|ui| ui.signal_set(self.window.handle, self.signal, value))
    }
    pub fn get_bool(&self) -> bool {
        let r = self.get_i32();
        r.ok() && r.value() != 0
    }
    pub fn set_bool(&self, value: bool) -> i64 {
        self.set_i32(i64::from(value))
    }
    pub fn get_string(&self) -> SignalText {
        SignalText::read(|out| {
            with_ui(|ui| ui.signal_get_string(self.window.handle, self.signal, out))
        })
    }
    pub fn set_string(&self, value: impl AsRef<str>) -> i64 {
        with_ui(|ui| ui.signal_set_string(self.window.handle, self.signal, value.as_ref()))
    }
}
/// A managed text result. Clones share one lifetime; close releases the value.
#[derive(Clone)]
pub struct SignalText {
    code: i64,
    data: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}
impl SignalText {
    fn failure(code: i64) -> Self {
        Self {
            code,
            data: std::rc::Rc::new(std::cell::RefCell::new(None)),
        }
    }
    fn read(f: impl FnOnce(&mut [u8]) -> i64) -> Self {
        let mut data = vec![0; 4096];
        let n = f(&mut data);
        if n < 0 {
            return Self::failure(n);
        }
        if n as usize > data.len() {
            return Self::failure(IO);
        }
        data.truncate(n as usize);
        match String::from_utf8(data) {
            Ok(text) => Self {
                code: 0,
                data: std::rc::Rc::new(std::cell::RefCell::new(Some(text))),
            },
            Err(_) => Self::failure(IO),
        }
    }
    pub fn status(&self) -> i64 {
        if self.code < 0 {
            self.code
        } else if self.data.borrow().is_some() {
            0
        } else {
            STATE
        }
    }
    pub fn ok(&self) -> bool {
        self.status() == 0
    }
    pub fn text(&self) -> String {
        self.data.borrow().clone().unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        if self.data.borrow_mut().take().is_some() {
            0
        } else {
            STATE
        }
    }
}
#[derive(Clone)]
pub struct NamedSignalBridge {
    window: Window,
    name: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}
impl NamedSignalBridge {
    pub fn bind(window: Window, name: impl AsRef<str>) -> Self {
        let name = name.as_ref();
        Self {
            window,
            name: std::rc::Rc::new(std::cell::RefCell::new(
                (!name.is_empty() && name.len() <= 64).then(|| name.to_owned()),
            )),
        }
    }
    pub fn get_i32(&self) -> SignalRead {
        self.name
            .borrow()
            .as_deref()
            .map_or(SignalRead::from_raw(INVALID), |n| {
                self.window.get_named_i32(n)
            })
    }
    pub fn set_i32(&self, value: i64) -> i64 {
        self.name
            .borrow()
            .as_deref()
            .map_or(INVALID, |n| self.window.set_named_i32(n, value))
    }
    pub fn get_bool(&self) -> bool {
        let r = self.get_i32();
        r.ok() && r.value() != 0
    }
    pub fn set_bool(&self, value: bool) -> i64 {
        self.set_i32(i64::from(value))
    }
    pub fn get_string(&self) -> SignalText {
        self.name.borrow().as_deref().map_or_else(
            || SignalText::failure(INVALID),
            |n| self.window.get_named_string(n),
        )
    }
    pub fn set_string(&self, value: impl AsRef<str>) -> i64 {
        self.name
            .borrow()
            .as_deref()
            .map_or(INVALID, |n| self.window.set_named_string(n, value))
    }
    pub fn close(&self) -> i64 {
        if self.name.borrow_mut().take().is_some() {
            0
        } else {
            STATE
        }
    }
}

/// App-owned click-through native desktop backdrop overlay, Windows only.
/// No raw HWNDs or captured pixels are exposed to the caller.
#[derive(Clone, Copy)]
pub struct DesktopGlass {
    handle: i64,
}
impl DesktopGlass {
    pub fn available() -> bool {
        with_ui(|ui| ui.glass_available()) == 1
    }
    pub fn new(x: i64, y: i64, width: i64, height: i64) -> Self {
        Self {
            handle: with_ui(|ui| ui.glass_create(x, y, width, height)),
        }
    }
    pub fn valid(&self) -> bool {
        self.status() >= 0
    }
    pub fn status(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else {
            with_ui(|ui| ui.glass_status(self.handle))
        }
    }
    pub fn radius(&self, radius: i64) -> i64 {
        with_ui(|ui| ui.glass_radius(self.handle, radius))
    }
    pub fn show(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else {
            with_ui(|ui| ui.glass_show(self.handle))
        }
    }
    pub fn wait(&self, timeout: i64) -> i64 {
        with_ui(|ui| ui.glass_wait(self.handle, timeout))
    }
    pub fn close(&self) -> i64 {
        with_ui(|ui| ui.glass_close(self.handle))
    }
}
pub fn desktop_glass(x: i64, y: i64, width: i64, height: i64) -> DesktopGlass {
    DesktopGlass::new(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_content_is_tagged_and_checked() {
        let mut ui = UiState::default();
        let host = ui.create("Host", 400, 300);
        let draft = ui.create("Draft", 200, 100);
        assert_eq!(
            ui.convenience(draft, 4, "mika_ui_value_1", [100, 40, 7, 0]),
            0
        );
        assert_eq!(ui.convenience(draft, 5, "", [0, 10, 5, 8]), 0);
        assert_eq!(ui.replace_content(host, draft, 1000), STATE);
        assert_eq!(ui.replace_content(host, 99, 1000), HANDLE);
        assert_eq!(ui.replace_content(host, draft, 5), INVALID);
        let source = ui.windows[&draft].replacement(&ui.windows[&host], 3);
        assert!(
            source.contains("name: \"Host\"\n width: 400\n height: 300"),
            "{source}"
        );
        assert!(source.contains("__MIKASA_UI_EVENT_3__:7:1"), "{source}");
        assert!(source.contains("__MIKASA_UI_EVENT_3__:8:"), "{source}");
        assert!(source.contains("__MIKASA_UI_SHOWN__:3"), "{source}");
        assert!(
            source.contains("mut mika_ui_value_3_1 = signal(5)"),
            "{source}"
        );
        assert!(source.contains("\"mika_ui_value_1\""), "{source}");
        assert!(!source.contains("__MIKASA_UI_EVENT__:"), "{source}");
    }
    #[test]
    fn integer_signal_source_and_protocol_are_checked() {
        let mut ui = UiState::default();
        let id = ui.create("Signal", 400, 300);
        assert_eq!(ui.convenience(id, 14, "", [1, -8, 8, 4]), 0);
        assert_eq!(ui.convenience(id, 15, "", [2, -2147483648, 0, 0]), 0);
        assert_eq!(ui.convenience(id, 15, "", [2, 0, 0, 0]), INVALID);
        assert_eq!(ui.signal_get(id, 1), STATE);
        assert_eq!(ui.signal_set(id, 1, 9), INVALID);
        let source = ui.test_source(id);
        assert!(source.contains("mut mika_bridge_1 = signal(4)"));
        assert!(source.contains("Text(\"${mika_bridge_1}\")"));
        assert!(source.contains("Slider(bind: mika_bridge_1, min: -8, max: 8)"));
        assert!(matches!(
            signal_message("__MIKASA_SIGNAL_REPLY__:1:7:0:-2147483648"),
            Some(SignalMessage::Reply {
                seq: 7,
                status: 0,
                value: i32::MIN
            })
        ));
        assert!(signal_message("__MIKASA_SIGNAL_REPLY__:2:7:0:9").is_none());
        assert!(signal_message("__MIKASA_SIGNAL_REPLY__:1:0:0:9").is_none());
        assert!(signal_message("__MIKASA_SIGNAL_REPLY__:1:7:0:2147483648").is_none());
        assert!(signal_message("__MIKASA_SIGNAL_REPLY__:1:7:-3:99").is_none());
        assert!(signal_message("__MIKASA_SIGNAL_READY__:1:sdl").is_none());
    }
    #[test]
    fn validated_controls_and_unique_event_ids() {
        let mut ui = UiState::default();
        let a = ui.create("a", 480, 400);
        let b = ui.create("b", 480, 400);
        assert_eq!(
            ui.element(a, "Grid", "", r#"{"columns":2,"gap":8}"#, true),
            0
        );
        assert_eq!(
            ui.element(a, "Checkbox", "one", r#"{"id":"one","value":true}"#, false),
            0
        );
        assert_eq!(
            ui.element(a, "Checkbox", "duplicate", r#"{"id":"one"}"#, false),
            INVALID
        );
        assert_eq!(
            ui.element(b, "Checkbox", "one", r#"{"id":"one","value":false}"#, false),
            0
        );
        assert_eq!(
            ui.element(a, "Button", "bad", r#"{"onClick":"raw"}"#, false),
            INVALID
        );
        assert_eq!(
            ui.element(a, "Text", "bad", r##"{"color":"#12ff;bad"}"##, false),
            INVALID
        );
        assert_eq!(
            ui.element(
                a,
                "Button",
                "good",
                r##"{"eventId":42,"background":"#4169e1"}"##,
                false
            ),
            0
        );
        assert_eq!(
            ui.element(
                a,
                "Slider",
                "",
                r#"{"min":0,"max":100,"value":25,"eventId":42}"#,
                false
            ),
            INVALID
        );
        assert_eq!(
            ui.element(
                a,
                "Slider",
                "",
                r#"{"min":0,"max":100,"value":25,"eventId":43}"#,
                false
            ),
            0
        );
        assert_eq!(
            ui.element(a, "Slider", "", r#"{"min":2,"max":1}"#, false),
            INVALID
        );
        assert_eq!(ui.element(a, "TabItem", "bad", "{}", false), STATE);
        assert_eq!(ui.end(a), 0);
        assert_eq!(
            ui.element(a, "TabBar", "", r#"{"selected":0,"eventId":44}"#, true),
            0
        );
        assert_eq!(ui.widget(a, 1, "invalid child", 12, 0, 0), STATE);
        assert_eq!(ui.element(a, "TabItem", "real tab", "{}", false), 0);
        assert_eq!(ui.end(a), 0);
        let source = ui.windows[&a].source();
        assert!(source.contains("Grid("));
        assert!(source.contains("Checkbox("));
        assert!(source.contains("__MIKASA_UI_EVENT__:42:1"));
        assert!(source.contains("__MIKASA_UI_EVENT__:43:{}"));
        assert!(!source.contains("arbitrary"));
        assert_eq!(ui.poll_event(a, 0), STATE);
        assert_eq!(ui.close(a), 0);
        assert_eq!(ui.close(b), 0);
    }
    // This tests only the bounded subprocess protocol against a deliberate
    // fake peer. It is NOT a Windows renderer or capture witness.
    #[cfg(unix)]
    #[test]
    fn desktop_glass_protocol_requires_exact_live_ready_and_reaps_peer() {
        use std::os::unix::fs::PermissionsExt;
        let dir = WorkDir::new().unwrap();
        let host = dir.0.join("fixture");
        let geometry = GlassGeometry::new(0, 0, 200, 100).unwrap();
        let write_fixture = |line: &str| {
            fs::write(
                &host,
                format!("#!/bin/sh\nprintf '%s\\n' '{line}'\ncat >/dev/null\n"),
            )
            .unwrap();
            fs::set_permissions(&host, fs::Permissions::from_mode(0o700)).unwrap();
        };
        write_fixture("__MIKASA_GLASS_READY__:1:win32:live");
        let mut renderer = launch_glass_at(&host, geometry).unwrap();
        assert!(matches!(renderer.child.try_wait(), Ok(None)));
        renderer.lease.take();
        assert!(renderer.child.wait().unwrap().success());
        write_fixture("__MIKASA_GLASS_READY__:1:gtk:live");
        assert!(matches!(launch_glass_at(&host, geometry), Err(IO)));
        write_fixture("__MIKASA_GLASS_READY__:1:win32:simulated");
        assert!(matches!(launch_glass_at(&host, geometry), Err(IO)));
        assert!(!DesktopGlass::available());
    }

    #[test]
    fn desktop_glass_geometry_and_unsupported_host() {
        assert!(GlassGeometry::new(-100, 20, 512, 256).is_some());
        assert!(GlassGeometry::new(0, 0, 0, 1).is_none());
        assert!(GlassGeometry::new(0, 0, 2048, 2048).is_none());
        assert!(GlassGeometry::new(i64::MAX, 0, 10, 10).is_none());
        if !cfg!(windows) {
            assert!(!DesktopGlass::available());
            let glass = desktop_glass(0, 0, 200, 100);
            assert!(!glass.valid());
            assert_eq!(glass.status(), GLASS_UNSUPPORTED);
            assert_eq!(glass.show(), GLASS_UNSUPPORTED);
            assert_eq!(glass.close(), HANDLE);
        }
    }

    #[test]
    fn handles_and_escaped_literals() {
        let mut u = UiState::default();
        let id = u.create("A", 480, 320);
        assert!(id > 0);
        let literal = format!("x\") {{ Text(\"bad {}{{count0}}", '$');
        assert_eq!(u.widget(id, 1, &literal, 18, 0xffffff, 0), 0);
        assert_eq!(u.begin(id, true, 8, 4), 0);
        assert_eq!(u.widget(id, 7, "Count", 0, 0, 0), 0);
        assert_eq!(u.show(id), STATE);
        assert_eq!(u.end(id), 0);
        assert_eq!(u.end(id), STATE);
        let source = u.windows[&id].source();
        assert!(source.contains("\\x24{count0}"));
        assert!(source.contains("onClick:"));
        assert_eq!(u.widget(id, 4, "", -1, 10, 0), INVALID);
        assert_eq!(u.close(id), 0);
        assert_eq!(u.status(id), HANDLE);
    }
}

// Static, typed programmatic native Scene3D built from the actual Mocida MUI
// schema. No caller-supplied expressions, raw MUI or arbitrary GPU handles.
const SCENE_UNSUPPORTED: i64 = -13;
const SCENE_ASSET_LIMIT: usize = 16 * 1024 * 1024;
const SCENE_ITEM_LIMIT: usize = 128;
struct SceneAsset {
    name: String,
    bytes: Vec<u8>,
}
struct SceneDraft {
    height: i64,
    background: i64,
    profile: i64,
    projection: i64,
    camera: [i64; 6],
    body: String,
    items: usize,
    meshes: usize,
    lights: usize,
    planes: usize,
    extended: bool,
    has_caster: bool,
    shadow_map: bool,
    assets: Vec<SceneAsset>,
}
fn strict_scene_ready(line: &str) -> bool {
    let expected = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "appkit"
    } else if cfg!(target_os = "linux") {
        "gtk3"
    } else {
        return false;
    };
    line.trim_end_matches(['\r', '\n'])
        .strip_prefix("mui-dev: ui-backend=")
        == Some(expected)
}
fn scene_angle(v: i64) -> bool {
    (-360..=360).contains(&v)
}
fn scene_coord(v: i64) -> bool {
    (-1_000_000..=1_000_000).contains(&v)
}
fn scene_pct(v: i64) -> bool {
    (0..=100).contains(&v)
}
fn scene_asset(path: &str, ext: &[&str], limit: usize, name: String) -> Result<SceneAsset, i64> {
    if path.is_empty() || !valid(path) {
        return Err(INVALID);
    }
    let p = Path::new(path);
    let suffix = p
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or(INVALID)?;
    if !ext.contains(&suffix.as_str()) {
        return Err(INVALID);
    }
    // Explicit trusted local assets only; no URI, dynamic source, directories,
    // symlinks or unlimited reads. The Mocida decoder validates asset contents.
    let meta = fs::symlink_metadata(p).map_err(|_| IO)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
        return Err(INVALID);
    }
    let file = fs::File::open(p).map_err(|_| IO)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.is_empty() || bytes.len() > limit {
        return Err(LIMIT);
    }
    Ok(SceneAsset {
        name: format!("{name}.{suffix}"),
        bytes,
    })
}
impl SceneDraft {
    fn source(&self) -> String {
        let [x, y, z, yaw, pitch, zoom] = self.camera;
        let mode = if self.projection == 0 { "3d" } else { "25d" };
        let shader = if self.profile == 0 { "unlit" } else { "hd2d" };
        format!(" Scene3D(mode: \"{mode}\", shader: \"{shader}\", height: {}, background: #{:06x}, camX: {x}, camY: {y}, camZ: {z}, yaw: {yaw}, pitch: {pitch}, zoom: {:.2}) {{\n{} }}\n",self.height,self.background,zoom as f64/100.,self.body)
    }
    fn ready(&self) -> bool {
        if self.meshes == 0 {
            return false;
        }
        match self.profile {
            0 => self.lights == 0,
            1 => self.lights == 1 && self.planes == 1 && self.has_caster,
            2 => self.lights > 0 && self.extended,
            3 => self.shadow_map && self.has_caster,
            _ => false,
        }
    }
}
impl UiState {
    pub(crate) fn scene_create(
        &mut self,
        height: i64,
        background: i64,
        profile: i64,
        projection: i64,
    ) -> i64 {
        if !(1..=4096).contains(&height)
            || !rgb(background)
            || !(0..=3).contains(&profile)
            || !(0..=1).contains(&projection)
        {
            return INVALID;
        }
        // Advanced D3D12 profiles have no equivalent strict Metal/Vulkan
        // pipeline today. An older Windows host rejects map properties during
        // strict mounting rather than silently substituting planar or BVH.
        if profile >= 2 && !cfg!(windows) {
            return SCENE_UNSUPPORTED;
        }
        if self.scenes.len() >= 16 {
            return LIMIT;
        }
        let Some(id) = self.next.checked_add(1) else {
            return LIMIT;
        };
        self.next = id;
        self.scenes.insert(
            id,
            SceneDraft {
                height,
                background,
                profile,
                projection,
                camera: [0, 0, 0, 0, 0, 100],
                body: String::new(),
                items: 0,
                meshes: 0,
                lights: 0,
                planes: 0,
                extended: false,
                has_caster: false,
                shadow_map: false,
                assets: Vec::new(),
            },
        );
        id
    }
    pub(crate) fn scene_camera(&mut self, id: i64, camera: [i64; 6]) -> i64 {
        let Some(s) = self.scenes.get_mut(&id) else {
            return HANDLE;
        };
        if !camera[..3].iter().copied().all(scene_coord)
            || !scene_angle(camera[3])
            || !(-89..=89).contains(&camera[4])
            || !(2..=1000).contains(&camera[5])
        {
            return INVALID;
        }
        s.camera = camera;
        0
    }
    // [x,y,z,scale,yaw,pitch,roll,color,roughness%,metallic%,opacity%,casts_shadow]
    // Default material (-1 roughness/metallic/opacity) omits those properties
    // so the renderer retains its original opaque/planar path.
    pub(crate) fn scene_mesh(&mut self, id: i64, shape: &str, albedo: &str, v: [i64; 12]) -> i64 {
        let Some(s) = self.scenes.get_mut(&id) else {
            return HANDLE;
        };
        let [x, y, z, scale, yaw, pitch, roll, color, roughness, metallic, opacity, shadow] = v;
        if s.items >= SCENE_ITEM_LIMIT {
            return LIMIT;
        }
        if ![x, y, z].into_iter().all(scene_coord)
            || !(1..=1_000_000).contains(&scale)
            || ![yaw, pitch, roll].into_iter().all(scene_angle)
            || !rgb(color)
            || !(0..=1).contains(&shadow)
        {
            return INVALID;
        }
        let extended = roughness >= 0 || metallic >= 0 || opacity >= 0;
        if [roughness, metallic, opacity]
            .into_iter()
            .any(|v| v != -1 && !scene_pct(v))
        {
            return INVALID;
        }
        if extended && s.profile < 2 {
            return SCENE_UNSUPPORTED;
        }
        let plane = shape == "plane";
        if plane && shadow != 0
            || (s.profile == 0 && shadow != 0)
            || (s.profile == 1 && plane && (yaw != 0 || pitch != 0 || roll != 0 || s.planes > 0))
        {
            return INVALID;
        }
        let primitive = matches!(shape, "box" | "pyramid" | "plane");
        if primitive && !albedo.is_empty() {
            return INVALID;
        }
        let mut staged = Vec::new();
        let shape_name = if primitive {
            shape.to_owned()
        } else {
            // Planar shadows use the documented static primitive subset only;
            // GLB can carry material/animation features that alter the path.
            if s.profile == 1 {
                return SCENE_UNSUPPORTED;
            }
            let asset = match scene_asset(
                shape,
                &["obj", "glb"],
                8 * 1024 * 1024,
                format!("scene-{id}-{}-mesh", s.items),
            ) {
                Ok(a) => a,
                Err(e) => return e,
            };
            let name = asset.name.clone();
            staged.push(asset);
            name
        };
        let albedo_name = if albedo.is_empty() {
            None
        } else {
            if !shape_name.ends_with(".obj") {
                return INVALID;
            }
            let asset = match scene_asset(
                albedo,
                &["png"],
                2 * 1024 * 1024,
                format!("scene-{id}-{}-albedo", s.items),
            ) {
                Ok(a) => a,
                Err(e) => return e,
            };
            let name = asset.name.clone();
            staged.push(asset);
            Some(name)
        };
        if s.assets
            .iter()
            .chain(staged.iter())
            .map(|a| a.bytes.len())
            .sum::<usize>()
            > SCENE_ASSET_LIMIT
        {
            return LIMIT;
        }
        let mut node=format!("  Mesh3D(shape: {}, x: {x}, y: {y}, z: {z}, scale: {scale}, yaw: {yaw}, pitch: {pitch}, roll: {roll}, color: #{color:06x}",quote(&shape_name));
        if s.profile != 0 {
            let _ = write!(node, ", castsShadow: {}", shadow == 1);
        }
        for (key, value) in [
            ("roughness", roughness),
            ("metallic", metallic),
            ("opacity", opacity),
        ] {
            if value >= 0 {
                let _ = write!(node, ", {key}: {:.2}", value as f64 / 100.);
            }
        }
        if let Some(name) = albedo_name {
            let _ = write!(node, ", albedo: {}", quote(&name));
        }
        node.push_str(")\n");
        s.body.push_str(&node);
        s.assets.extend(staged);
        s.items += 1;
        s.meshes += 1;
        if plane {
            s.planes += 1;
        } else if shadow == 1 {
            s.has_caster = true;
        }
        s.extended |= extended;
        0
    }
    // [kind,x,y,z,dx_milli,dy_milli,dz_milli,radius,angle,intensityPct,color,casts_shadow]
    pub(crate) fn scene_light(&mut self, id: i64, v: [i64; 12]) -> i64 {
        let Some(s) = self.scenes.get_mut(&id) else {
            return HANDLE;
        };
        let [kind, x, y, z, dx, dy, dz, radius, angle, intensity, color, shadow] = v;
        if s.items >= SCENE_ITEM_LIMIT || s.lights >= 8 {
            return LIMIT;
        }
        if s.profile == 0
            || !(0..=2).contains(&kind)
            || !rgb(color)
            || !(0..=1).contains(&shadow)
            || !(0..=1000).contains(&intensity)
        {
            return INVALID;
        }
        if kind != 1
            && (![-1000..=1000, -1000..=1000, -1000..=1000]
                .iter()
                .zip([dx, dy, dz])
                .all(|(range, val)| range.contains(&val))
                || (dx == 0 && dy == 0 && dz == 0))
        {
            return INVALID;
        }
        if kind != 0
            && (![x, y, z].into_iter().all(scene_coord) || !(1..=1_000_000).contains(&radius))
        {
            return INVALID;
        }
        if kind == 2 && !(1..=179).contains(&angle) {
            return INVALID;
        }
        if s.profile == 3 && (!s.shadow_map || shadow != 0) {
            return INVALID;
        }
        if s.profile == 1
            && (kind != 0 || s.lights != 0 || shadow != 1 || dy <= 0 || intensity > 100)
        {
            return INVALID;
        }
        let mut node=match kind{
            0=>format!("  DirectionalLight(dx: {:.3}, dy: {:.3}, dz: {:.3}",dx as f64/1000.,dy as f64/1000.,dz as f64/1000.),
            1=>format!("  PointLight(x: {x}, y: {y}, z: {z}, radius: {radius}"),
            _=>format!("  SpotLight(x: {x}, y: {y}, z: {z}, radius: {radius}, angle: {angle}, dx: {:.3}, dy: {:.3}, dz: {:.3}",dx as f64/1000.,dy as f64/1000.,dz as f64/1000.),
        };
        let _ = writeln!(
            node,
            ", intensity: {:.2}, color: #{color:06x}, castsShadow: {})",
            intensity as f64 / 100.,
            shadow == 1
        );
        s.body.push_str(&node);
        s.items += 1;
        s.lights += 1;
        s.extended |= kind != 0 || s.lights > 1;
        0
    }
    pub(crate) fn scene_postfx(&mut self, id: i64, v: [i64; 8]) -> i64 {
        let Some(s) = self.scenes.get_mut(&id) else {
            return HANDLE;
        };
        if s.profile < 2 {
            return SCENE_UNSUPPORTED;
        }
        if s.items >= SCENE_ITEM_LIMIT {
            return LIMIT;
        }
        let [bloom, threshold, exposure, tone, ssao, ssr, focus, dof] = v;
        if !(0..=400).contains(&bloom)
            || ![threshold, tone, ssao, ssr].into_iter().all(scene_pct)
            || !(0..=400).contains(&exposure)
            || !(0..=1_000_000).contains(&focus)
            || !(0..=1000).contains(&dof)
        {
            return INVALID;
        }
        let _=writeln!(s.body,"  PostProcess(bloom: {:.2}, threshold: {:.2}, exposure: {:.2}, toneMap: {:.2}, ssao: {:.2}, ssr: {:.2}, focus: {focus}, dof: {:.2})",bloom as f64/100.,threshold as f64/100.,exposure as f64/100.,tone as f64/100.,ssao as f64/100.,ssr as f64/100.,dof as f64/100.);
        s.items += 1;
        s.extended = true;
        0
    }
    // First directional light with an explicitly requested D3D12 depth map.
    // The upstream producer performs the map; this is its checked MUI schema.
    pub(crate) fn scene_shadow_map(&mut self, id: i64, v: [i64; 9]) -> i64 {
        let Some(s) = self.scenes.get_mut(&id) else {
            return HANDLE;
        };
        if s.profile != 3 {
            return SCENE_UNSUPPORTED;
        }
        if s.lights != 0 || s.shadow_map {
            return STATE;
        }
        if s.items >= SCENE_ITEM_LIMIT {
            return LIMIT;
        }
        let [dx, dy, dz, intensity, color, size, bias, radius, strength] = v;
        if ![dx, dy, dz]
            .into_iter()
            .all(|v| (-1000..=1000).contains(&v))
            || (dx == 0 && dy == 0 && dz == 0)
            || !(0..=1000).contains(&intensity)
            || !rgb(color)
            || !matches!(size, 256 | 512 | 1024 | 2048)
            || !(0..=20000).contains(&bias)
            || !(0..=3).contains(&radius)
            || !scene_pct(strength)
        {
            return INVALID;
        }
        let _=writeln!(s.body,"  DirectionalLight(dx: {:.3}, dy: {:.3}, dz: {:.3}, intensity: {:.2}, color: #{color:06x}, castsShadow: true, shadowMap: true, shadowMapSize: {size}, shadowMapBias: {:.6}, shadowMapRadius: {radius}, shadowMapStrength: {:.2})",dx as f64/1000.,dy as f64/1000.,dz as f64/1000.,intensity as f64/100.,bias as f64/1_000_000.,strength as f64/100.);
        s.shadow_map = true;
        s.lights = 1;
        s.items += 1;
        s.extended = true;
        0
    }
    pub(crate) fn scene_attach(&mut self, window: i64, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&window) else {
            return HANDLE;
        };
        let Some(s) = self.scenes.get(&id) else {
            return HANDLE;
        };
        if !t.editable()
            || t.external_mui.is_some()
            || !t.signal_ids.is_empty()
            || !t.string_signal_ids.is_empty()
            || !s.ready()
        {
            return STATE;
        }
        if t.parents
            .last()
            .is_some_and(|p| matches!(p.as_str(), "TabBar" | "SegmentedControl" | "NavBar"))
        {
            return STATE;
        }
        if t.native_shadow_map
            || (s.profile == 3
                && (t.native_scenes != 0
                    || t.depth != 0
                    || t.root != "Stack(orientation: vertical, gap: 12, padding: 16)"))
        {
            return SCENE_UNSUPPORTED;
        }
        if t.native_scenes >= 8
            || t.count >= 256
            || t.scene_assets
                .iter()
                .chain(s.assets.iter())
                .map(|a| a.bytes.len())
                .sum::<usize>()
                > SCENE_ASSET_LIMIT
        {
            return LIMIT;
        }
        let mut s = self.scenes.remove(&id).expect("checked handle");
        t.body.push_str(&s.source());
        t.scene_assets.append(&mut s.assets);
        t.native_shadow_map = s.profile == 3;
        t.native_scenes += 1;
        t.count += 1;
        0
    }
    pub(crate) fn scene_status(&self, id: i64) -> i64 {
        match self.scenes.get(&id) {
            Some(s) => i64::from(s.ready()),
            None => HANDLE,
        }
    }
    pub(crate) fn scene_close(&mut self, id: i64) -> i64 {
        if self.scenes.remove(&id).is_some() {
            0
        } else {
            HANDLE
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Camera3D {
    values: [i64; 6],
}
impl Camera3D {
    pub fn new(x: i64, y: i64, z: i64, yaw: i64, pitch: i64, zoom_percent: i64) -> Self {
        Self {
            values: [x, y, z, yaw, pitch, zoom_percent],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Material3D {
    values: [i64; 5],
}
impl Material3D {
    pub fn new(color: i64) -> Self {
        Self {
            values: [color, -1, -1, -1, 0],
        }
    }
    pub fn caster(color: i64) -> Self {
        Self {
            values: [color, -1, -1, -1, 1],
        }
    }
    pub fn pbr(
        color: i64,
        roughness: i64,
        metallic: i64,
        opacity: i64,
        casts_shadow: bool,
    ) -> Self {
        Self {
            values: [color, roughness, metallic, opacity, i64::from(casts_shadow)],
        }
    }
}
pub struct Shadow3D;
impl Shadow3D {
    pub fn none() -> i64 {
        0
    }
    pub fn planar() -> i64 {
        1
    }
    pub fn dynamic() -> i64 {
        2
    }
    pub fn maps() -> i64 {
        3
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Scene3D {
    handle: i64,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
#[allow(non_snake_case)]
impl Scene3D {
    fn create(height: i64, background: i64, mode: i64, projection: i64) -> Self {
        Self {
            handle: with_ui(|u| u.scene_create(height, background, mode, projection)),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn new(height: i64, background: i64) -> Self {
        Self::create(height, background, 0, 0)
    }
    pub fn with_shadows(height: i64, background: i64, mode: i64) -> Self {
        Self::create(height, background, mode, 0)
    }
    pub fn scene_25d(height: i64, background: i64, mode: i64) -> Self {
        Self::create(height, background, mode, 1)
    }
    pub fn status(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else {
            with_ui(|u| u.scene_status(self.handle))
        }
    }
    pub fn valid(&self) -> bool {
        self.status() >= 0
    }
    pub fn camera(&self, camera: Camera3D) -> i64 {
        if self.handle < 0 {
            return self.handle;
        }
        with_ui(|u| u.scene_camera(self.handle, camera.values))
    }
    // Preserve the typed Mikasa-call signature on the generated Rust route.
    #[allow(clippy::too_many_arguments)]
    pub fn mesh(
        &self,
        shape: impl AsRef<str>,
        x: i64,
        y: i64,
        z: i64,
        scale: i64,
        yaw: i64,
        pitch: i64,
        roll: i64,
        material: Material3D,
    ) -> i64 {
        self.mesh_inner(
            shape.as_ref(),
            "",
            [x, y, z, scale, yaw, pitch, roll],
            material,
        )
    }
    fn mesh_inner(
        &self,
        shape: &str,
        albedo: &str,
        transform: [i64; 7],
        material: Material3D,
    ) -> i64 {
        if self.handle < 0 {
            return self.handle;
        }
        let mut values = [0; 12];
        values[..7].copy_from_slice(&transform);
        values[7..].copy_from_slice(&material.values);
        with_ui(|u| u.scene_mesh(self.handle, shape, albedo, values))
    }
    pub fn cube(&self, x: i64, y: i64, z: i64, scale: i64, material: Material3D) -> i64 {
        self.mesh("box", x, y, z, scale, 0, 0, 0, material)
    }
    pub fn pyramid(&self, x: i64, y: i64, z: i64, scale: i64, material: Material3D) -> i64 {
        self.mesh("pyramid", x, y, z, scale, 0, 0, 0, material)
    }
    pub fn plane(&self, x: i64, y: i64, z: i64, scale: i64, material: Material3D) -> i64 {
        self.mesh("plane", x, y, z, scale, 0, 0, 0, material)
    }
    pub fn model(
        &self,
        path: impl AsRef<str>,
        x: i64,
        y: i64,
        z: i64,
        scale: i64,
        material: Material3D,
    ) -> i64 {
        self.mesh(path, x, y, z, scale, 0, 0, 0, material)
    }
    // Preserve the typed Mikasa-call signature on the generated Rust route.
    #[allow(clippy::too_many_arguments)]
    pub fn textured_model(
        &self,
        path: impl AsRef<str>,
        albedo: impl AsRef<str>,
        x: i64,
        y: i64,
        z: i64,
        scale: i64,
        material: Material3D,
    ) -> i64 {
        self.mesh_inner(
            path.as_ref(),
            albedo.as_ref(),
            [x, y, z, scale, 0, 0, 0],
            material,
        )
    }
    fn light(&self, v: [i64; 12]) -> i64 {
        if self.handle < 0 {
            return self.handle;
        }
        with_ui(|u| u.scene_light(self.handle, v))
    }
    pub fn directional_light(
        &self,
        dx: i64,
        dy: i64,
        dz: i64,
        intensity: i64,
        color: i64,
        shadow: bool,
    ) -> i64 {
        self.light([
            0,
            0,
            0,
            0,
            dx,
            dy,
            dz,
            0,
            0,
            intensity,
            color,
            i64::from(shadow),
        ])
    }
    // Preserve the typed Mikasa-call signature on the generated Rust route.
    #[allow(clippy::too_many_arguments)]
    pub fn point_light(
        &self,
        x: i64,
        y: i64,
        z: i64,
        radius: i64,
        intensity: i64,
        color: i64,
        shadow: bool,
    ) -> i64 {
        self.light([
            1,
            x,
            y,
            z,
            0,
            0,
            0,
            radius,
            0,
            intensity,
            color,
            i64::from(shadow),
        ])
    }
    // Preserve the typed Mikasa-call signature on the generated Rust route.
    #[allow(clippy::too_many_arguments)]
    pub fn spot_light(
        &self,
        x: i64,
        y: i64,
        z: i64,
        dx: i64,
        dy: i64,
        dz: i64,
        radius: i64,
        angle: i64,
        intensity: i64,
        color: i64,
        shadow: bool,
    ) -> i64 {
        self.light([
            2,
            x,
            y,
            z,
            dx,
            dy,
            dz,
            radius,
            angle,
            intensity,
            color,
            i64::from(shadow),
        ])
    }
    // Preserve the typed Mikasa-call signature on the generated Rust route.
    #[allow(clippy::too_many_arguments)]
    pub fn directional_shadow_map(
        &self,
        dx: i64,
        dy: i64,
        dz: i64,
        intensity: i64,
        color: i64,
        size: i64,
        bias_micros: i64,
        radius: i64,
        strength: i64,
    ) -> i64 {
        if self.handle < 0 {
            return self.handle;
        }
        with_ui(|u| {
            u.scene_shadow_map(
                self.handle,
                [
                    dx,
                    dy,
                    dz,
                    intensity,
                    color,
                    size,
                    bias_micros,
                    radius,
                    strength,
                ],
            )
        })
    }
    // Preserve the typed Mikasa-call signature on the generated Rust route.
    #[allow(clippy::too_many_arguments)]
    pub fn post_process(
        &self,
        bloom: i64,
        threshold: i64,
        exposure: i64,
        tone: i64,
        ssao: i64,
        ssr: i64,
        focus: i64,
        dof: i64,
    ) -> i64 {
        if self.handle < 0 {
            return self.handle;
        }
        with_ui(|u| {
            u.scene_postfx(
                self.handle,
                [bloom, threshold, exposure, tone, ssao, ssr, focus, dof],
            )
        })
    }
    pub fn close(&self) -> i64 {
        with_ui(|u| u.scene_close(self.handle))
    }
}
#[allow(non_snake_case)]
impl Window {
    pub fn add_scene(&self, scene: Scene3D) -> i64 {
        if scene.handle < 0 {
            return scene.handle;
        }
        with_ui(|u| u.scene_attach(self.handle, scene.handle))
    }
}

#[cfg(test)]
mod scene3d_source_tests {
    use super::*;
    #[test]
    fn typed_planar_scene_is_atomic_and_consumed() {
        let mut ui = UiState::default();
        let window = ui.create("Native 3D", 640, 480);
        let s = ui.scene_create(300, 0x101828, 1, 0);
        assert_eq!(ui.scene_status(s), 0);
        assert_eq!(ui.scene_attach(window, s), STATE);
        assert_eq!(ui.scene_camera(s, [0, -80, 0, 0, -18, 100]), 0);
        assert_eq!(
            ui.scene_mesh(
                s,
                "plane",
                "",
                [0, 45, -295, 295, 0, 0, 0, 0x9ca9be, -1, -1, -1, 0]
            ),
            0
        );
        assert_eq!(
            ui.scene_mesh(
                s,
                "box",
                "",
                [-20, -5, -235, 70, 24, 0, 0, 0xf15e45, -1, -1, -1, 1]
            ),
            0
        );
        assert_eq!(
            ui.scene_light(s, [0, 0, 0, 0, 550, 1000, 350, 0, 0, 75, 0xfff8e8, 1]),
            0
        );
        assert_eq!(
            ui.scene_light(s, [0, 0, 0, 0, 550, 1000, 350, 0, 0, 75, 0xfff8e8, 1]),
            INVALID
        );
        assert_eq!(ui.scene_status(s), 1);
        assert_eq!(ui.scene_attach(window, s), 0);
        assert_eq!(ui.scene_status(s), HANDLE);
        let source = ui.test_source(window);
        assert!(source.contains("entry: UIKitRoot"));
        assert!(source.contains("Scene3D(mode: \"3d\", shader: \"hd2d\""));
        assert!(source.contains("DirectionalLight(dx: 0.550"));
        assert!(source.contains("castsShadow: true"));
        assert_eq!(source.matches("DirectionalLight(").count(), 1);
        assert_eq!(
            ui.capture(window, "not-created.png", 100),
            SCENE_UNSUPPORTED
        );
        assert!(!strict_scene_ready("mui-dev: ui-backend=sdl\n"));
    }
    #[test]
    fn shadow_map_properties_are_not_bvh_aliases() {
        let mut ui = UiState::default();
        let window = ui.create("Depth map schema", 400, 400);
        let scene = ui.scene_create(200, 0, 0, 0);
        // Test-only draft mutation exercises the Windows emitter on every CI
        // host. It is not GPU presentation and does not bypass public gating.
        ui.scenes.get_mut(&scene).unwrap().profile = 3;
        assert_eq!(
            ui.scene_shadow_map(scene, [550, 1000, 350, 75, 0xffffff, 123, 1000, 1, 100]),
            INVALID
        );
        assert_eq!(
            ui.scene_shadow_map(scene, [550, 1000, 350, 75, 0xffffff, 1024, 1000, 2, 80]),
            0
        );
        assert_eq!(
            ui.scene_shadow_map(scene, [550, 1000, 350, 75, 0xffffff, 1024, 1000, 2, 80]),
            STATE
        );
        assert_eq!(
            ui.scene_mesh(
                scene,
                "box",
                "",
                [0, 0, -225, 80, 0, 0, 0, 0xff0000, -1, -1, -1, 1]
            ),
            0
        );
        assert_eq!(ui.scene_attach(window, scene), 0);
        let source = ui.test_source(window);
        assert!(source.contains("shadowMap: true, shadowMapSize: 1024, shadowMapBias: 0.001000, shadowMapRadius: 2, shadowMapStrength: 0.80"));
        if !cfg!(windows) {
            assert_eq!(ui.scene_create(200, 0, 3, 0), SCENE_UNSUPPORTED);
        }
    }
}


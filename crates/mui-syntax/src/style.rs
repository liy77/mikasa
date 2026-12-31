//! Shared style + anchor extraction for `.mui` / `.crm` elements.
//!
//! Both the dev runtime (`mui-runtime`) and the release codegen (`mui-codegen`)
//! read element styling through these helpers, so the two paths can't drift on
//! which props exist or how they're interpreted. Each getter pulls a typed
//! value out of an [`Element`]'s props; `None` means "not set, use the default".

use std::borrow::Cow;
use std::collections::HashMap;

use crate::ast::{Element, MuiValue, Node, Prop, PropValue};
use mikasa_syntax::expr::{BinOp, Expr, ExprKind, Literal, StrPart, UnOp};

/// An RGBA color in 0-255 channels (alpha 0-255). The single representation
/// both `#rrggbb[aa]` and `rgba(...)` resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    /// Alpha as a 0.0–1.0 float (mocida's `Color::rgba` alpha convention).
    pub fn alpha_f32(self) -> f32 {
        self.a as f32 / 255.0
    }
}

/// A drop-shadow descriptor parsed from a CSS-like `shadow:` string
/// (`"0 1px 3px rgba(0,0,0,0.1)"`). Maps directly onto mocida's `Shadow`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowSpec {
    /// Horizontal offset in px (positive = right).
    pub dx: f32,
    /// Vertical offset in px (positive = down).
    pub dy: f32,
    /// Blur radius in px (0 = hard edge).
    pub blur: f32,
    /// Pre-blur spread in px.
    pub spread: f32,
    /// Shadow tint (alpha gates intensity).
    pub color: Rgba,
    /// Inner (inset) box-shadow.
    pub inset: bool,
}

impl ShadowSpec {
    /// A sensible material-ish default, used when `shadow:` is set but its
    /// value can't be parsed (e.g. `shadow: true`).
    pub const DEFAULT: Self = Self {
        dx: 0.0,
        dy: 4.0,
        blur: 12.0,
        spread: 0.0,
        color: Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 64,
        },
        inset: false,
    };
}

/// Anchor edges for the mocida alignment system. `None` on an axis means
/// "unspecified" (leave the widget's own position).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Anchor {
    pub vertical: Option<VAnchor>,
    pub horizontal: Option<HAnchor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VAnchor {
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HAnchor {
    Left,
    Center,
    Right,
}

impl Anchor {
    /// True when at least one axis is anchored.
    pub fn is_set(self) -> bool {
        self.vertical.is_some() || self.horizontal.is_some()
    }
}

fn find<'a>(el: &'a Element, name: &str) -> Option<&'a Prop> {
    prop(el, name)
}

/// The first prop called `name`. Renderers look up dozens of props for every
/// element, so names of another length are passed over without comparing them.
#[inline]
pub fn prop<'a>(el: &'a Element, name: &str) -> Option<&'a Prop> {
    let len = name.len();
    el.props
        .iter()
        .find(|p| p.name.len() == len && p.name.as_bytes() == name.as_bytes())
}

/// Runtime-evaluable env: a snapshot of the live signal table at evaluation
/// time. Values are stringly-typed (matching how signals flow through the
/// mui-runtime); numeric evaluation parses them as f32 and bails to None on
/// a non-numeric value.
#[derive(Debug, Clone, Default)]
pub struct ReactiveEnv {
    pub signals: HashMap<String, String>,
}

/// A numeric prop, reactive to signals when `env` is Some. With `env = None`
/// only literals resolve (preserves the static-only contract of the old API).
pub fn f32_prop_reactive(el: &Element, name: &str, env: Option<&ReactiveEnv>) -> Option<f32> {
    f32_value(find(el, name)?, env)
}

/// [`f32_prop_reactive`] for a prop already found.
pub fn f32_value(prop: &Prop, env: Option<&ReactiveEnv>) -> Option<f32> {
    let e = match &prop.value {
        PropValue::Expr(e) => e,
        _ => return None,
    };
    // Literals are the common static case; resolve them regardless of env so
    // a literal prop never depends on a signal table it doesn't read.
    if let Some(v) = literal_f32(e) {
        return Some(v);
    }
    eval_dim_value(e, &env?.signals)
}

/// The value [`eval_dim_reactive`] gives, read straight from a signal table
/// and without collecting the names it read. For renderers that evaluate
/// props on every frame and track invalidation elsewhere.
pub fn eval_dim_value(e: &Expr, signals: &HashMap<String, String>) -> Option<f32> {
    eval_dim_reactive_inner(e, signals, &mut ())
}

/// Where an evaluation notes the signals it read.
trait Deps {
    fn read(&mut self, name: &str);
}
impl Deps for Vec<String> {
    fn read(&mut self, name: &str) {
        self.push(name.to_owned());
    }
}
impl Deps for () {
    #[inline]
    fn read(&mut self, _: &str) {}
}

/// Back-compat wrapper: static-only numeric prop (literal int/float).
pub fn f32_prop(el: &Element, name: &str) -> Option<f32> {
    f32_prop_reactive(el, name, None)
}

/// The window / screen size and the literal sizes of `id:`-tagged widgets,
/// used to resolve dimension expressions like `Window.width - 520` or
/// `left_panel.width`. The dev runtime fills the metrics from the live window;
/// the codegen fills them from the `app { }` block (a static evaluation).
#[derive(Debug, Clone, Default)]
pub struct DimEnv {
    pub window_w: Option<f32>,
    pub window_h: Option<f32>,
    pub screen_w: Option<f32>,
    pub screen_h: Option<f32>,
    /// The `App`'s declared width/height; `Window.scale` is how far the window has grown from it.
    pub design_w: Option<f32>,
    pub design_h: Option<f32>,
    /// `id → (width, height)` literal sizes collected from the view.
    pub ids: HashMap<String, (Option<f32>, Option<f32>)>,
}

/// Resolve `<ns>.<field>` — a window/screen metric (`Window.width`) or another
/// widget's declared size (`left_panel.height`).
pub fn resolve_metric(env: &DimEnv, ns: &str, field: &str) -> Option<f32> {
    match (ns, field) {
        ("Window" | "App", "width") => env.window_w,
        ("Window" | "App", "height") => env.window_h,
        // Never shrinks below the design size (the window has a minimum size anyway).
        ("Window" | "App", "scale") => {
            match (env.window_w, env.window_h, env.design_w, env.design_h) {
                (Some(w), Some(h), Some(dw), Some(dh)) if dw > 0.0 && dh > 0.0 => {
                    Some((w / dw).min(h / dh).max(1.0))
                }
                _ => Some(1.0),
            }
        }
        ("Screen", "width") => env.screen_w,
        ("Screen", "height") => env.screen_h,
        (id, "width") => env.ids.get(id).and_then(|d| d.0),
        (id, "height") => env.ids.get(id).and_then(|d| d.1),
        _ => None,
    }
}

/// Evaluate a dimension expression to a constant: numeric literals, `+ - * /`
/// arithmetic, and `Window.width` / `<id>.height` metric references. Returns
/// `None` for anything not statically resolvable (a live signal, say).
pub fn eval_dim(e: &Expr, env: &DimEnv) -> Option<f32> {
    match &e.kind {
        ExprKind::Literal(Literal::Int(i)) => Some(*i as f32),
        ExprKind::Literal(Literal::Float(f)) => Some(*f as f32),
        ExprKind::Member { base, field, .. } => match &base.kind {
            ExprKind::Ident(ns) => resolve_metric(env, ns, field),
            _ => None,
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let a = eval_dim(lhs, env)?;
            let b = eval_dim(rhs, env)?;
            match op {
                BinOp::Add => Some(a + b),
                BinOp::Sub => Some(a - b),
                BinOp::Mul => Some(a * b),
                BinOp::Div if b != 0.0 => Some(a / b),
                _ => None,
            }
        }
        // `min(a, b, …)`, `max(a, b, …)` and `clamp(v, lo, hi)` bound sizes that follow the window.
        ExprKind::Call { callee, args, .. } => {
            let ExprKind::Ident(name) = &callee.kind else {
                return None;
            };
            eval_call(name, args, |a| eval_dim(a, env))
        }
        _ => None,
    }
}

/// The functions a dimension may call, evaluated without collecting their arguments.
fn eval_call(name: &str, args: &[Expr], eval: impl Fn(&Expr) -> Option<f32>) -> Option<f32> {
    match (name, args) {
        ("min" | "max", [first, rest @ ..]) => {
            let mut m = eval(first)?;
            for a in rest {
                let v = eval(a)?;
                m = if name == "min" { m.min(v) } else { m.max(v) };
            }
            Some(m)
        }
        ("clamp", [v, lo, hi]) => Some(eval(v)?.max(eval(lo)?).min(eval(hi)?)),
        ("floor", [v]) => Some(eval(v)?.floor()),
        _ => None,
    }
}

/// Evaluates a dimension that mixes window metrics and signals in one
/// expression, such as `Window.height - (open > 0 ? 60 : 0)` or
/// `max(200, Window.width - side)`. Besides what [`eval_dim`] and
/// [`eval_dim_reactive`] accept, it reads comparisons, `&&`, `||`, `!`,
/// unary minus and `%`. Comparisons and logic give `1.0` or `0.0`.
pub fn eval_dim_mixed(e: &Expr, dims: &DimEnv, signals: &HashMap<String, String>) -> Option<f32> {
    let eval = |e: &Expr| eval_dim_mixed(e, dims, signals);
    let truth = |b: bool| Some(if b { 1.0 } else { 0.0 });
    match &e.kind {
        ExprKind::Literal(Literal::Int(i)) => Some(*i as f32),
        ExprKind::Literal(Literal::Float(f)) => Some(*f as f32),
        ExprKind::Literal(Literal::Bool(b)) => truth(*b),
        ExprKind::Ident(name) => signals.get(name)?.parse().ok(),
        ExprKind::Member { base, field, .. } => match &base.kind {
            ExprKind::Ident(ns) => resolve_metric(dims, ns, field),
            _ => None,
        },
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => Some(-eval(expr)?),
        ExprKind::Unary {
            op: UnOp::Not,
            expr,
        } => truth(eval(expr)? == 0.0),
        ExprKind::Ternary { cond, then, els } => eval(if eval(cond)? == 0.0 { els } else { then }),
        ExprKind::NullCoalesce { lhs, rhs } => eval(lhs).or_else(|| eval(rhs)),
        ExprKind::Call { callee, args, .. } => match &callee.kind {
            ExprKind::Ident(name) => eval_call(name, args, eval),
            _ => None,
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let side = |e: &Expr| eval(e).or_else(|| literal_f32_or_str(e));
            let a = side(lhs)?;
            match op {
                BinOp::And if a == 0.0 => return truth(false),
                BinOp::Or if a != 0.0 => return truth(true),
                _ => {}
            }
            let b = side(rhs)?;
            match op {
                BinOp::Add => Some(a + b),
                BinOp::Sub => Some(a - b),
                BinOp::Mul => Some(a * b),
                BinOp::Div if b != 0.0 => Some(a / b),
                BinOp::Rem if b != 0.0 => Some(a % b),
                BinOp::Eq => truth(a == b),
                BinOp::Ne => truth(a != b),
                BinOp::Lt => truth(a < b),
                BinOp::Le => truth(a <= b),
                BinOp::Gt => truth(a > b),
                BinOp::Ge => truth(a >= b),
                BinOp::And | BinOp::Or => truth(b != 0.0),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Reactive variant of [`eval_dim`]. Walks a Mikasa `Expr` against a snapshot
/// of the live signal table ([`ReactiveEnv`]) and returns the resolved numeric
/// value plus the set of signal names the expression actually read from the
/// env. The mui-runtime uses the dep list to register invalidation listeners
/// (so a change to `is_macos` re-evaluates the prop). Missing signals cause
/// the whole evaluation to return `None` — the prop falls back to its static
/// default until the missing signal is provided. Comparison ops (`==`, `!=`)
/// return `1.0` / `0.0` so they can drive `Ternary` conditions.
pub fn eval_dim_reactive(e: &Expr, env: &ReactiveEnv) -> (Option<f32>, Vec<String>) {
    let mut deps = Vec::new();
    let v = eval_dim_reactive_inner(e, &env.signals, &mut deps);
    (v, deps)
}

fn eval_dim_reactive_inner(
    e: &Expr,
    env: &HashMap<String, String>,
    deps: &mut impl Deps,
) -> Option<f32> {
    match &e.kind {
        ExprKind::Literal(Literal::Int(i)) => Some(*i as f32),
        ExprKind::Literal(Literal::Float(f)) => Some(*f as f32),
        ExprKind::Ident(name) => {
            // A bare name that's also a signal in the env is reactive; any
            // other ident (an unqualified function, a constant, a typo) resolves
            // to None rather than silently treating it as 0.
            let v = env.get(name).and_then(|s| s.parse::<f32>().ok());
            if v.is_some() {
                deps.read(name);
            }
            v
        }
        ExprKind::Ternary { cond, then, els } => {
            // Treat the condition as a truthy number: `0.0` → else, anything
            // else → then. (The comparison arms below produce `0.0`/`1.0`.)
            let c = eval_dim_reactive_inner(cond, env, deps)?;
            let pick = if c == 0.0 { els } else { then };
            eval_dim_reactive_inner(pick, env, deps)
        }
        ExprKind::NullCoalesce { lhs, rhs } => eval_dim_reactive_inner(lhs, env, deps)
            .or_else(|| eval_dim_reactive_inner(rhs, env, deps)),
        ExprKind::Binary { op, lhs, rhs } => {
            // Allow either operand to come from a pure-literal expr so a
            // signal on one side of `==` and a literal string on the other
            // (`is_macos == "1"`) both resolve. The literal helper also
            // extracts numeric content from non-interpolated string literals.
            let a = eval_dim_reactive_inner(lhs, env, deps).or_else(|| literal_f32_or_str(lhs))?;
            let b = eval_dim_reactive_inner(rhs, env, deps).or_else(|| literal_f32_or_str(rhs))?;
            match op {
                BinOp::Add => Some(a + b),
                BinOp::Sub => Some(a - b),
                BinOp::Mul => Some(a * b),
                BinOp::Div if b != 0.0 => Some(a / b),
                // Equality yields 1.0 / 0.0 so it can be the condition of a
                // Ternary above. Strict equality only — `NaN != NaN` would
                // otherwise surprise a config author.
                BinOp::Eq => Some(if a == b { 1.0 } else { 0.0 }),
                BinOp::Ne => Some(if a != b { 1.0 } else { 0.0 }),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Extract an `f32` from a pure-literal `Expr` (Int, Float, or a non-
/// interpolated `Str` whose body parses as a number). Used to coerce one
/// operand of a binary op — typically the right-hand side of `==` — when the
/// other side is a signal (and therefore reactive).
fn literal_f32_or_str(e: &Expr) -> Option<f32> {
    match &e.kind {
        ExprKind::Literal(Literal::Int(i)) => Some(*i as f32),
        ExprKind::Literal(Literal::Float(f)) => Some(*f as f32),
        ExprKind::Literal(Literal::Str(s)) => s.parts.iter().find_map(|p| match p {
            StrPart::Lit(t) => t.parse().ok(),
            StrPart::Expr(_) => None,
        }),
        _ => None,
    }
}

/// A dimension prop (`width` / `height` / `x` / `y`), honouring metric refs and
/// arithmetic — not just literals. `Window.width` with no arithmetic parses as
/// a `Type.Member` enum, so that case is resolved too.
pub fn dim_prop(el: &Element, name: &str, env: &DimEnv) -> Option<f32> {
    dim_value(find(el, name)?, env)
}

/// [`dim_prop`] for a prop already found.
pub fn dim_value(prop: &Prop, env: &DimEnv) -> Option<f32> {
    match &prop.value {
        PropValue::Expr(e) => eval_dim(e, env),
        PropValue::Mui(MuiValue::Enum {
            ty: Some(ty),
            member,
        }) => resolve_metric(env, ty, member),
        _ => None,
    }
}

/// Reactive variant of [`dim_prop`]. Walks a Mikasa `Expr` against a
/// [`ReactiveEnv`] snapshot and returns the resolved numeric value. Window/
/// screen metric refs (`Window.width`, etc.) are intentionally out of scope
/// here — use the static [`dim_prop`] with a `DimEnv` for those. The
/// mui-runtime needs only the reactive signal path; metric refs are a
/// compile-time codegen concern, not a live-signal concern.
pub fn dim_prop_reactive(el: &Element, name: &str, env: &ReactiveEnv) -> Option<f32> {
    let e = match &find(el, name)?.value {
        PropValue::Expr(e) => e,
        _ => return None,
    };
    eval_dim_value(e, &env.signals)
}

/// The `id:` of an element as a name — a bare ident (`id: left_panel`) or a
/// string (`id: "left_panel"`). `None` when there's no `id`.
pub fn id_of(el: &Element) -> Option<String> {
    match &find(el, "id")?.value {
        PropValue::Expr(e) => match &e.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            ExprKind::Literal(Literal::Str(t)) => t.parts.iter().find_map(|p| match p {
                StrPart::Lit(s) => Some(s.clone()),
                _ => None,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// Collect every `id:`-tagged widget's literal `width`/`height` (descending into
/// `if`/`for` bodies and children), so a sibling can size against it.
pub fn collect_id_dims(nodes: &[Node]) -> HashMap<String, (Option<f32>, Option<f32>)> {
    fn walk(nodes: &[Node], out: &mut HashMap<String, (Option<f32>, Option<f32>)>) {
        for node in nodes {
            match node {
                Node::Element(el) => {
                    if let Some(id) = id_of(el) {
                        out.insert(id, (f32_prop(el, "width"), f32_prop(el, "height")));
                    }
                    walk(&el.children, out);
                }
                Node::If { then, els, .. } => {
                    walk(then, out);
                    if let Some(e) = els {
                        walk(e, out);
                    }
                }
                Node::For { body, .. } => walk(body, out),
                _ => {}
            }
        }
    }
    let mut out = HashMap::new();
    walk(nodes, &mut out);
    out
}

fn literal_f32(e: &Expr) -> Option<f32> {
    match &e.kind {
        ExprKind::Literal(Literal::Int(i)) => Some(*i as f32),
        ExprKind::Literal(Literal::Float(f)) => Some(*f as f32),
        // `marginTop: -36` parses as a negation, not a negative literal.
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => literal_f32(expr).map(|v| -v),
        _ => None,
    }
}

/// A boolean prop (`value: true`, `checked: false`, `indeterminate: true`).
pub fn bool_prop(el: &Element, name: &str) -> Option<bool> {
    match &find(el, name)?.value {
        PropValue::Expr(e) => match &e.kind {
            ExprKind::Literal(Literal::Bool(b)) => Some(*b),
            _ => None,
        },
        _ => None,
    }
}

/// A color prop (`color:`, `background:`/`bg:`, `borderColor:`, `tint:` …).
/// Resolves `#rrggbb` / `#rrggbbaa` (and, once the parser emits them, `rgba()`)
/// to [`Rgba`].
pub fn color_prop(el: &Element, name: &str) -> Option<Rgba> {
    color_value(find(el, name)?)
}

/// [`color_prop`] for a prop already found.
pub fn color_value(prop: &Prop) -> Option<Rgba> {
    match &prop.value {
        PropValue::Mui(MuiValue::Color { r, g, b, a }) => Some(Rgba {
            r: *r,
            g: *g,
            b: *b,
            a: *a,
        }),
        _ => None,
    }
}

/// The fill/background color for a widget. Accepts `background`, `bg`, or
/// `color` (in that order) so authors can use whichever reads naturally for
/// the element (`color` on Text, `background` on a panel/Button).
pub fn background(el: &Element) -> Option<Rgba> {
    color_prop(el, "background")
        .or_else(|| color_prop(el, "bg"))
        .or_else(|| color_prop(el, "color"))
}

/// The background fill *without* the `color` fallback — for widgets where
/// `color` means the text/glyph color, not the fill (text inputs, labels).
/// Accepts only `background` / `bg`.
pub fn fill_only(el: &Element) -> Option<Rgba> {
    color_prop(el, "background").or_else(|| color_prop(el, "bg"))
}

// Font-style bit flags, mirroring mocida's `FontStyle` enum so the runtime and
// codegen build the same value from MUI typography props.
/// Bold weight flag.
pub const FONT_BOLD: i32 = 1 << 0;
/// Italic / oblique flag.
pub const FONT_ITALIC: i32 = 1 << 1;
/// Underline flag.
pub const FONT_UNDERLINE: i32 = 1 << 2;
/// Strikethrough flag.
pub const FONT_STRIKETHROUGH: i32 = 1 << 3;

fn add_style_token(bits: &mut i32, token: &str) {
    let token = token.trim();
    let lower = if token.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(token.to_ascii_lowercase())
    } else {
        Cow::Borrowed(token)
    };
    match &*lower {
        "bold" | "700" => *bits |= FONT_BOLD,
        "italic" | "oblique" => *bits |= FONT_ITALIC,
        "underline" => *bits |= FONT_UNDERLINE,
        "strikethrough" | "strike" | "linethrough" => *bits |= FONT_STRIKETHROUGH,
        _ => {}
    }
}

/// Collect font-style flags from an element's typography props, as a bitmask of
/// `FONT_*`. Recognises `weight: bold`, `fontStyle: italic` (a single member or
/// a `"bold italic"` / `bold|italic` combo string), and the boolean shorthands
/// `bold:` / `italic:` / `underline:` / `strikethrough:`. Returns `0` when no
/// styling prop is present (the caller can then skip emitting a `font_style`
/// call). Mirrored bit-for-bit by both the runtime and the codegen.
pub fn font_style_bits(el: &Element) -> i32 {
    let mut bits = 0;
    if let Some(w) = enum_ref(el, "weight") {
        add_style_token(&mut bits, &w);
    }
    if let Some(s) = enum_ref(el, "fontStyle") {
        add_style_token(&mut bits, &s);
    }
    if let Some(s) = string_ref(el, "fontStyle") {
        for tok in s.split([' ', '|', ',']) {
            add_style_token(&mut bits, tok);
        }
    }
    for (name, flag) in [
        ("bold", FONT_BOLD),
        ("italic", FONT_ITALIC),
        ("underline", FONT_UNDERLINE),
        ("strikethrough", FONT_STRIKETHROUGH),
    ] {
        if bool_prop(el, name) == Some(true) {
            bits |= flag;
        }
    }
    bits
}

/// The font-family *name* from `font:` / `fontFamily:` (e.g. `"Arial"`). The
/// caller resolves it to an on-disk path via `mocida::text::get_font` before
/// handing it to a widget's `font_family` setter.
pub fn font_family(el: &Element) -> Option<String> {
    string_prop(el, "fontFamily").or_else(|| string_prop(el, "font"))
}

/// A numeric array prop value, e.g. `padding: [10, 20]`. Returns the f32 values
/// when EVERY element is a number literal; `None` otherwise.
fn array_f32(prop: &Prop) -> Option<Vec<f32>> {
    let PropValue::Expr(e) = &prop.value else {
        return None;
    };
    let ExprKind::Array(items) = &e.kind else {
        return None;
    };
    let vals: Vec<f32> = items.iter().filter_map(literal_f32).collect();
    if !items.is_empty() && vals.len() == items.len() {
        Some(vals)
    } else {
        None
    }
}

/// Resolve box spacing (`padding` / `margin`) into `(left, top, right, bottom)`.
/// Accepts, with later forms overriding earlier ones:
///   - `base: N`                      — all four sides = N
///   - `base: [a]`                    — all four = a
///   - `base: [v, h]`                 — top/bottom = v, left/right = h (CSS 2-val)
///   - `base: [t, h, b]`              — top, left/right = h, bottom (CSS 3-val)
///   - `base: [t, r, b, l]`           — CSS clockwise
///   - `baseX: N` / `baseY: N`        — horizontal (l,r) / vertical (t,b)
///   - `baseTop/Right/Bottom/Left: N` — per-side
///
/// `base` is `"padding"` or `"margin"`. Returns `None` when nothing is set.
/// `env = None` falls back to static-only resolution (literals + array f32),
/// preserving the old contract for callers that don't have a [`ReactiveEnv`]
/// in scope.
pub fn box_spacing_reactive(
    el: &Element,
    base: &str,
    env: Option<&ReactiveEnv>,
) -> Option<(f32, f32, f32, f32)> {
    // One walk over the props finds every form; the first of each name wins.
    const FORMS: [&str; 7] = ["", "X", "Y", "Top", "Right", "Bottom", "Left"];
    let mut found: [Option<&Prop>; 7] = [None; 7];
    let mut any = false;
    for p in &el.props {
        let Some(rest) = p.name.strip_prefix(base) else {
            continue;
        };
        if let Some(i) = FORMS.iter().position(|f| *f == rest) {
            found[i].get_or_insert(p);
            any = true;
        }
    }
    if !any {
        return None;
    }
    let value = |i: usize| found[i].and_then(|p| f32_value(p, env));
    let mut set = false;
    let (mut l, mut t, mut r, mut b) = (0.0_f32, 0.0, 0.0, 0.0);

    if let Some(a) = found[0].and_then(array_f32) {
        set = true;
        match a.as_slice() {
            [x] => (l, t, r, b) = (*x, *x, *x, *x),
            [v, h] => (l, t, r, b) = (*h, *v, *h, *v),
            [tt, h, bb] => (l, t, r, b) = (*h, *tt, *h, *bb),
            [tt, rr, bb, ll, ..] => (l, t, r, b) = (*ll, *tt, *rr, *bb),
            [] => set = false,
        }
    } else if let Some(n) = value(0) {
        set = true;
        (l, t, r, b) = (n, n, n, n);
    }
    if let Some(x) = value(1) {
        set = true;
        l = x;
        r = x;
    }
    if let Some(y) = value(2) {
        set = true;
        t = y;
        b = y;
    }
    for (i, side) in [&mut t, &mut r, &mut b, &mut l].into_iter().enumerate() {
        if let Some(v) = value(i + 3) {
            set = true;
            *side = v;
        }
    }

    if set {
        Some((l, t, r, b))
    } else {
        None
    }
}

/// Back-compat wrapper: static-only box spacing resolution (no signal env).
pub fn box_spacing(el: &Element, base: &str) -> Option<(f32, f32, f32, f32)> {
    box_spacing_reactive(el, base, None)
}

/// A string-literal prop value. Mikasa lowers a bare `"text"` either to a
/// `Literal::Str` or to a `format("text")` call, so both forms are accepted.
/// Interpolated parts (`${expr}`) are dropped — use the runtime's text
/// rendering for those; this is for static config (`src:`, `shadow:` …).
pub fn string_prop(el: &Element, name: &str) -> Option<String> {
    string_ref(el, name).map(Cow::into_owned)
}

/// [`string_prop`] that borrows the text from the document when it can.
pub fn string_ref<'a>(el: &'a Element, name: &str) -> Option<Cow<'a, str>> {
    string_value(find(el, name)?)
}

/// [`string_ref`] for a prop already found.
pub fn string_value(prop: &Prop) -> Option<Cow<'_, str>> {
    let PropValue::Expr(e) = &prop.value else {
        return None;
    };
    if let ExprKind::Literal(Literal::Str(t)) = &e.kind {
        return Some(join_lit_parts(&t.parts));
    }
    // `"x"` with no interpolation is lowered to `format("x")`.
    if let ExprKind::Call { callee, args, .. } = &e.kind {
        if matches!(&callee.kind, ExprKind::Ident(n) if n == "format" || n == "format!") {
            if let Some(ExprKind::Literal(Literal::Str(t))) = args.first().map(|a| &a.kind) {
                return Some(join_lit_parts(&t.parts));
            }
        }
    }
    None
}

fn join_lit_parts(parts: &[StrPart]) -> Cow<'_, str> {
    let mut lits = parts.iter().filter_map(|p| match p {
        StrPart::Lit(s) => Some(s.as_str()),
        StrPart::Expr(_) => None,
    });
    let first = lits.next().unwrap_or("");
    let Some(second) = lits.next() else {
        return Cow::Borrowed(first);
    };
    let mut out = String::with_capacity(first.len() + second.len());
    out.push_str(first);
    out.push_str(second);
    out.extend(lits);
    Cow::Owned(out)
}

/// Parse the `shadow:` prop. Accepts a CSS-like string
/// `"<dx> <dy> <blur> [spread] <color>"` (px units optional), e.g.
/// `"0 1px 3px rgba(0,0,0,0.1)"`. A bare `shadow: true` (or any value whose
/// string can't be parsed) yields [`ShadowSpec::DEFAULT`]. Returns `None` when
/// there's no `shadow` prop, or it's explicitly `false`/`none`.
pub fn shadow(el: &Element) -> Option<ShadowSpec> {
    let prop = find(el, "shadow")?;
    // Explicit off switches.
    if let PropValue::Expr(e) = &prop.value {
        if matches!(&e.kind, ExprKind::Literal(Literal::Bool(false))) {
            return None;
        }
        if matches!(&e.kind, ExprKind::Ident(n) if n.eq_ignore_ascii_case("none")) {
            return None;
        }
        if matches!(&e.kind, ExprKind::Literal(Literal::Bool(true))) {
            return Some(ShadowSpec::DEFAULT);
        }
    }
    match string_prop(el, "shadow") {
        Some(s) => Some(parse_css_shadow(&s).unwrap_or(ShadowSpec::DEFAULT)),
        None => Some(ShadowSpec::DEFAULT),
    }
}

/// Parse a `"<dx> <dy> <blur> [spread] <color>"` shadow string. Numbers may
/// carry a `px` suffix; the color is any `rgb()/rgba()/#hex` token. Missing
/// numeric fields default to 0; a missing color defaults to 25% black.
pub fn parse_css_shadow(s: &str) -> Option<ShadowSpec> {
    let mut nums = [0.0_f32; 4];
    let mut count = 0;
    let mut color: Option<Rgba> = None;
    let mut inset = false;
    for tok in s.split_whitespace() {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        if t.eq_ignore_ascii_case("inset") {
            inset = true;
            continue;
        }
        if let Some(c) = parse_css_color(t) {
            color = Some(c);
            continue;
        }
        let cleaned = t.trim_end_matches("px");
        if let Ok(n) = cleaned.parse::<f32>() {
            if count < nums.len() {
                nums[count] = n;
            }
            count += 1;
        }
    }
    if count == 0 && color.is_none() && !inset {
        return None;
    }
    Some(ShadowSpec {
        dx: nums[0],
        dy: nums[1],
        blur: nums[2],
        spread: nums[3],
        color: color.unwrap_or(Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 64,
        }),
        inset,
    })
}

/// Parse a CSS color token: `#rrggbb`, `#rrggbbaa`, `rgb(r,g,b)`, or
/// `rgba(r,g,b,a)` (alpha as 0–1 float or 0–255). Whitespace-insensitive.
pub fn parse_css_color(tok: &str) -> Option<Rgba> {
    let t = tok.trim();
    if let Some(hex) = t.strip_prefix('#') {
        return parse_hex(hex);
    }
    // Numbers and shadow keywords are the usual other tokens.
    if !t
        .as_bytes()
        .first()
        .is_some_and(|b| b.eq_ignore_ascii_case(&b'r'))
    {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    let inner = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
    if parts.len() < 3 {
        return None;
    }
    let r = parts[0].parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
    let g = parts[1].parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
    let b = parts[2].parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
    let a = if parts.len() >= 4 {
        let raw = parts[3].parse::<f32>().ok()?;
        if raw <= 1.0 {
            (raw * 255.0).round().clamp(0.0, 255.0) as u8
        } else {
            raw.clamp(0.0, 255.0) as u8
        }
    } else {
        255
    };
    Some(Rgba { r, g, b, a })
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    let h = hex.trim();
    let bytes = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        6 => Some(Rgba {
            r: bytes(&h[0..2])?,
            g: bytes(&h[2..4])?,
            b: bytes(&h[4..6])?,
            a: 255,
        }),
        8 => Some(Rgba {
            r: bytes(&h[0..2])?,
            g: bytes(&h[2..4])?,
            b: bytes(&h[4..6])?,
            a: bytes(&h[6..8])?,
        }),
        _ => None,
    }
}

/// The enum member of a prop, lowercased — either dotted `Type.Member`
/// (`cursor: Cursor.Pointer`), a bare ident (`anchor: center`), or a
/// string literal (`effect: "vibrancy-sidebar"`). String literals are
/// treated the same as bare idents so `method: "liquid"` and
/// `method: liquid` reach the same prop. A template that contains any
/// expression interpolation (e.g. `method: "${kind}"`) is rejected —
/// material names must be a compile-time constant.
pub fn enum_member(el: &Element, name: &str) -> Option<String> {
    enum_ref(el, name).map(Cow::into_owned)
}

/// [`enum_member`] that borrows the text when it is lowercase already.
pub fn enum_ref<'a>(el: &'a Element, name: &str) -> Option<Cow<'a, str>> {
    enum_value(find(el, name)?)
}

/// [`enum_ref`] for a prop already found.
pub fn enum_value(prop: &Prop) -> Option<Cow<'_, str>> {
    let text = match &prop.value {
        PropValue::Mui(MuiValue::Enum { member, .. }) => member,
        PropValue::Expr(e) => match &e.kind {
            ExprKind::Ident(n) => n,
            ExprKind::Literal(Literal::Str(tpl)) => match tpl.parts.as_slice() {
                [StrPart::Lit(s)] => s,
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    };
    Some(
        if text
            .bytes()
            .all(|b| b.is_ascii() && !b.is_ascii_uppercase())
        {
            Cow::Borrowed(text.as_str())
        } else {
            Cow::Owned(text.to_lowercase())
        },
    )
}

/// The keyword of a prop: its [`enum_member`] or else its [`string_prop`],
/// in lowercase ASCII, or empty when neither is set.
pub fn keyword<'a>(el: &'a Element, name: &str) -> Cow<'a, str> {
    let Some(p) = find(el, name) else {
        return Cow::Borrowed("");
    };
    if let Some(word) = enum_value(p) {
        return word;
    }
    match string_value(p) {
        Some(s) if s.bytes().any(|b| b.is_ascii_uppercase()) => Cow::Owned(s.to_ascii_lowercase()),
        Some(s) => s,
        None => Cow::Borrowed(""),
    }
}

/// Parse the `anchor:` prop. Accepts a single token (`center`, `top`,
/// `bottomRight`, `topLeft`, …) or a `vh` style — we recognise the common
/// named combinations plus single-axis values. Examples:
///   `anchor: center`        → both centered
///   `anchor: top`           → vertical top, horizontal unspecified
///   `anchor: topLeft`       → top + left
///   `anchor: bottomRight`   → bottom + right
pub fn anchor(el: &Element) -> Anchor {
    let Some(s) = enum_member(el, "anchor") else {
        return Anchor::default();
    };
    // enum_member has already normalized the value.
    anchor_lowercase(&s)
}

/// Parse an anchor keyword into vertical/horizontal edges. Case-insensitive;
/// `center` alone centers both axes. Combined forms join a vertical word
/// (`top`/`bottom`/`center`) with a horizontal one (`left`/`right`/`center`).
pub fn parse_anchor(s: &str) -> Anchor {
    anchor_lowercase(&s.to_lowercase())
}

fn anchor_lowercase(s: &str) -> Anchor {
    match s {
        "center" | "middle" => {
            return Anchor {
                vertical: Some(VAnchor::Center),
                horizontal: Some(HAnchor::Center),
            }
        }
        "top" => {
            return Anchor {
                vertical: Some(VAnchor::Top),
                horizontal: None,
            }
        }
        "bottom" => {
            return Anchor {
                vertical: Some(VAnchor::Bottom),
                horizontal: None,
            }
        }
        "left" => {
            return Anchor {
                vertical: None,
                horizontal: Some(HAnchor::Left),
            }
        }
        "right" => {
            return Anchor {
                vertical: None,
                horizontal: Some(HAnchor::Right),
            }
        }
        _ => {}
    }
    // Combined `topleft` / `bottomright` / `centerright` / … — scan for the
    // vertical word then the horizontal word.
    let vertical = if s.contains("top") {
        Some(VAnchor::Top)
    } else if s.contains("bottom") {
        Some(VAnchor::Bottom)
    } else if s.contains("center") || s.contains("middle") {
        Some(VAnchor::Center)
    } else {
        None
    };
    let horizontal = if s.contains("left") {
        Some(HAnchor::Left)
    } else if s.contains("right") {
        Some(HAnchor::Right)
    } else if s.ends_with("center") || s.ends_with("middle") {
        Some(HAnchor::Center)
    } else {
        None
    };
    Anchor {
        vertical,
        horizontal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_rounds_dimensions_down() {
        let e = mikasa_syntax::expr::parse_expr("floor(Window.width / 3)")
            .0
            .unwrap();
        let env = DimEnv {
            window_w: Some(100.0),
            ..Default::default()
        };
        assert_eq!(eval_dim(&e, &env), Some(33.0));
    }

    #[test]
    fn anchors_parse() {
        assert_eq!(
            parse_anchor("center"),
            Anchor {
                vertical: Some(VAnchor::Center),
                horizontal: Some(HAnchor::Center)
            }
        );
        assert_eq!(
            parse_anchor("topLeft"),
            Anchor {
                vertical: Some(VAnchor::Top),
                horizontal: Some(HAnchor::Left)
            }
        );
        assert_eq!(
            parse_anchor("bottomRight"),
            Anchor {
                vertical: Some(VAnchor::Bottom),
                horizontal: Some(HAnchor::Right)
            }
        );
        assert_eq!(parse_anchor("top").vertical, Some(VAnchor::Top));
        assert_eq!(parse_anchor("top").horizontal, None);
    }

    #[test]
    fn css_color_forms() {
        assert_eq!(
            parse_css_color("#ff8000"),
            Some(Rgba {
                r: 255,
                g: 128,
                b: 0,
                a: 255
            })
        );
        assert_eq!(
            parse_css_color("#11223344"),
            Some(Rgba {
                r: 0x11,
                g: 0x22,
                b: 0x33,
                a: 0x44
            })
        );
        assert_eq!(
            parse_css_color("rgb(10, 20, 30)"),
            Some(Rgba {
                r: 10,
                g: 20,
                b: 30,
                a: 255
            })
        );
        // alpha as a 0–1 float (CSS convention).
        assert_eq!(
            parse_css_color("rgba(0,0,0,0.5)"),
            Some(Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: 128
            })
        );
        assert_eq!(parse_css_color("nope"), None);
    }

    #[test]
    fn css_shadow_offsets_blur_and_color() {
        let s = parse_css_shadow("0 1px 3px rgba(0,0,0,0.1)").unwrap();
        assert_eq!(s.dx, 0.0);
        assert_eq!(s.dy, 1.0);
        assert_eq!(s.blur, 3.0);
        assert_eq!(
            s.color,
            Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: 26
            }
        );
    }

    fn el(src: &str) -> Element {
        // Wrap the element in a view so the parser produces an Element node.
        let doc = crate::parse(&format!("view V() {{ {src} }}"));
        match doc
            .views
            .into_iter()
            .next()
            .and_then(|v| v.body.into_iter().next())
        {
            Some(crate::ast::Node::Element(e)) => e,
            _ => panic!("expected an element"),
        }
    }

    #[test]
    fn font_style_from_weight_and_flags() {
        // `weight: bold` → BOLD.
        assert_eq!(font_style_bits(&el("Text(\"x\", weight: bold)")), FONT_BOLD);
        // boolean shorthands combine.
        assert_eq!(
            font_style_bits(&el("Text(\"x\", italic: true, underline: true)")),
            FONT_ITALIC | FONT_UNDERLINE
        );
        // a combined fontStyle string.
        assert_eq!(
            font_style_bits(&el("Text(\"x\", fontStyle: \"bold italic\")")),
            FONT_BOLD | FONT_ITALIC
        );
        // nothing set → 0.
        assert_eq!(font_style_bits(&el("Text(\"x\")")), 0);
    }

    #[test]
    fn font_family_reads_font_or_fontfamily() {
        assert_eq!(
            font_family(&el("Text(\"x\", font: \"Arial\")")).as_deref(),
            Some("Arial")
        );
        assert_eq!(
            font_family(&el("Text(\"x\", fontFamily: \"Inter\")")).as_deref(),
            Some("Inter")
        );
        assert_eq!(font_family(&el("Text(\"x\")")), None);
    }
}

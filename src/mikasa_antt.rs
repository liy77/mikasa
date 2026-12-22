//! Small bidirectional dependent proof checker. It checks proof files, not program bodies.
//! Evaluation uses closures with lexical environments; conversion opens binders with
//! shared fresh neutrals, never by textual substitution.
use serde::Serialize;
use std::{collections::HashSet, fmt, rc::Rc};

pub(crate) const MAX_SOURCE_BYTES: usize = 65536;
const DEPTH: usize = 64;
const STEPS: usize = 60000;
const DECLS: usize = 256;
const GOALS: usize = 128;
type Res<T> = Result<T, String>;
type T = Rc<Term>;
type V = Rc<Value>;
#[derive(Debug)]
enum Term {
    Nat,
    U(u8),
    Lit(u64),
    Var(String),
    Pi(String, T, T),
    Lam(String, T),
    Eq(T, T, T),
    App(T, T),
    Ann(T, T),
    Refl,
    Hole(String),
}
#[derive(Clone)]
struct Binding {
    name: String,
    ty: V,
    val: V,
}
type Env = Vec<Binding>;
#[derive(Clone)]
struct Closure {
    env: Env,
    name: String,
    body: T,
}
enum Value {
    Nat,
    U(u8),
    Lit(u64),
    Pi(V, Closure),
    Lam(Closure),
    Eq(V, V, V),
    Refl,
    Free(usize, String),
    App(V, V),
}
struct Token<'a> {
    text: &'a str,
    pos: usize,
}
struct Lexer<'a> {
    ts: Vec<Token<'a>>,
    i: usize,
}
fn reserved(x: &str) -> bool {
    matches!(
        x,
        "Nat" | "Type" | "Type1" | "Pi" | "lam" | "Eq" | "app" | "ann" | "refl" | "theorem"
    )
}
fn valid_name(x: &str) -> bool {
    !reserved(x)
        && x.len() <= 64
        && x.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Res<Self> {
        if s.len() > MAX_SOURCE_BYTES {
            return Err("source exceeds 64 KiB".into());
        }
        let bytes = s.as_bytes();
        let mut ts = vec![];
        let mut i = 0;
        while i < bytes.len() {
            let start = i;
            let b = bytes[i];
            i += 1;
            if b.is_ascii_whitespace() {
                continue;
            }
            if b == b'#' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1
                }
                continue;
            }
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'?' {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1
                }
            } else if !b"():=;".contains(&b) {
                return Err(format!("invalid character at byte {start}"));
            }
            ts.push(Token {
                text: &s[start..i],
                pos: start,
            });
            if ts.len() > 16384 {
                return Err("token limit".into());
            }
        }
        Ok(Self { ts, i: 0 })
    }
    fn take(&mut self) -> Res<&'a str> {
        let t = self.ts.get(self.i).ok_or("unexpected end of proof file")?;
        self.i += 1;
        Ok(t.text)
    }
    fn want(&mut self, s: &str) -> Res<()> {
        let t = self.take()?;
        if t == s {
            Ok(())
        } else {
            Err(format!(
                "expected {s}, got {t} at byte {}",
                self.ts[self.i - 1].pos
            ))
        }
    }
    fn name(&mut self) -> Res<String> {
        let n = self.take()?;
        if valid_name(n) {
            Ok(n.into())
        } else {
            Err(format!("invalid identifier {n}"))
        }
    }
    fn term(&mut self, d: usize) -> Res<T> {
        if d >= DEPTH {
            return Err("term depth limit".into());
        }
        let d = d + 1;
        let t = match self.take()? {
            "Nat" => Term::Nat,
            "Type" => Term::U(0),
            "Type1" => Term::U(1),
            "refl" => Term::Refl,
            "(" => {
                let op = self.take()?;
                let t = match op {
                    "Pi" => Term::Pi(self.name()?, self.term(d)?, self.term(d)?),
                    "lam" => Term::Lam(self.name()?, self.term(d)?),
                    "Eq" => Term::Eq(self.term(d)?, self.term(d)?, self.term(d)?),
                    "app" => Term::App(self.term(d)?, self.term(d)?),
                    "ann" => Term::Ann(self.term(d)?, self.term(d)?),
                    _ => return Err(format!("unknown form {op}")),
                };
                self.want(")")?;
                t
            }
            n if n.starts_with('?') && valid_name(&n[1..]) => Term::Hole(n[1..].into()),
            n if n.bytes().all(|b| b.is_ascii_digit()) => {
                Term::Lit(n.parse().map_err(|_| "Nat literal too large")?)
            }
            n if valid_name(n) => Term::Var(n.into()),
            n => return Err(format!("expected term, got {n}")),
        };
        Ok(Rc::new(t))
    }
}
#[derive(Debug, Serialize)]
pub(crate) struct Local {
    pub name: String,
    pub ty: String,
}
#[derive(Debug, Serialize)]
pub(crate) struct Goal {
    pub theorem: String,
    pub name: String,
    pub locals: Vec<Local>,
    pub expected: String,
}
#[derive(Debug, Serialize, Default)]
pub(crate) struct Report {
    pub proved: Vec<String>,
    pub goals: Vec<Goal>,
}
impl Report {
    pub(crate) fn has_open(&self) -> bool {
        !self.goals.is_empty()
    }
}
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for n in &self.proved {
            writeln!(f, "proved {n}")?
        }
        for g in &self.goals {
            write!(f, "{}: ?{}", g.theorem, g.name)?;
            for l in &g.locals {
                write!(f, " [{} : {}]", l.name, l.ty)?
            }
            writeln!(f, " : {}", g.expected)?
        }
        Ok(())
    }
}
fn rc(v: Value) -> V {
    Rc::new(v)
}
fn clo(env: &Env, name: &str, body: &T) -> Closure {
    Closure {
        env: env.clone(),
        name: name.into(),
        body: body.clone(),
    }
}
fn find<'a>(env: &'a Env, n: &str) -> Res<&'a Binding> {
    env.iter()
        .rev()
        .find(|b| b.name == n)
        .ok_or_else(|| format!("unknown or unproved name {n}"))
}
struct Kernel {
    work: usize,
    fresh: usize,
    globals: usize,
    theorem: String,
    report: Report,
}
impl Kernel {
    fn step(&mut self, d: usize) -> Res<usize> {
        if d >= DEPTH || self.work == 0 {
            return Err("proof complexity limit".into());
        }
        self.work -= 1;
        Ok(d + 1)
    }
    fn free(&mut self, n: &str) -> V {
        self.fresh += 1;
        rc(Value::Free(self.fresh, n.into()))
    }
    fn open(&mut self, c: &Closure, x: V, d: usize) -> Res<V> {
        let mut e = c.env.clone();
        // Evaluation only reads val. Types are read only by the checking functions.
        e.push(Binding {
            name: c.name.clone(),
            ty: rc(Value::Nat),
            val: x,
        });
        self.eval(&c.body, &e, d)
    }
    fn eval(&mut self, t: &T, e: &Env, d: usize) -> Res<V> {
        let d = self.step(d)?;
        Ok(match &**t {
            Term::Nat => rc(Value::Nat),
            Term::U(i) => rc(Value::U(*i)),
            Term::Lit(n) => rc(Value::Lit(*n)),
            Term::Var(n) => find(e, n)?.val.clone(),
            Term::Pi(n, a, b) => rc(Value::Pi(self.eval(a, e, d)?, clo(e, n, b))),
            Term::Lam(n, b) => rc(Value::Lam(clo(e, n, b))),
            Term::Eq(a, x, y) => rc(Value::Eq(
                self.eval(a, e, d)?,
                self.eval(x, e, d)?,
                self.eval(y, e, d)?,
            )),
            Term::Ann(x, _) => self.eval(x, e, d)?,
            Term::Refl => rc(Value::Refl),
            Term::App(f, x) => {
                let f = self.eval(f, e, d)?;
                let x = self.eval(x, e, d)?;
                match &*f {
                    Value::Lam(c) => self.open(c, x, d)?,
                    Value::Free(..) | Value::App(..) => rc(Value::App(f, x)),
                    _ => return Err("non-function application".into()),
                }
            }
            Term::Hole(_) => {
                return Err("an open goal cannot supply a value needed for evaluation".into());
            }
        })
    }
    fn same(&mut self, a: &V, b: &V, d: usize) -> Res<bool> {
        let d = self.step(d)?;
        if Rc::ptr_eq(a, b) {
            return Ok(true);
        }
        Ok(match (&**a, &**b) {
            (Value::Nat, Value::Nat) | (Value::Refl, Value::Refl) => true,
            (Value::Lit(x), Value::Lit(y)) => x == y,
            (Value::U(x), Value::U(y)) => x == y,
            (Value::Free(x, _), Value::Free(y, _)) => x == y,
            (Value::App(f, x), Value::App(g, y)) => self.same(f, g, d)? && self.same(x, y, d)?,
            (Value::Eq(t, x, y), Value::Eq(u, m, n)) => {
                self.same(t, u, d)? && self.same(x, m, d)? && self.same(y, n, d)?
            }
            (Value::Pi(x, c), Value::Pi(y, k)) => {
                self.same(x, y, d)? && self.same_bodies(c, k, d)?
            }
            (Value::Lam(c), Value::Lam(k)) => self.same_bodies(c, k, d)?,
            _ => false,
        })
    }
    fn same_bodies(&mut self, c: &Closure, k: &Closure, d: usize) -> Res<bool> {
        let x = self.free(&c.name);
        let a = self.open(c, x.clone(), d)?;
        let b = self.open(k, x, d)?;
        self.same(&a, &b, d)
    }
    fn local(&mut self, e: &Env, n: &str, ty: V) -> Res<Env> {
        if e.iter().any(|b| b.name == n) {
            return Err(format!("shadowed binding {n}; choose another name"));
        }
        let mut o = e.clone();
        o.push(Binding {
            name: n.into(),
            ty,
            val: self.free(n),
        });
        Ok(o)
    }
    fn typ(&mut self, t: &T, e: &Env, d: usize) -> Res<u8> {
        let before = self.report.goals.len();
        let k = self.infer(t, e, d)?;
        if before != self.report.goals.len() {
            return Err("holes are not allowed in types".into());
        }
        match &*k {
            Value::U(i) => Ok(*i),
            _ => Err("expected a type".into()),
        }
    }
    fn infer(&mut self, t: &T, e: &Env, d: usize) -> Res<V> {
        let d = self.step(d)?;
        Ok(match &**t {
            Term::Nat => rc(Value::U(0)),
            Term::U(i) => rc(Value::U(i + 1)),
            Term::Lit(_) => rc(Value::Nat),
            Term::Var(n) => find(e, n)?.ty.clone(),
            Term::Pi(n, a, b) => {
                let i = self.typ(a, e, d)?;
                let ta = self.eval(a, e, d)?;
                let es = self.local(e, n, ta)?;
                let j = self.typ(b, &es, d)?;
                rc(Value::U(i.max(j)))
            }
            Term::Eq(a, x, y) => {
                let i = self.typ(a, e, d)?;
                let a = self.eval(a, e, d)?;
                self.verify(x, &a, e, d)?;
                self.verify(y, &a, e, d)?;
                rc(Value::U(i))
            }
            Term::App(f, x) => {
                let f = self.infer(f, e, d)?;
                let Value::Pi(a, c) = &*f else {
                    return Err("application expects a Pi type".into());
                };
                self.verify(x, a, e, d)?;
                let v = self.eval(x, e, d)?;
                self.open(c, v, d)?
            }
            Term::Ann(x, a) => {
                self.typ(a, e, d)?;
                let a = self.eval(a, e, d)?;
                self.verify(x, &a, e, d)?;
                a
            }
            Term::Lam(..) | Term::Refl | Term::Hole(_) => {
                return Err("term needs an expected type (use ann)".into());
            }
        })
    }
    fn verify(&mut self, t: &T, a: &V, e: &Env, d: usize) -> Res<()> {
        let d = self.step(d)?;
        match &**t {
            Term::Lam(n, b) => {
                let Value::Pi(ty, c) = &**a else {
                    return Err("lambda requires a Pi goal".into());
                };
                let es = self.local(e, n, ty.clone())?;
                let cod = self.open(c, es.last().unwrap().val.clone(), d)?;
                self.verify(b, &cod, &es, d)
            }
            Term::Refl => {
                let Value::Eq(_, x, y) = &**a else {
                    return Err("refl requires an equality goal".into());
                };
                if self.same(x, y, d)? {
                    Ok(())
                } else {
                    Err("refl: endpoints are not definitionally equal".into())
                }
            }
            Term::Hole(n) => {
                if self.report.goals.len() >= GOALS {
                    return Err("goal limit".into());
                }
                let mut locals = vec![];
                for b in &e[self.globals..] {
                    locals.push(Local {
                        name: b.name.clone(),
                        ty: self.show(&b.ty, d)?,
                    })
                }
                let expected = self.show(a, d)?;
                self.report.goals.push(Goal {
                    theorem: self.theorem.clone(),
                    name: n.clone(),
                    locals,
                    expected,
                });
                Ok(())
            }
            _ => {
                let b = self.infer(t, e, d)?;
                if self.same(&b, a, d)? {
                    Ok(())
                } else {
                    Err(format!(
                        "type mismatch: expected {}, found {}",
                        self.show(a, d)?,
                        self.show(&b, d)?
                    ))
                }
            }
        }
    }
    fn show(&mut self, v: &V, d: usize) -> Res<String> {
        let d = self.step(d)?;
        let s = match &**v {
            Value::Nat => "Nat".into(),
            Value::U(0) => "Type".into(),
            Value::U(i) => format!("Type{i}"),
            Value::Lit(n) => n.to_string(),
            Value::Refl => "refl".into(),
            Value::Free(_, n) => n.clone(),
            Value::App(f, a) => format!("(app {} {})", self.show(f, d)?, self.show(a, d)?),
            Value::Eq(t, x, y) => format!(
                "(Eq {} {} {})",
                self.show(t, d)?,
                self.show(x, d)?,
                self.show(y, d)?
            ),
            Value::Pi(a, c) => {
                let x = self.free(&c.name);
                let b = self.open(c, x, d)?;
                format!("(Pi {} {} {})", c.name, self.show(a, d)?, self.show(&b, d)?)
            }
            Value::Lam(c) => {
                let x = self.free(&c.name);
                let b = self.open(c, x, d)?;
                format!("(lam {} {})", c.name, self.show(&b, d)?)
            }
        };
        if s.len() > 2048 {
            return Err("goal display limit".into());
        }
        Ok(s)
    }
}
pub(crate) fn check(source: &str) -> Res<Report> {
    let mut p = Lexer::new(source)?;
    let mut k = Kernel {
        work: STEPS,
        fresh: 0,
        globals: 0,
        theorem: String::new(),
        report: Report::default(),
    };
    let mut env = vec![];
    let mut names = HashSet::new();
    if p.ts.is_empty() {
        return Err("empty proof file".into());
    }
    while p.i < p.ts.len() {
        p.want("theorem")?;
        let n = p.name()?;
        if !names.insert(n.clone()) {
            return Err(format!("duplicate declaration {n}"));
        }
        if names.len() > DECLS {
            return Err("declaration limit".into());
        }
        p.want(":")?;
        let a = p.term(0)?;
        p.want("=")?;
        let t = p.term(0)?;
        p.want(";")?;
        k.theorem = n.clone();
        k.globals = env.len();
        let res = (|| -> Res<()> {
            k.typ(&a, &env, 0)?;
            let a = k.eval(&a, &env, 0)?;
            let before = k.report.goals.len();
            k.verify(&t, &a, &env, 0)?;
            if k.report.goals.len() == before {
                let val = k.eval(&t, &env, 0)?;
                env.push(Binding {
                    name: n.clone(),
                    ty: a,
                    val,
                });
                k.report.proved.push(n.clone())
            }
            Ok(())
        })();
        res.map_err(|s| format!("{n}: {s}"))?;
    }
    Ok(k.report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn id_and_dependent_application() {
        let r = check(
            "theorem id : (Pi a Type (Pi x a a)) = (lam t (lam y y));
   theorem beta : (Eq Nat (app (app id Nat) 42) 42) = refl;
   theorem self_eq : (Pi x Nat (Eq Nat x x)) = (lam n refl);
   theorem copy : (Eq Nat 9 9) = (app self_eq 9);",
        )
        .unwrap();
        assert_eq!(r.proved, ["id", "beta", "self_eq", "copy"]);
        assert!(!r.has_open())
    }
    #[test]
    fn alpha_and_annotation() {
        assert!(check(
            "theorem e : (Eq (Pi x Nat Nat) (lam a a) (lam b b)) = refl;
 theorem p : (Eq Nat (app (ann (lam n n) (Pi k Nat Nat)) 7) 7) = refl;"
        )
        .is_ok())
    }
    #[test]
    fn goal_context() {
        let r = check("theorem pending : (Pi n Nat (Eq Nat n n)) = (lam x ?step);").unwrap();
        assert!(r.has_open());
        assert!(r.proved.is_empty());
        let g = &r.goals[0];
        assert_eq!((&*g.locals[0].name, &*g.locals[0].ty), ("x", "Nat"));
        assert_eq!(g.expected, "(Eq Nat x x)");
    }
    #[test]
    fn invalid_rejected() {
        for s in [
            "theorem p : (Eq Nat 0 1) = refl;",
            "theorem p : Type = Type;",
            "theorem p : (Pi x Nat (Eq Nat x 0)) = (lam y refl);",
            "theorem p : Nat = p;",
            "theorem p : ?T = 0;",
            "theorem p : (Eq Nat 0 ?x) = refl;",
            "theorem p : Nat = (app 1 2);",
            "theorem p : Nat = ?h; theorem q : Nat = p;",
            "theorem p : Nat = unknown;",
            "theorem p : Nat = 0; theorem p : Nat = 1;",
            "theorem p : Nat = 1; extra",
            "",
            "theorem p : Nat = 18446744073709551616;",
            "theorem p : Nat = (ann 1 Type);",
            "theorem p : (Eq Type Nat Type) = refl;",
            "theorem p : (Eq (Pi z Nat Nat) (lam x 1) (lam y 2)) = refl;",
            "theorem p : (Pi n Nat (Pi n Nat Nat)) = (lam x (lam y 0));",
        ] {
            assert!(check(s).is_err(), "unexpected success: {s}")
        }
    }
    #[test]
    fn bounded_inputs() {
        assert!(check(&"#".repeat(MAX_SOURCE_BYTES + 1)).is_err());
        assert!(check(&format!(
            "theorem x : Nat = {}0{};",
            "(ann ".repeat(70),
            " Nat)".repeat(70)
        ))
        .is_err());
        let src = (0..130)
            .map(|i| format!("theorem t{i} : Nat = ?h;"))
            .collect::<String>();
        assert!(check(&src).is_err());
    }
}

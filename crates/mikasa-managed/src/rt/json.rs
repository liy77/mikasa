use super::*;

pub fn to_json(v: V) -> V {
    if !is_ptr(v) {
        return v;
    }
    match obj(v) {
        Obj::List(xs) => {
            for x in xs.iter_mut() {
                *x = to_json(*x);
            }
            v
        }
        Obj::Tuple(xs) => list(xs.iter().map(|x| to_json(*x)).collect()),
        Obj::Map(m) => {
            for e in m.entries.iter_mut() {
                e.1 = to_json(e.1);
            }
            v
        }
        Obj::Set(m) => list(m.entries.iter().map(|e| to_json(e.0)).collect()),
        Obj::Record(c, xs) => {
            let names = rt().meta.classes[*c as usize].fields.clone();
            let mut m = Map::default();
            for (n, x) in names.into_iter().zip(xs.iter()) {
                m.insert(string(n), to_json(*x));
            }
            alloc(Obj::Map(m))
        }
        Obj::Variant(i, xs) => {
            let name = rt().meta.variants[*i as usize].name.clone();
            if xs.is_empty() {
                string(name)
            } else {
                let mut m = Map::default();
                let body = if xs.len() == 1 {
                    to_json(xs[0])
                } else {
                    list(xs.iter().map(|x| to_json(*x)).collect())
                };
                m.insert(string(name), body);
                alloc(Obj::Map(m))
            }
        }
        Obj::Bytes(b) => list(b.iter().map(|x| int(*x as i64)).collect()),
        Obj::Err(e) | Obj::Okay(e) => to_json(*e),
        Obj::Closure(..) | Obj::Native(_) | Obj::Cell(_) | Obj::Iter(_) => NULL,
        _ => v,
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at byte {}", c as char, self.i))
        }
    }
    fn lit(&mut self, w: &str, v: V) -> Result<V, String> {
        if self.s[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(format!("invalid literal at byte {}", self.i))
        }
    }
    fn value(&mut self) -> Result<V, String> {
        self.depth += 1;
        if self.depth > 256 {
            return Err("json nested too deeply".into());
        }
        let v = match self.peek() {
            Some(b'{') => {
                self.i += 1;
                let mut m = Map::default();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        let k = self.text()?;
                        self.eat(b':')?;
                        let x = self.value()?;
                        m.insert(string(k), x);
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            _ => {
                                self.eat(b'}')?;
                                break;
                            }
                        }
                    }
                }
                alloc(Obj::Map(m))
            }
            Some(b'[') => {
                self.i += 1;
                let mut xs = Vec::new();
                if self.peek() == Some(b']') {
                    self.i += 1;
                } else {
                    loop {
                        xs.push(self.value()?);
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            _ => {
                                self.eat(b']')?;
                                break;
                            }
                        }
                    }
                }
                list(xs)
            }
            Some(b'"') => string(self.text()?),
            Some(b't') => self.lit("true", TRUE)?,
            Some(b'f') => self.lit("false", FALSE)?,
            Some(b'n') => self.lit("null", NULL)?,
            Some(b'-' | b'0'..=b'9') => self.number()?,
            _ => return Err(format!("unexpected input at byte {}", self.i)),
        };
        self.depth -= 1;
        Ok(v)
    }
    fn number(&mut self) -> Result<V, String> {
        let st = self.i;
        while self.i < self.s.len()
            && matches!(
                self.s[self.i],
                b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
            )
        {
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.s[st..self.i]).unwrap();
        if let Ok(i) = t.parse::<i64>() {
            return Ok(int(i));
        }
        t.parse::<f64>()
            .map(float)
            .map_err(|_| format!("invalid number {t}"))
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.s.get(self.i..self.i + 4).ok_or("short escape")?;
        self.i += 4;
        u32::from_str_radix(std::str::from_utf8(h).map_err(|e| e.to_string())?, 16)
            .map_err(|e| e.to_string())
    }
    fn text(&mut self) -> Result<String, String> {
        if self.s.get(self.i) != Some(&b'"') {
            return Err(format!("expected string at byte {}", self.i));
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i).ok_or("unterminated string")?;
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.s.get(self.i).ok_or("unterminated escape")?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let mut u = self.hex4()?;
                            if (0xD800..0xDC00).contains(&u) && self.s[self.i..].starts_with(b"\\u")
                            {
                                self.i += 2;
                                let l = self.hex4()?;
                                u = 0x10000
                                    + ((u - 0xD800) << 10)
                                    + (l.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            let ch = char::from_u32(u).unwrap_or('\u{FFFD}');
                            let mut b = [0; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

pub fn parse(s: &str) -> Result<V, String> {
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
        depth: 0,
    };
    let v = p.value()?;
    if p.peek().is_some() {
        return Err(format!("trailing characters at byte {}", p.i));
    }
    Ok(v)
}

fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write(out: &mut String, v: V, pretty: bool, level: usize) {
    let nl = |out: &mut String, l: usize| {
        if pretty {
            out.push('\n');
            out.push_str(&"  ".repeat(l));
        }
    };
    match v {
        NULL => return out.push_str("null"),
        TRUE => return out.push_str("true"),
        FALSE => return out.push_str("false"),
        _ => {}
    }
    if let Some(i) = as_int(v) {
        return out.push_str(&i.to_string());
    }
    if !is_ptr(v) {
        return out.push_str("null");
    }
    match obj(v) {
        Obj::Str(s) => write_str(out, s),
        Obj::Float(f) => {
            if f.is_finite() {
                out.push_str(&show(v));
            } else {
                out.push_str("null");
            }
        }
        Obj::List(xs) | Obj::Tuple(xs) => {
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                nl(out, level + 1);
                write(out, *x, pretty, level + 1);
            }
            if !xs.is_empty() {
                nl(out, level);
            }
            out.push(']');
        }
        Obj::Map(m) => {
            out.push('{');
            for (i, (k, x)) in m.entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                nl(out, level + 1);
                write_str(out, &show(*k));
                out.push_str(if pretty { ": " } else { ":" });
                write(out, *x, pretty, level + 1);
            }
            if !m.entries.is_empty() {
                nl(out, level);
            }
            out.push('}');
        }
        Obj::Closure(..) | Obj::Native(_) | Obj::Cell(_) | Obj::Iter(_) | Obj::Range(..) => {
            out.push_str("null")
        }
        _ => write(out, to_json(v), pretty, level),
    }
}

pub fn stringify(v: V, pretty: bool) -> String {
    let mut out = String::new();
    write(&mut out, v, pretty, 0);
    out
}

pub fn at(v: V, path: &str) -> V {
    let mut cur = v;
    if path.is_empty() {
        return cur;
    }
    for part in path.split('.') {
        cur = if let Some(m) = map_of(cur) {
            m.get_str(part).unwrap_or(NULL)
        } else if let Some(xs) = items(cur) {
            part.parse::<usize>()
                .ok()
                .and_then(|i| xs.get(i).copied())
                .unwrap_or(NULL)
        } else {
            NULL
        };
    }
    cur
}

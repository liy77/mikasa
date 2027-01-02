use super::*;

pub fn call_method(id: u32, argv: &[V]) -> V {
    let recv = argv[0];
    let r = rt();
    if is_ptr(recv) {
        if let Obj::Record(c, _) = obj(recv) {
            if let Some(off) = r.methods[*c as usize].get(&id) {
                return code_at(*off, NULL, argv);
            }
        }
    }
    let name = r.meta.names[id as usize].as_str();
    let name: &'static str = unsafe { std::mem::transmute(name) };
    let args = &argv[1..];
    let own = match name {
        "get" => args.is_empty(),
        "set" => args.len() == 1,
        "unwrap" | "expect" | "is_ok" | "is_err" | "is_some" | "is_none" | "__res_unwrap"
        | "__res_unwrap_or" => true,
        _ => false,
    };
    if sync::is_lock_guard(recv) && !own {
        let mut inner = argv.to_vec();
        inner[0] = sync::inner(recv);
        return call_method(id, &inner);
    }
    if sync::is_lock(recv)
        && matches!(
            name,
            "lock" | "read" | "write" | "try_lock" | "try_read" | "try_write"
        )
    {
        if let Obj::Native(n) = obj(recv) {
            return n.call(name, &[recv]).unwrap_or(NULL);
        }
    }
    if let Some(v) = builtin(recv, name, args) {
        return v;
    }
    // A closure stored in a field.
    if is_ptr(recv) {
        if let Obj::Record(c, xs) = obj(recv) {
            if let Some(p) = r.meta.classes[*c as usize]
                .fields
                .iter()
                .position(|f| f == name)
            {
                return call(xs[p], args);
            }
        }
    }
    fail(format!("{} has no method {name}", kind(recv)))
}

fn a(args: &[V], i: usize) -> V {
    *args
        .get(i)
        .unwrap_or_else(|| fail("missing method argument"))
}

fn opt_method(v: V, name: &str, args: &[V]) -> Option<V> {
    let e = is_err(v);
    let none = v == NULL;
    Some(match name {
        "is_some" => boolean(!none),
        "is_none" | "is_null" => boolean(none),
        "is_ok" => boolean(!e),
        "is_err" => boolean(e),
        "ok" => {
            if e {
                NULL
            } else {
                v
            }
        }
        "err" => {
            if e {
                err_of(v)
            } else {
                NULL
            }
        }
        "unwrap" | "expect" => {
            if e {
                fail(format!("unwrap on error: {}", show(err_of(v))))
            }
            if none {
                fail(if args.is_empty() {
                    "unwrap on None".into()
                } else {
                    show(args[0])
                })
            }
            v
        }
        "unwrap_or" => {
            if e || none {
                a(args, 0)
            } else {
                v
            }
        }
        "unwrap_or_else" => {
            if e {
                call(a(args, 0), &[err_of(v)])
            } else if none {
                call(a(args, 0), &[])
            } else {
                v
            }
        }
        "map_err" => {
            if e {
                err(call(a(args, 0), &[err_of(v)]))
            } else {
                v
            }
        }
        "ok_or" => {
            if none {
                err(a(args, 0))
            } else {
                v
            }
        }
        "ok_or_else" => {
            if none {
                err(call(a(args, 0), &[]))
            } else {
                v
            }
        }
        "is_some_and" => boolean(!none && truth(call(a(args, 0), &[v]))),
        "is_none_or" => boolean(none || truth(call(a(args, 0), &[v]))),
        "or" => {
            if none || e {
                a(args, 0)
            } else {
                v
            }
        }
        "or_else" => {
            if e {
                call(a(args, 0), &[err_of(v)])
            } else if none {
                call(a(args, 0), &[])
            } else {
                v
            }
        }
        "and_then" => {
            if none || e {
                v
            } else {
                call(a(args, 0), &[v])
            }
        }
        "take" if !is_list(v) => v,
        _ => return None,
    })
}

fn err_of(v: V) -> V {
    match obj(v) {
        Obj::Err(e) => *e,
        _ => NULL,
    }
}

fn is_list(v: V) -> bool {
    items(v).is_some()
}

fn json_method(v: V, name: &str, args: &[V]) -> Option<V> {
    let o = |x: Option<V>| x.unwrap_or(NULL);
    let is = |f: fn(&Obj) -> bool| boolean(is_ptr(v) && f(obj(v)));
    Some(match name {
        "as_str" => o(as_str(v).map(|_| v)),
        "as_int" | "as_i64" | "as_u64" => o(as_int(v).map(int).or_else(|| {
            if is_float(v) && want_float(v).fract() == 0.0 {
                Some(int(want_float(v) as i64))
            } else {
                None
            }
        })),
        "as_float" | "as_f64" => o(as_float(v).map(float)),
        "as_bool" => {
            if matches!(v, TRUE | FALSE) {
                v
            } else {
                NULL
            }
        }
        "as_array" => {
            if is_list(v) {
                v
            } else {
                NULL
            }
        }
        "as_object" => {
            if map_of(v).is_some() {
                v
            } else {
                NULL
            }
        }
        "str_or" => as_str(v).map_or(a(args, 0), |_| v),
        "int_or" => match as_int(v) {
            Some(i) => int(i),
            None if is_float(v) && want_float(v).fract() == 0.0 => int(want_float(v) as i64),
            None => a(args, 0),
        },
        "float_or" => as_float(v).map_or(a(args, 0), float),
        "bool_or" => {
            if matches!(v, TRUE | FALSE) {
                v
            } else {
                a(args, 0)
            }
        }
        "is_object" => is(|x| matches!(x, Obj::Map(_))),
        "is_array" => is(|x| matches!(x, Obj::List(_))),
        "is_str" | "is_string" => boolean(as_str(v).is_some()),
        "is_int" | "is_i64" | "is_u64" => boolean(as_int(v).is_some()),
        "is_number" => boolean(as_float(v).is_some()),
        "is_bool" | "is_boolean" => boolean(matches!(v, TRUE | FALSE)),
        "to_json" => json::to_json(v),
        _ => return None,
    })
}

pub fn builtin(v: V, name: &str, args: &[V]) -> Option<V> {
    let inner = super::ok_value(v);
    if inner != v {
        match name {
            "__res_map" => return Some(super::okay(call(a(args, 0), &[inner]))),
            "__res_and_then" => return Some(call(a(args, 0), &[inner])),
            "__res_or" | "__res_or_else" => return Some(v),
            "ok"
            | "unwrap"
            | "expect"
            | "unwrap_or"
            | "unwrap_or_else"
            | "unwrap_or_default"
            | "__res_unwrap"
            | "__res_unwrap_or"
            | "__res_unwrap_or_else" => return Some(inner),
            _ => {}
        }
    }
    match name {
        "opt_map" => {
            return Some(if v == NULL || is_err(v) {
                v
            } else {
                call(a(args, 0), &[v])
            })
        }
        "opt_filter" => {
            return Some(if v != NULL && truth(call(a(args, 0), &[v])) {
                v
            } else {
                NULL
            })
        }
        "unwrap_or_default" => {
            return Some(if v == NULL || is_err(v) {
                args.first().copied().unwrap_or_else(|| string(""))
            } else {
                v
            })
        }
        "__res_unwrap" => {
            if is_err(v) {
                fail(format!("unwrap on error: {}", show(err_of(v))))
            }
            return Some(v);
        }
        "__res_unwrap_or" => return Some(if is_err(v) { a(args, 0) } else { v }),
        "__res_unwrap_or_else" => {
            return Some(if is_err(v) {
                call(a(args, 0), &[err_of(v)])
            } else {
                v
            })
        }
        "__res_map" => {
            return Some(if is_err(v) {
                v
            } else {
                super::okay(call(a(args, 0), &[v]))
            })
        }
        "__res_and_then" => return Some(if is_err(v) { v } else { call(a(args, 0), &[v]) }),
        "__res_or" => return Some(if is_err(v) { a(args, 0) } else { v }),
        "__res_or_else" => {
            return Some(if is_err(v) {
                call(a(args, 0), &[err_of(v)])
            } else {
                v
            })
        }
        _ => {}
    }
    if is_ptr(v) {
        if let Obj::Native(n) = obj(v) {
            if let Some(x) = n.call(name, args) {
                return Some(x);
            }
        }
    }
    if let Some(x) = opt_method(v, name, args) {
        return Some(x);
    }
    if let Some(x) = json_method(v, name, args) {
        return Some(x);
    }
    match name {
        "to_string" => return Some(string(show(v))),
        "clone" | "to_owned" => return Some(clone_value(v)),
        "cloned" | "copied" => return Some(v),
        "into" | "as_ref" | "as_mut" => return Some(v),
        _ => {}
    }
    if v == NULL || is_err(v) {
        return match name {
            "map" | "filter" => Some(v),
            "get" => Some(NULL),
            "has" | "contains_key" | "contains" => Some(FALSE),
            "len" => Some(int(0)),
            "is_empty" => Some(TRUE),
            "keys" | "values" | "entries" => Some(list(Vec::new())),
            _ => None,
        };
    }
    if let Some(s) = as_str(v) {
        if let Some(x) = str_method(s, name, args) {
            return Some(x);
        }
    } else if let Some(i) = as_int(v) {
        if let Some(x) = int_method(i, name, args) {
            return Some(x);
        }
    } else if is_float(v) {
        if let Some(x) = float_method(want_float(v), name, args) {
            return Some(x);
        }
    } else if is_ptr(v) {
        let x = match obj(v) {
            Obj::List(_) | Obj::Tuple(_) => list_method(v, name, args),
            // What a derived `Hash` answers when the type has no `hash` of its own.
            Obj::Record(class, values)
                if name.starts_with("set_") || name.starts_with("try_set_") =>
            {
                super::invariant::setter(*class, values, name, args)
            }
            Obj::Record(..) if name == "reflect" && args.is_empty() => Some(super::reflect::of(v)),
            Obj::Record(..) if name == "hash" && args.is_empty() => {
                Some(int(i64::from(record_hash(v, 2_166_136_261))))
            }
            Obj::Map(_) => map_method(v, name, args),
            Obj::Set(_) => set_method(v, name, args),
            Obj::Bytes(_) => bytes_method(v, name, args),
            Obj::Range(lo, hi) => {
                let (lo, hi) = (*lo, *hi);
                match name {
                    "contains" => {
                        let n = want_int(a(args, 0));
                        Some(boolean(n >= lo && n < hi))
                    }
                    "len" => Some(int((hi - lo).max(0))),
                    "step_by" => {
                        let st = want_usize(a(args, 0)).max(1);
                        Some(list((lo..hi).step_by(st).map(int).collect()))
                    }
                    _ => {
                        let l = list(iterate(v));
                        let _k = Root::new(l);
                        list_method(l, name, args)
                    }
                }
            }
            Obj::Closure(..) if name == "call" => Some(call(v, args)),
            _ => None,
        };
        if x.is_some() {
            return x;
        }
    }
    match name {
        "has" | "contains_key" => Some(FALSE),
        "keys" | "values" | "entries" => Some(list(Vec::new())),
        "map" => Some(call(a(args, 0), &[v])),
        "filter" => Some(if truth(call(a(args, 0), &[v])) {
            v
        } else {
            NULL
        }),
        "cmp" => Some(int(compare(v, a(args, 0)) as i64)),
        "then" => Some(if v == int(0) { a(args, 0) } else { v }),
        "then_with" => Some(if v == int(0) {
            call(a(args, 0), &[])
        } else {
            v
        }),
        "reverse" if as_int(v).is_some() => Some(int(-want_int(v))),
        _ => None,
    }
}

fn pattern_matches(p: V, c: char) -> bool {
    if let Some(s) = as_str(p) {
        return s.contains(c);
    }
    truth(call(p, &[string(c.to_string())]))
}

fn span(args: &[V], len: usize) -> (usize, usize) {
    let lo = args
        .first()
        .map_or(0, |x| want_int(*x).max(0) as usize)
        .min(len);
    let hi = match args.get(1).map(|x| want_int(*x)) {
        Some(h) if h >= 0 => (h as usize).min(len),
        _ => len,
    };
    (lo, hi.max(lo))
}

fn strs<'a>(it: impl Iterator<Item = &'a str>) -> V {
    list(it.map(string).collect())
}

fn str_method(s: &str, name: &str, args: &[V]) -> Option<V> {
    let s0 = || want_str(a(args, 0));
    let first = || s.chars().next().unwrap_or('\0');
    let all = |f: fn(char) -> bool| boolean(!s.is_empty() && s.chars().all(f));
    Some(match name {
        "len" | "count" | "char_count" => int(s.chars().count() as i64),
        "char_at" => {
            let i = want_int(a(args, 0));
            string(
                usize::try_from(i)
                    .ok()
                    .and_then(|i| s.chars().nth(i))
                    .map(String::from)
                    .unwrap_or_default(),
            )
        }
        "is_empty" => boolean(s.is_empty()),
        "trim" => string(s.trim()),
        "trim_start" => string(s.trim_start()),
        "trim_end" => string(s.trim_end()),
        "trim_matches" | "trim_start_matches" | "trim_end_matches" => {
            let p = a(args, 0);
            let owned = s.to_owned();
            let f = |c: char| pattern_matches(p, c);
            string(match name {
                "trim_matches" => owned.trim_matches(f),
                "trim_start_matches" => owned.trim_start_matches(f),
                _ => owned.trim_end_matches(f),
            })
        }
        "find" | "rfind" => {
            let p = a(args, 0);
            let found = if let Some(t) = as_str(p) {
                if name == "find" {
                    s.find(t)
                } else {
                    s.rfind(t)
                }
            } else {
                let owned = s.to_owned();
                if name == "find" {
                    owned.find(|c| pattern_matches(p, c))
                } else {
                    owned.rfind(|c| pattern_matches(p, c))
                }
            };
            if name == "find" {
                int(found.map_or(-1, |i| i as i64))
            } else {
                opt(found.map(|i| int(i as i64)))
            }
        }
        "contains" => {
            let p = a(args, 0);
            boolean(match as_str(p) {
                Some(t) => s.contains(t),
                None => s.to_owned().chars().any(|c| pattern_matches(p, c)),
            })
        }
        "starts_with" => {
            let p = a(args, 0);
            boolean(match as_str(p) {
                Some(t) => s.starts_with(t),
                None => s.chars().next().is_some_and(|c| pattern_matches(p, c)),
            })
        }
        "ends_with" => {
            let p = a(args, 0);
            boolean(match as_str(p) {
                Some(t) => s.ends_with(t),
                None => s.chars().last().is_some_and(|c| pattern_matches(p, c)),
            })
        }
        "strip_prefix" => opt(s.strip_prefix(s0()).map(string)),
        "strip_suffix" => opt(s.strip_suffix(s0()).map(string)),
        "replace" => string(s.replace(s0(), want_str(a(args, 1)))),
        "replacen" => string(s.replacen(s0(), want_str(a(args, 1)), want_usize(a(args, 2)))),
        "split" | "split_where" => {
            let p = a(args, 0);
            if let Some(t) = as_str(p) {
                if t.is_empty() {
                    list(s.chars().map(|c| string(c.to_string())).collect())
                } else {
                    strs(s.split(t))
                }
            } else if let Some(xs) = items(p) {
                let set: String = xs.iter().map(|x| want_str(*x)).collect();
                strs(s.split(|c| set.contains(c)))
            } else {
                let owned = s.to_owned();
                strs(owned.split(|c| pattern_matches(p, c)))
            }
        }
        "splitn" => strs(s.splitn(want_usize(a(args, 0)), want_str(a(args, 1)))),
        "rsplit" => strs(s.rsplit(s0())),
        "rsplitn" => strs(s.rsplitn(want_usize(a(args, 0)), want_str(a(args, 1)))),
        "split_once" => opt(s
            .split_once(s0())
            .map(|(x, y)| tuple(vec![string(x), string(y)]))),
        "rsplit_once" => opt(s
            .rsplit_once(s0())
            .map(|(x, y)| tuple(vec![string(x), string(y)]))),
        "split_whitespace" => strs(s.split_whitespace()),
        "lines" => strs(s.lines()),
        "chars" => list(s.chars().map(|c| string(c.to_string())).collect()),
        "char_indices" => list(
            s.char_indices()
                .map(|(i, c)| tuple(vec![int(i as i64), string(c.to_string())]))
                .collect(),
        ),
        "bytes" | "as_bytes" => list(s.bytes().map(|b| int(b as i64)).collect()),
        "byte_at" => int(usize::try_from(want_int(a(args, 0)))
            .ok()
            .and_then(|i| s.as_bytes().get(i))
            .map_or(-1, |b| *b as i64)),
        "byte_len" => int(s.len() as i64),
        "is_char_boundary" => boolean(s.is_char_boundary(want_usize(a(args, 0)))),
        "slice" => {
            let (lo, hi) = span(args, s.len());
            string(s.get(lo..hi).unwrap_or(""))
        }
        "get" => {
            let i = a(args, 0);
            if is_ptr(i) {
                if let Obj::Range(lo, hi) = obj(i) {
                    return Some(opt(s.get(*lo as usize..*hi as usize).map(string)));
                }
            }
            opt(s.chars().nth(want_usize(i)).map(|c| string(c.to_string())))
        }
        "take_chars" => string(s.chars().take(want_usize(a(args, 0))).collect::<String>()),
        "skip_chars" => string(s.chars().skip(want_usize(a(args, 0))).collect::<String>()),
        "to_lowercase" => string(s.to_lowercase()),
        "to_uppercase" => string(s.to_uppercase()),
        "to_ascii_lowercase" => string(s.to_ascii_lowercase()),
        "to_ascii_uppercase" => string(s.to_ascii_uppercase()),
        "eq_ignore_ascii_case" => boolean(s.eq_ignore_ascii_case(s0())),
        "repeat" => string(s.repeat(want_usize(a(args, 0)))),
        "matches" => strs(s.matches(s0())),
        "match_indices" => list(
            s.match_indices(s0())
                .map(|(i, m)| tuple(vec![int(i as i64), string(m)]))
                .collect(),
        ),
        "parse" => match s.trim().parse::<i64>() {
            Ok(i) => int(i),
            Err(_) => match s.trim().parse::<f64>() {
                Ok(f) => float(f),
                Err(_) => err_str(format!("could not parse `{s}`")),
            },
        },
        "parse_int" => match s.trim().parse::<i64>() {
            Ok(i) => int(i),
            Err(e) => err_str(e.to_string()),
        },
        "parse_float" => match s.trim().parse::<f64>() {
            Ok(f) => float(f),
            Err(e) => err_str(e.to_string()),
        },
        "parse_bool" => match s.trim().parse::<bool>() {
            Ok(b) => boolean(b),
            Err(e) => err_str(e.to_string()),
        },
        "is_alphanumeric" => all(char::is_alphanumeric),
        "is_alphabetic" => all(char::is_alphabetic),
        "is_numeric" => all(char::is_numeric),
        "is_whitespace" => all(char::is_whitespace),
        "is_uppercase" => all(char::is_uppercase),
        "is_lowercase" => all(char::is_lowercase),
        "is_control" => all(char::is_control),
        "is_ascii" => boolean(s.is_ascii()),
        "is_ascii_digit" => all(|c| c.is_ascii_digit()),
        "is_ascii_hexdigit" => all(|c| c.is_ascii_hexdigit()),
        "is_ascii_alphanumeric" => all(|c| c.is_ascii_alphanumeric()),
        "is_ascii_alphabetic" => all(|c| c.is_ascii_alphabetic()),
        "is_ascii_whitespace" => all(|c| c.is_ascii_whitespace()),
        "is_ascii_punctuation" => all(|c| c.is_ascii_punctuation()),
        "is_ascii_uppercase" => all(|c| c.is_ascii_uppercase()),
        "is_ascii_lowercase" => all(|c| c.is_ascii_lowercase()),
        "to_digit" => opt(first()
            .to_digit(want_int(a(args, 0)) as u32)
            .map(|d| int(d as i64))),
        "code" => int(first() as i64),
        "len_utf8" => int(first().len_utf8() as i64),
        "split_at" => {
            let (x, y) = s.split_at(want_usize(a(args, 0)));
            tuple(vec![string(x), string(y)])
        }
        _ => return None,
    })
}

fn int_method(i: i64, name: &str, args: &[V]) -> Option<V> {
    let x = |n: usize| want_int(a(args, n));
    if matches!(name, "min" | "max" | "clamp") && args.iter().any(|v| is_float(*v)) {
        return float_method(i as f64, name, args);
    }
    Some(match name {
        "abs" => int(i
            .checked_abs()
            .unwrap_or_else(|| fail("integer absolute value overflow"))),
        "to_float" => float(i as f64),
        "min" => int(i.min(x(0))),
        "max" => int(i.max(x(0))),
        "clamp" => int(i.max(x(0)).min(x(1))),
        "pow" => int(i.wrapping_pow(x(0) as u32)),
        "signum" => int(i.signum()),
        "abs_diff" => int(i.abs_diff(x(0)) as i64),
        "saturating_sub" => int(i.saturating_sub(x(0))),
        "saturating_add" => int(i.saturating_add(x(0))),
        "saturating_mul" => int(i.saturating_mul(x(0))),
        "checked_div" => opt(i.checked_div(x(0)).map(int)),
        "checked_add" => opt(i.checked_add(x(0)).map(int)),
        "checked_sub" => opt(i.checked_sub(x(0)).map(int)),
        "checked_mul" => opt(i.checked_mul(x(0)).map(int)),
        "rem_euclid" => int(i.rem_euclid(x(0))),
        "div_euclid" => int(i.div_euclid(x(0))),
        "div_ceil" => int((i + x(0) - 1) / x(0)),
        "count_ones" => int(i.count_ones() as i64),
        "leading_zeros" => int(i.leading_zeros() as i64),
        "trailing_zeros" => int(i.trailing_zeros() as i64),
        "is_positive" => boolean(i > 0),
        "is_negative" => boolean(i < 0),
        "sqrt" | "floor" | "ceil" | "round" | "sin" | "cos" | "tan" | "exp" | "ln" | "log10"
        | "atan2" | "powf" | "powi" | "is_finite" | "is_nan" => {
            return float_method(i as f64, name, args)
        }
        _ => return None,
    })
}

fn float_method(f: f64, name: &str, args: &[V]) -> Option<V> {
    let x = |n: usize| want_float(a(args, n));
    Some(match name {
        "abs" => float(f.abs()),
        "min" => float(f.min(x(0))),
        "max" => float(f.max(x(0))),
        "clamp" => float(f.max(x(0)).min(x(1))),
        "pow" | "powf" => float(f.powf(x(0))),
        "powi" => float(f.powi(want_int(a(args, 0)) as i32)),
        "sqrt" => float(f.sqrt()),
        "floor" => float(f.floor()),
        "ceil" => float(f.ceil()),
        "round" => float(f.round()),
        "trunc" => float(f.trunc()),
        "fract" => float(f.fract()),
        "signum" => float(f.signum()),
        "sin" => float(f.sin()),
        "cos" => float(f.cos()),
        "tan" => float(f.tan()),
        "asin" => float(f.asin()),
        "acos" => float(f.acos()),
        "atan" => float(f.atan()),
        "atan2" => float(f.atan2(x(0))),
        "exp" => float(f.exp()),
        "exp2" => float(f.exp2()),
        "recip" => float(f.recip()),
        "to_float" => float(f),
        "ln" => float(f.ln()),
        "log10" => float(f.log10()),
        "log2" => float(f.log2()),
        "hypot" => float(f.hypot(x(0))),
        "to_radians" => float(f.to_radians()),
        "to_degrees" => float(f.to_degrees()),
        "rem_euclid" => float(f.rem_euclid(x(0))),
        "is_finite" => boolean(f.is_finite()),
        "is_nan" => boolean(f.is_nan()),
        "is_infinite" => boolean(f.is_infinite()),
        _ => return None,
    })
}

/// Snapshot of a list kept alive while closures run.
struct Snap {
    xs: Vec<V>,
    _root: Root,
}
fn snap(v: V) -> Snap {
    let xs = want_items(v).clone();
    Snap {
        _root: Root::new(list(xs.clone())),
        xs,
    }
}

struct Out {
    v: V,
    _root: Root,
}
impl Out {
    fn new() -> Out {
        let v = list(Vec::new());
        Out {
            v,
            _root: Root::new(v),
        }
    }
    fn push(&self, x: V) {
        want_items(self.v).push(x);
    }
    fn done(self) -> V {
        self.v
    }
}

/// FNV-1a over the little-endian bytes of every scalar field, as the other backends do.
fn record_hash(v: V, seed: u32) -> u32 {
    if is_ptr(v) {
        if let Obj::Record(_, fields) = obj(v) {
            return fields.iter().fold(seed, |h, f| record_hash(*f, h));
        }
    }
    let lane = match v {
        TRUE => 1,
        FALSE => 0,
        _ => want_int(v),
    };
    lane.to_le_bytes()
        .iter()
        .fold(seed, |h, b| (h ^ u32::from(*b)).wrapping_mul(16_777_619))
}

fn list_method(v: V, name: &str, args: &[V]) -> Option<V> {
    let xs = want_items(v);
    let f = || a(args, 0);
    Some(match name {
        // A list of pairs is also a small map, as in the other backends.
        "map_put" | "map_has" | "map_get_or" => {
            let found = xs.iter().position(|row| equal(want_items(*row)[0], f()));
            match (name, found) {
                ("map_has", _) => boolean(found.is_some()),
                ("map_get_or", Some(i)) => want_items(xs[i])[1],
                ("map_get_or", None) => a(args, 1),
                (_, Some(i)) => {
                    want_items(xs[i])[1] = a(args, 1);
                    boolean(true)
                }
                _ => {
                    xs.push(alloc(Obj::Tuple(vec![f(), a(args, 1)])));
                    boolean(true)
                }
            }
        }
        "len" | "count" => int(xs.len() as i64),
        "is_empty" => boolean(xs.is_empty()),
        "push" | "push_back" => {
            xs.push(f());
            NULL
        }
        "push_front" => {
            xs.insert(0, f());
            NULL
        }
        "pop" | "pop_back" => opt(xs.pop()),
        "pop_front" | "next" => {
            if xs.is_empty() {
                NULL
            } else {
                xs.remove(0)
            }
        }
        "insert" => {
            xs.insert(want_usize(f()), a(args, 1));
            NULL
        }
        "remove" => xs.remove(want_usize(f())),
        "swap_remove" => xs.swap_remove(want_usize(f())),
        "swap" => {
            xs.swap(want_usize(f()), want_usize(a(args, 1)));
            NULL
        }
        "clear" => {
            xs.clear();
            NULL
        }
        "truncate" => {
            xs.truncate(want_usize(f()));
            NULL
        }
        "resize" => {
            let before = xs.capacity();
            xs.resize(want_usize(f()), a(args, 1));
            heap::vec_capacity_growth(before, xs);
            NULL
        }
        "extend" | "extend_from_slice" | "append" => {
            let more = iterate(f());
            let before = xs.capacity();
            xs.extend(more);
            heap::vec_capacity_growth(before, xs);
            NULL
        }
        "first" | "front" => opt(xs.first().copied()),
        "last" | "back" => opt(xs.last().copied()),
        "get" => {
            let i = want_int(f());
            if i < 0 {
                NULL
            } else {
                opt(xs.get(i as usize).copied())
            }
        }
        "nth" => opt(xs.get(want_usize(f())).copied()),
        "contains" => boolean(xs.iter().any(|x| equal(*x, f()))),
        "index_of" => opt(xs
            .iter()
            .position(|x| equal(*x, f()))
            .map(|i| int(i as i64))),
        "reverse" => {
            xs.reverse();
            NULL
        }
        "sort" | "sort_unstable" => {
            xs.sort_by(|p, q| compare(*p, *q));
            NULL
        }
        "sort_by" | "sort_unstable_by" => {
            let s = snap(v);
            let mut ys = s.xs.clone();
            let g = f();
            ys.sort_by(|p, q| want_int(call(g, &[*p, *q])).cmp(&0));
            *want_items(v) = ys;
            NULL
        }
        "sort_by_key" | "sort_by_cached_key" => {
            let s = snap(v);
            let keys = Out::new();
            for x in &s.xs {
                keys.push(call(f(), &[*x]));
            }
            let mut pairs: Vec<(V, V)> = want_items(keys.v)
                .iter()
                .copied()
                .zip(s.xs.iter().copied())
                .collect();
            pairs.sort_by(|p, q| compare(p.0, q.0));
            *want_items(v) = pairs.into_iter().map(|p| p.1).collect();
            NULL
        }
        "dedup" => {
            xs.dedup_by(|p, q| equal(*p, *q));
            NULL
        }
        "retain" => {
            let s = snap(v);
            let kept: Vec<V> =
                s.xs.iter()
                    .copied()
                    .filter(|x| truth(call(f(), &[*x])))
                    .collect();
            *want_items(v) = kept;
            NULL
        }
        "join" => string(
            xs.iter()
                .map(|x| show(*x))
                .collect::<Vec<_>>()
                .join(want_str(f())),
        ),
        "concat" => {
            if xs.iter().all(|x| as_str(*x).is_some()) {
                string(xs.iter().map(|x| want_str(*x)).collect::<String>())
            } else {
                list(xs.iter().flat_map(|x| want_items(*x).clone()).collect())
            }
        }
        "slice" => {
            let (lo, hi) = span(args, xs.len());
            list(xs[lo..hi].to_vec())
        }
        "sorted" => {
            let mut ys = xs.clone();
            ys.sort_by(|p, q| compare(*p, *q));
            list(ys)
        }
        "windows" => list(
            xs.windows(want_usize(f()).max(1))
                .map(|w| list(w.to_vec()))
                .collect(),
        ),
        "chunks" | "chunks_exact" => list(
            xs.chunks(want_usize(f()).max(1))
                .map(|w| list(w.to_vec()))
                .collect(),
        ),
        "iter" | "iter_mut" | "collect" | "as_slice" => v,
        "to_vec" | "into_iter" => list(xs.clone()),
        "enumerate" => list(
            xs.iter()
                .enumerate()
                .map(|(i, x)| tuple(vec![int(i as i64), *x]))
                .collect(),
        ),
        "zip" => {
            let ys = iterate(f());
            list(
                want_items(v)
                    .iter()
                    .zip(ys)
                    .map(|(p, q)| tuple(vec![*p, q]))
                    .collect(),
            )
        }
        "chain" => {
            let mut out = xs.clone();
            out.extend(iterate(f()));
            list(out)
        }
        "rev" | "reversed" => list(xs.iter().rev().copied().collect()),
        "step_by" => list(xs.iter().step_by(want_usize(f()).max(1)).copied().collect()),
        "map" => {
            let s = snap(v);
            let o = Out::new();
            for x in &s.xs {
                o.push(call(f(), &[*x]));
            }
            o.done()
        }
        "filter" => {
            let s = snap(v);
            let o = Out::new();
            for x in &s.xs {
                if truth(call(f(), &[*x])) {
                    o.push(*x);
                }
            }
            o.done()
        }
        "filter_map" => {
            let s = snap(v);
            let o = Out::new();
            for x in &s.xs {
                let y = call(f(), &[*x]);
                if y != NULL {
                    o.push(y);
                }
            }
            o.done()
        }
        "flat_map" => {
            let s = snap(v);
            let o = Out::new();
            for x in &s.xs {
                let y = call(f(), &[*x]);
                if y != NULL {
                    want_items(o.v).extend(iterate(y));
                }
            }
            o.done()
        }
        "flatten" => list(
            xs.iter()
                .filter(|x| **x != NULL)
                .flat_map(|x| if is_list(*x) { iterate(*x) } else { vec![*x] })
                .collect(),
        ),
        "find" => {
            let s = snap(v);
            opt(s.xs.iter().copied().find(|x| truth(call(f(), &[*x]))))
        }
        "find_map" => {
            let s = snap(v);
            s.xs.iter()
                .map(|x| call(f(), &[*x]))
                .find(|y| *y != NULL)
                .unwrap_or(NULL)
        }
        "position" => {
            let s = snap(v);
            opt(s
                .xs
                .iter()
                .position(|x| truth(call(f(), &[*x])))
                .map(|i| int(i as i64)))
        }
        "rposition" => {
            let s = snap(v);
            opt(s
                .xs
                .iter()
                .rposition(|x| truth(call(f(), &[*x])))
                .map(|i| int(i as i64)))
        }
        "any" => {
            let s = snap(v);
            boolean(s.xs.iter().any(|x| truth(call(f(), &[*x]))))
        }
        "all" => {
            let s = snap(v);
            boolean(s.xs.iter().all(|x| truth(call(f(), &[*x]))))
        }
        "fold" | "reduce" => {
            let s = snap(v);
            let acc = alloc(Obj::Cell(f()));
            let _k = Root::new(acc);
            for x in &s.xs {
                let cur = match obj(acc) {
                    Obj::Cell(c) => *c,
                    _ => NULL,
                };
                let n = call(a(args, 1), &[cur, *x]);
                if let Obj::Cell(c) = obj(acc) {
                    *c = n;
                }
            }
            match obj(acc) {
                Obj::Cell(c) => *c,
                _ => NULL,
            }
        }
        "for_each" => {
            let s = snap(v);
            for x in &s.xs {
                call(f(), &[*x]);
            }
            NULL
        }
        "take" => list(xs.iter().take(want_usize(f())).copied().collect()),
        "skip" => list(xs.iter().skip(want_usize(f())).copied().collect()),
        "take_while" => {
            let s = snap(v);
            list(
                s.xs.iter()
                    .copied()
                    .take_while(|x| truth(call(f(), &[*x])))
                    .collect(),
            )
        }
        "skip_while" => {
            let s = snap(v);
            list(
                s.xs.iter()
                    .copied()
                    .skip_while(|x| truth(call(f(), &[*x])))
                    .collect(),
            )
        }
        "sum" => {
            if xs.iter().any(|x| is_float(*x)) {
                float(xs.iter().map(|x| want_float(*x)).sum())
            } else {
                int(xs.iter().map(|x| want_int(*x)).sum())
            }
        }
        "product" => {
            if xs.iter().any(|x| is_float(*x)) {
                float(xs.iter().map(|x| want_float(*x)).product())
            } else {
                int(xs.iter().map(|x| want_int(*x)).product())
            }
        }
        "min" => opt(xs.iter().copied().min_by(|p, q| compare(*p, *q))),
        "max" => opt(xs.iter().copied().max_by(|p, q| compare(*p, *q))),
        "min_by_key" | "max_by_key" => {
            let s = snap(v);
            let keys = Out::new();
            for x in &s.xs {
                keys.push(call(f(), &[*x]));
            }
            let ks = want_items(keys.v);
            let mut best: Option<usize> = None;
            for i in 0..ks.len() {
                match best {
                    None => best = Some(i),
                    Some(b) => {
                        let o = compare(ks[i], ks[b]);
                        if (name == "min_by_key" && o.is_lt())
                            || (name == "max_by_key" && o.is_ge())
                        {
                            best = Some(i);
                        }
                    }
                }
            }
            opt(best.map(|b| s.xs[b]))
        }
        "drain" => {
            let (lo, hi) = match args.first().filter(|x| is_ptr(**x)).map(|x| obj(*x)) {
                Some(Obj::Range(lo, hi)) => span(&[int(*lo), int(*hi)], xs.len()),
                _ => span(args, xs.len()),
            };
            list(xs.drain(lo..hi).collect())
        }
        "split_off" => list(xs.split_off(want_usize(f()))),
        "partition" => {
            let s = snap(v);
            let (y, n) = (Out::new(), Out::new());
            for x in &s.xs {
                if truth(call(f(), &[*x])) {
                    y.push(*x)
                } else {
                    n.push(*x)
                }
            }
            tuple(vec![y.v, n.v])
        }
        "starts_with" => {
            let p = want_items(f());
            boolean(xs.len() >= p.len() && p.iter().zip(xs.iter()).all(|(a, b)| equal(*a, *b)))
        }
        "ends_with" => {
            let p = want_items(f());
            boolean(
                xs.len() >= p.len()
                    && p.iter()
                        .zip(&xs[xs.len() - p.len()..])
                        .all(|(a, b)| equal(*a, *b)),
            )
        }
        "binary_search" => match xs.binary_search_by(|p| compare(*p, f())) {
            Ok(i) => int(i as i64),
            Err(i) => err(int(i as i64)),
        },
        "rotate_left" => {
            xs.rotate_left(want_usize(f()));
            NULL
        }
        "fill" => {
            xs.fill(f());
            NULL
        }
        _ => return None,
    })
}

fn map_method(v: V, name: &str, args: &[V]) -> Option<V> {
    let m = map_of(v).unwrap();
    let k = || a(args, 0);
    Some(match name {
        "insert" => opt(m.insert(k(), a(args, 1))),
        "get" => opt(m.get(k())),
        "get_or" => m.get(k()).unwrap_or(a(args, 1)),
        "contains_key" | "has" | "contains" => boolean(m.get(k()).is_some()),
        "remove" => opt(m.remove(k())),
        "keys" => list(m.entries.iter().map(|e| e.0).collect()),
        "values" => list(m.entries.iter().map(|e| e.1).collect()),
        "entries" | "iter" | "into_iter" => list(iterate(v)),
        "len" => int(m.entries.len() as i64),
        "is_empty" => boolean(m.entries.is_empty()),
        "clear" => {
            m.clear();
            NULL
        }
        "retain" => {
            let es = m.entries.clone();
            let keep: Vec<bool> = es
                .iter()
                .map(|(p, q)| truth(call(k(), &[*p, *q])))
                .collect();
            map_of(v).unwrap().retain(&keep);
            NULL
        }
        "extend" => {
            let more = map_of(k()).map(|o| o.entries.clone()).unwrap_or_default();
            for (p, q) in more {
                map_of(v).unwrap().insert(p, q);
            }
            NULL
        }
        "entry_or" => match m.get(k()) {
            Some(x) => x,
            None => {
                m.insert(k(), a(args, 1));
                a(args, 1)
            }
        },
        _ => return None,
    })
}

fn set_method(v: V, name: &str, args: &[V]) -> Option<V> {
    let m = map_of(v).unwrap();
    let k = || a(args, 0);
    Some(match name {
        "insert" => boolean(m.insert(k(), TRUE).is_none()),
        "contains" => boolean(m.get(k()).is_some()),
        "remove" => boolean(m.remove(k()).is_some()),
        "len" => int(m.entries.len() as i64),
        "is_empty" => boolean(m.entries.is_empty()),
        "clear" => {
            m.clear();
            NULL
        }
        "to_vec" | "iter" | "into_iter" => list(iterate(v)),
        "extend" => {
            for x in iterate(k()) {
                map_of(v).unwrap().insert(x, TRUE);
            }
            NULL
        }
        "retain" => {
            let es = m.entries.clone();
            let keep: Vec<bool> = es.iter().map(|(p, _)| truth(call(k(), &[*p]))).collect();
            map_of(v).unwrap().retain(&keep);
            NULL
        }
        _ => return None,
    })
}

pub fn bytes_of<'a>(v: V) -> &'a mut Vec<u8> {
    if is_ptr(v) {
        if let Obj::Bytes(b) = obj(v) {
            return b;
        }
    }
    fail(format!("expected bytes, got {}", kind(v)))
}

fn bytes_method(v: V, name: &str, args: &[V]) -> Option<V> {
    let b = bytes_of(v);
    let off = || want_usize(a(args, 0));
    macro_rules! rd {
        ($t:ty) => {{
            let o = off();
            let n = std::mem::size_of::<$t>();
            <$t>::from_le_bytes(b[o..o + n].try_into().unwrap())
        }};
    }
    macro_rules! wr {
        ($t:ty, $x:expr) => {{
            let o = off();
            let n = std::mem::size_of::<$t>();
            b[o..o + n].copy_from_slice(&($x as $t).to_le_bytes());
            NULL
        }};
    }
    let w = || want_int(a(args, 1));
    Some(match name {
        "len" => int(b.len() as i64),
        "is_empty" => boolean(b.is_empty()),
        "get" => opt(b.get(off()).map(|x| int(*x as i64))),
        "set" => {
            b[off()] = w() as u8;
            NULL
        }
        "push" => {
            let before = b.capacity();
            b.push(want_int(a(args, 0)) as u8);
            heap::vec_capacity_growth(before, b);
            NULL
        }
        "extend" => {
            let x = a(args, 0);
            let more = if let Some(s) = as_str(x) {
                s.as_bytes().to_vec()
            } else if let Some(xs) = items(x) {
                xs.iter().map(|y| want_int(*y) as u8).collect()
            } else {
                bytes_of(x).clone()
            };
            let before = b.capacity();
            b.extend(more);
            heap::vec_capacity_growth(before, b);
            NULL
        }
        "slice" => {
            let hi = args.get(1).map_or(b.len(), |x| want_usize(*x));
            alloc(Obj::Bytes(b[off()..hi].to_vec()))
        }
        "to_str" => string(String::from_utf8_lossy(b).into_owned()),
        "to_vec" | "iter" => list(b.iter().map(|x| int(*x as i64)).collect()),
        "hex" => string(b.iter().map(|x| format!("{x:02x}")).collect::<String>()),
        "clear" => {
            b.clear();
            NULL
        }
        "truncate" => {
            b.truncate(off());
            NULL
        }
        "resize" => {
            let before = b.capacity();
            b.resize(off(), args.get(1).map_or(0, |x| want_int(*x) as u8));
            heap::vec_capacity_growth(before, b);
            NULL
        }
        "ptr" => int(b.as_mut_ptr() as i64),
        "read_u8" => int(b[off()] as i64),
        "read_u16" => int(rd!(u16) as i64),
        "read_i16" => int(rd!(i16) as i64),
        "read_u32" => int(rd!(u32) as i64),
        "read_i32" => int(rd!(i32) as i64),
        "read_i64" | "read_u64" => int(rd!(i64)),
        "read_f32" => float(rd!(f32) as f64),
        "read_f64" => float(rd!(f64)),
        "write_u8" => wr!(u8, w()),
        "write_u16" => wr!(u16, w()),
        "write_i16" => wr!(i16, w()),
        "write_u32" => wr!(u32, w()),
        "write_i32" => wr!(i32, w()),
        "write_i64" | "write_u64" => wr!(i64, w()),
        "write_f32" => wr!(f32, want_float(a(args, 1))),
        "write_f64" => wr!(f64, want_float(a(args, 1))),
        _ => return None,
    })
}

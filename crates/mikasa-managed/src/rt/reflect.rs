//! `@reflect`: a copy of a value's named fields, listed alphabetically as the other backends do.
use super::{
    as_int, as_str, boolean, int, is_float, is_ptr, kind, list, native, obj, rt, string, want_int,
    want_str, Native, Obj, FALSE, NULL, TRUE, V,
};

struct Reflected {
    name: String,
    fields: Vec<(String, V)>,
}

fn type_of(v: V) -> String {
    if v == TRUE || v == FALSE {
        "bool".into()
    } else if as_str(v).is_some() {
        "str".into()
    } else if as_int(v).is_some() {
        "int".into()
    } else if is_float(v) {
        "float".into()
    } else {
        kind(v)
    }
}

pub fn of(v: V) -> V {
    let mut fields = Vec::new();
    let mut name = type_of(v);
    if is_ptr(v) {
        if let Obj::Record(class, values) = obj(v) {
            let info = &rt().meta.classes[*class as usize];
            name = info.name.clone();
            fields = info.fields.iter().cloned().zip(values.clone()).collect();
        }
    }
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    native(Reflected { name, fields })
}

impl Reflected {
    fn get(&self, name: &str) -> Option<V> {
        self.fields.iter().find(|f| f.0 == name).map(|f| f.1)
    }
}

impl Native for Reflected {
    fn kind(&self) -> &'static str {
        "Reflected"
    }

    fn call(&mut self, method: &str, args: &[V]) -> Option<V> {
        let named = || self.get(want_str(args[0]));
        // The value under `args[0]` when it has the asked type, the fallback otherwise.
        let typed = |wanted: &str| named().filter(|v| type_of(*v) == wanted).unwrap_or(args[1]);
        Some(match method {
            "type_name" => string(self.name.clone()),
            "len" => int(self.fields.len() as i64),
            "is_empty" => boolean(self.fields.is_empty()),
            "has" => boolean(named().is_some()),
            "get" => named().unwrap_or(NULL),
            "field_name" => {
                let at = usize::try_from(want_int(args[0])).ok();
                string(
                    at.and_then(|i| self.fields.get(i))
                        .map_or_else(String::new, |f| f.0.clone()),
                )
            }
            "field_type" => string(named().map_or_else(String::new, type_of)),
            "get_int" => typed("int"),
            "get_float" => typed("float"),
            "get_bool" => typed("bool"),
            "get_str" => typed("str"),
            "keys" => list(self.fields.iter().map(|f| string(f.0.clone())).collect()),
            "values" => list(self.fields.iter().map(|f| f.1).collect()),
            _ => return None,
        })
    }

    fn roots(&self, out: &mut Vec<V>) {
        out.extend(self.fields.iter().map(|f| f.1));
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

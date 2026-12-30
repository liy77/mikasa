use crate::native_contract::source_forms::{walk_expr_mut, walk_stmt_mut};
use crate::native_sync as sync;
use mikasa_syntax::{
    expr::{Expr, ExprKind as E, Type},
    program::{parse_program, Item, Program},
};

struct Calls {
    aliases: std::collections::HashMap<String, String>,
    helpers: String,
    branches: String,
    count: usize,
}
impl Calls {
    fn rewrite(&mut self, expr: &mut Expr) -> Result<(), String> {
        if let E::Call { callee, .. } = &mut expr.kind {
            if let E::Ident(name) = &mut callee.kind {
                let worker = sync::spawn_worker(name)
                    .map(|w| (w, true))
                    .or_else(|| sync::spawn_noarg(name).map(|w| (w, false)));
                if let Some((worker, with_input)) = worker {
                    let worker = self.aliases.get(worker).map_or(worker, String::as_str);
                    if worker == "main" || !worker.chars().all(|c| c.is_alphanumeric() || c == '_')
                    {
                        return Err("invalid worker name".into());
                    }
                    self.count += 1;
                    let id = self.count;
                    let local = format!("__mikasa_start_{id}");
                    let (param, input, value) = if with_input {
                        ("arg:int", "arg", "native_service(1639,0,0,0,0)")
                    } else {
                        ("", "0", "")
                    };
                    self.helpers.push_str(&format!("func int {local}({param}) {{ return native_service(1636,{id},{input},0,0) }}\n"));
                    self.branches.push_str(&format!(
                        "if task_index == {id} {{ return {worker}({value}) }}\n"
                    ));
                    *name = local;
                } else if let Some(alias) = self.aliases.get(name) {
                    name.clone_from(alias);
                }
            }
        }
        walk_expr_mut(expr, &mut |inner| self.rewrite(inner))
    }
}

pub(super) fn link(p: &mut Program, source: &mut String) -> Result<(), String> {
    let owns=p.items.iter().any(|item|matches!(item,Item::Import{path,kind:mikasa_syntax::program::ImportKind::Items(names),..} if path=="sync" && names.iter().any(|n|n=="Arc"||n.ends_with("_guard"))));
    if !crate::native_contract::link_sync(p, false)? {
        return Ok(());
    }
    if owns {
        crate::native_contract::resource_drop::lower(p)?;
    }
    let mut aliases = std::collections::HashMap::new();
    for name in [
        "sync_tid",
        "sync_fail",
        "sync_load",
        "sync_store",
        "sync_cas",
        "sync_wait",
        "yield_now",
        "join",
        "sync_text_load",
        "sync_text_store",
        "sync_vec_int_store",
        "sync_vec_bool_store",
        "sync_vec_len",
        "sync_vec_int_get",
        "sync_vec_bool_get",
        "sync_vec_drop",
    ] {
        aliases.insert(
            sync::raw_name(name).unwrap().to_owned(),
            format!("__mikasa_{name}"),
        );
    }
    for (i, item) in p.items.iter_mut().enumerate() {
        if let Item::Function { name, .. } = item {
            if name.starts_with("<native sync ") {
                let alias = format!("__mikasa_lib_{i}");
                aliases.insert(std::mem::replace(name, alias.clone()), alias);
            } else if name.starts_with("__mikasa_") {
                return Err("sync: reserved helper name".into());
            }
        }
    }
    source.push_str(include_str!("../sync_host.mika"));
    if owns {
        source.push_str(include_str!("../sync_values.mika"));
    }
    let mut calls = Calls {
        aliases,
        helpers: String::new(),
        branches: String::new(),
        count: 0,
    };
    for item in &mut p.items {
        match item {
            Item::Function { body, .. } => {
                for stmt in &mut body.stmts {
                    walk_stmt_mut(stmt, &mut |e| calls.rewrite(e))?;
                }
                if let Some(tail) = &mut body.tail {
                    calls.rewrite(tail)?;
                }
            }
            Item::Stmt(stmt) => walk_stmt_mut(stmt, &mut |e| calls.rewrite(e))?,
            _ => {}
        }
    }
    source.push_str(&calls.helpers);
    if calls.branches.is_empty() {
        return Ok(());
    }
    source.push_str(&format!(
        "func int __mikasa_dispatch(task_index:int) {{\n{}__mikasa_sync_fail()\nreturn 0\n}}\n",
        calls.branches
    ));
    let Some(Item::Function {
        body, return_type, ..
    }) = p
        .items
        .iter_mut()
        .find(|i| matches!(i,Item::Function{name,..} if name=="main"))
    else {
        return Err("sync workers require a main function".into());
    };
    let ret = if matches!(return_type, Some(Type::Int)) {
        "return 0"
    } else {
        "return"
    };
    let mut wrapper=parse_program(&format!("func main() {{ if native_service(1638,0,0,0,0) != 0 {{\n_worker_result = __mikasa_dispatch(native_service(1638,0,0,0,0))\n_delivered = native_service(1649,_worker_result,0,0,0)\n{ret}\n}}\n}}"));
    let Some(Item::Function {
        body: mut prefix, ..
    }) = wrapper.items.pop()
    else {
        return Err("invalid sync worker wrapper".into());
    };
    if let Some(tail) = prefix.tail.take() {
        prefix.stmts.push(mikasa_syntax::expr::Stmt::Expr(*tail));
    }
    body.stmts.splice(0..0, prefix.stmts);
    Ok(())
}

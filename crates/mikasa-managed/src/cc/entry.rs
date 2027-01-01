//! Windows x64 entry points. R15 holds Context for the lifetime of the call.
use super::*;

fn invoke_zero(asm: &mut Asm, target: L) {
    asm.imm(RCX, NULL);
    asm.imm(RDX, 0);
    asm.imm(R8, 0);
    asm.call(target);
}

pub(super) fn emit(c: &mut Compiler, root: usize, start: L, tests: bool) -> Res<()> {
    c.asm.bind(start);
    // 32 bytes of caller home space plus 8 for 16-byte call alignment.
    c.asm.enter();
    c.asm.sub_imm(RSP, 40);
    if tests {
        let mut cases = Vec::new();
        for item in &c.modules[root].items {
            let Item::Test {
                name, seed, body, ..
            } = item
            else {
                continue;
            };
            if seed.is_some() {
                return Err(format!(
                    "seeded managed test requires a case generator: {name}"
                ));
            }
            let label = c.asm.label();
            c.funcs.push(Func {
                name: format!("test {name}"),
                module: root,
                params: vec![],
                ret: Ty::Unit,
                body: body.clone(),
                owner: None,
                method: false,
                ctor: false,
                label,
            });
            cases.push((name.clone(), label));
        }
        if cases.is_empty() {
            return Err("no tests in the entry module".into());
        }
        for (name, label) in cases {
            let id = c.const_id(Const::Str(name));
            let offset = i32::try_from(u64::from(id) * 8).map_err(|_| "constant pool too large")?;
            c.asm.load(RDX, R(15), 16); // Context.consts
            c.asm.load(RDX, RDX, offset);
            c.asm.imm(RCX, op::TEST_BEGIN);
            c.asm.call_mem(R(15), 0);
            invoke_zero(&mut c.asm, label);
            c.asm.imm(RCX, op::TEST_END);
            c.asm.call_mem(R(15), 0);
        }
        c.asm.imm(RAX, small(0).unwrap());
    } else {
        let Some(&Sym::Func(id)) = c.modules[root].scope.get("main") else {
            return Err("managed entry module needs a main function".into());
        };
        let f = &c.funcs[id];
        if f.module != root || !f.params.is_empty() {
            return Err("expected a local main with no parameters".into());
        }
        invoke_zero(&mut c.asm, f.label);
    }
    c.asm.add_imm(RSP, 40);
    c.asm.ret();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(source: &str) -> Compiler {
        let p = mikasa_syntax::program::parse_managed_program(source);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let mut c = Compiler::new();
        c.modules.push(Module {
            path: "entry.mika".into(),
            source: source.into(),
            items: p.items,
            defaults: std::collections::HashSet::new(),
            scope: HashMap::new(),
            kernels: std::collections::HashSet::new(),
        });
        c.declare(&HashMap::new()).unwrap();
        c
    }

    #[test]
    fn reject_missing_entry_and_empty_test_suite() {
        for tests in [false, true] {
            let mut c = module("func void helper() {}");
            let start = c.asm.label();
            assert!(emit(&mut c, 0, start, tests).is_err());
        }
    }

    #[test]
    fn main_returns_callee_status() {
        let mut c = module("func int main() { return 37 }");
        let start = c.asm.label();
        emit(&mut c, 0, start, false).unwrap();
        c.asm.bind(c.funcs[0].label);
        c.asm.imm(RAX, small(37).unwrap());
        c.asm.ret();
        let bytes = c.asm.finish();
        assert_eq!(&bytes[..7], &[0x48, 0x81, 0xec, 40, 0, 0, 0]);
        #[cfg(all(windows, target_arch = "x86_64"))]
        run_child("main_returns_callee_status", bytes, c.meta, 37);
    }

    // A managed runtime owns process-global state. Give each image a fresh process.
    #[cfg(all(windows, target_arch = "x86_64"))]
    fn run_child(test: &str, bytes: Vec<u8>, meta: Meta, status: i32) {
        if std::env::var_os("MIKASA_ENTRY_CHILD").is_some() {
            assert_eq!(crate::rt::run(&bytes, meta), status);
            return;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(format!("cc::entry::tests::{test}"))
            .args(["--exact", "--nocapture"])
            .env("MIKASA_ENTRY_CHILD", "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 passed"),
            "{log} {:?}",
            output.status
        );
        if status == 0 {
            assert!(
                log.replace("\r", "")
                    .contains("ok  one\nok  two\n2 tests passed"),
                "{log}"
            );
        }
    }

    #[test]
    fn tests_are_registered_in_source_order() {
        let mut c = module("test \"one\" {}\ntest \"two\" {}");
        let start = c.asm.label();
        emit(&mut c, 0, start, true).unwrap();
        assert_eq!(c.funcs.len(), 2);
        for (i, name) in ["one", "two"].into_iter().enumerate() {
            assert!(matches!(&c.meta.consts[i], Const::Str(s) if s == name));
            assert_eq!(c.funcs[i].name, format!("test {name}"));
            c.asm.bind(c.funcs[i].label);
            c.asm.ret();
        }
        let bytes = c.asm.finish();
        assert_eq!(
            bytes
                .windows(3)
                .filter(|w| *w == [0x41, 0xff, 0x97])
                .count(),
            4
        );
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            c.meta.tests = true;
            run_child("tests_are_registered_in_source_order", bytes, c.meta, 0);
        }
    }
}

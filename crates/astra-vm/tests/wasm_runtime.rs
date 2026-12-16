//! Exercise actual Wasmi calls through the public Astra bridge.
use astra_vm::wasm::{WasmArg, WasmRet, WasmRuntime};

fn runtime(source: &str) -> WasmRuntime {
    WasmRuntime::from_wasm(&wat::parse_str(source).unwrap()).unwrap()
}

#[test]
fn repeated_exports_are_isolated_between_instances() {
    let module = r#"(module
        (global $counter (mut i64) (i64.const 0))
        (func (export "bump") (param i64) (result i64)
            global.get $counter local.get 0 i64.add global.set $counter
            global.get $counter)
        (func (export "value") (result i64) global.get $counter)
        (memory (export "memory") 1))"#;
    let mut a = runtime(module);
    let mut b = runtime(module);
    for i in 1..=4 {
        assert_eq!(
            a.call("bump", &[WasmArg::Int(2)]).unwrap(),
            WasmRet::Int(i * 2)
        );
        assert_eq!(b.call_i64("bump", &[3]).unwrap(), i * 3);
        assert_eq!(a.call_i64("value", &[]).unwrap(), i * 2);
        assert!(a.exports("bump") && !a.exports("memory"));
    }
    let (ptr, len) = a.write_bytes(b"a").unwrap();
    assert_eq!(a.read_bytes(ptr, len).unwrap(), b"a");
    assert_eq!(b.read_bytes(ptr, len).unwrap(), b"\0");
    assert_eq!(b.call_i64("value", &[]).unwrap(), 12);
}

#[test]
fn typed_and_dynamic_calls_recover_from_traps_and_type_errors() {
    let mut vm = runtime(
        r#"(module
        (func (export "div") (param i64 i64) (result i64)
            local.get 0 local.get 1 i64.div_s)
        (func (export "mix") (param i32 f64) (result f64)
            local.get 0 f64.convert_i32_s local.get 1 f64.add)
        (func (export "i32_arg") (param i32) (result i32) local.get 0)
        (func (export "multi") (result i64 f64) i64.const 22 f64.const 12)
        (func (export "nothing"))
    )"#,
    );
    assert_eq!(vm.call_i64("div", &[42, 2]).unwrap(), 21);
    assert!(vm.call_i64("div", &[42, 0]).unwrap_err().contains("failed"));
    assert!(vm
        .call("div", &[WasmArg::Int(1)])
        .unwrap_err()
        .contains("expects 2"));
    assert!(vm
        .call("mix", &[WasmArg::Int(4), WasmArg::Bool(false)])
        .unwrap_err()
        .contains("cannot pass"));
    assert!(
        vm.call_i64("i32_arg", &[1]).is_err(),
        "raw i64 API must not coerce"
    );
    assert!(vm.call_i64("missing", &[]).is_err());
    assert_eq!(
        vm.call("mix", &[WasmArg::Int(2), WasmArg::Float(0.5)])
            .unwrap(),
        WasmRet::Float(2.5)
    );
    assert_eq!(vm.call("multi", &[]).unwrap(), WasmRet::Int(22));
    assert_eq!(vm.call("nothing", &[]).unwrap(), WasmRet::Unit);
    assert_eq!(
        vm.call("i32_arg", &[WasmArg::Bool(true)]).unwrap(),
        WasmRet::Int(1)
    );
    assert_eq!(vm.call_i64("div", &[42, 6]).unwrap(), 7);
}

#[test]
fn cached_memory_handle_survives_guest_growth_and_checks_ranges() {
    let mut vm = runtime(
        r#"(module
        (memory (export "memory") 1 3)
        (func (export "__astra_alloc") (param i32) (result i32)
            i32.const 1 memory.grow i32.const 65536 i32.mul)
        (func (export "first") (param i32 i32) (result i32) local.get 0 i32.load8_u)
        (func (export "number") (result i64) i64.const 42)
    )"#,
    );
    let arg = [WasmArg::Str("abc".into())];
    assert_eq!(vm.call("first", &arg).unwrap(), WasmRet::Int(97));
    assert_eq!(vm.call("first", &arg).unwrap(), WasmRet::Int(97));
    assert!(vm
        .call("first", &arg)
        .unwrap_err()
        .contains("allocation failed"));
    assert_eq!(vm.call_i64("number", &[]).unwrap(), 42);
    assert!(vm.read_bytes(3 * 65_536, 1).is_err());
}

#[test]
fn rich_return_pointer_does_not_wrap_and_scratch_is_reusable() {
    let mut vm = runtime(
        r#"(module
        (memory (export "memory") 1)
        (global $kind (mut i32) (i32.const 0))
        (data (i32.const 64) "good")
        (func (export "__astra_reset") i32.const 0 global.set $kind)
        (func (export "__astra_ret_kind") (result i32) global.get $kind)
        (func (export "__astra_ret_ptr") (result i64) i64.const 4294967360)
        (func (export "__astra_ret_len") (result i32) i32.const 4)
        (func (export "bad") i32.const 1 global.set $kind)
        (func (export "number") (result i32) i32.const 41)
    )"#,
    );
    assert!(vm
        .call("bad", &[])
        .unwrap_err()
        .contains("pointer exceeds i32"));
    assert_eq!(vm.call("number", &[]).unwrap(), WasmRet::Int(41));
}

#[test]
fn large_marshaling_buffer_and_multi_result_fallback_handle_repeated_calls() {
    let param_types = " i64".repeat(24);
    let mut vm = runtime(&format!(
        r#"(module
        (func (export "many") (param {param_types}) (result i64 i32)
            local.get 23 i32.const 1)
        (func (export "sum") (param i64 i64) (result i64)
            local.get 0 local.get 1 i64.add)
    )"#
    ));
    for i in 0..32 {
        let args = (0..24).map(|n| WasmArg::Int(n + i)).collect::<Vec<_>>();
        assert_eq!(vm.call("many", &args).unwrap(), WasmRet::Int(23 + i));
        assert_eq!(vm.call_i64("sum", &[12, 30]).unwrap(), 42);
    }
}

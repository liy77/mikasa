//! Call-site auto-borrow: a value passed to `&str` / `&T` gets `&` inserted,
//! including associated functions on `class` / `impl` (`Type::name(arg)`)
//! and the explicit arguments of an instance method (`obj.name(arg)`).

use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(src: &str) -> String {
    let tokens = Tokenizer::new(src.to_string()).tokenize();
    mikasa_parser::parser::parse(tokens)
}

#[test]
fn free_function_borrows_string_arg() {
    let rust = transpile(
        "func void greet(name: &str) {\n\
             println!(\"{}\", name)\n\
         }\n\
         mut who = \"ada\".to_string()\n\
         greet(who)\n",
    );
    assert!(
        rust.contains("greet(&who)") || rust.contains("greet(& who)"),
        "missing borrow at greet call:\n{rust}"
    );
}

#[test]
fn class_static_method_borrows_owned_string() {
    let rust = transpile(
        "class Greeter {\n\
             static void hello(name: &str) {\n\
                 println!(\"{}\", name)\n\
             }\n\
         }\n\
         mut who = \"ada\".to_string()\n\
         Greeter::hello(who)\n",
    );
    assert!(
        rust.contains("Greeter::hello(&who)") || rust.contains("Greeter::hello(& who)"),
        "missing borrow at Type::method call:\n{rust}"
    );
}

#[test]
fn class_instance_method_borrows_arg_not_receiver() {
    let rust = transpile(
        "class Greeter {\n\
             n: i32\n\
             Greeter(n: i32) {\n\
                 self.n = n\n\
             }\n\
             void hello(name: &str) {\n\
                 println!(\"{}\", name)\n\
             }\n\
         }\n\
         mut g = Greeter { n: 1 }\n\
         mut who = \"ada\".to_string()\n\
         g.hello(who)\n",
    );
    assert!(
        rust.contains("g.hello(&who)") || rust.contains("g.hello(& who)"),
        "missing borrow on instance-method arg:\n{rust}"
    );
    assert!(
        !rust.contains("(&g).hello") && !rust.contains("&g.hello"),
        "receiver was borrowed:\n{rust}"
    );
}

#[test]
fn cstd_run_keeps_cfg_windows_branch() {
    let src = include_str!("../../../std/cstd.mika");
    let rust = transpile(src);
    assert!(
        rust.contains("cfg!(target_os = \"windows\")") || rust.contains("cfg ! ( target_os"),
        "cstd::run lost cfg!:\n{rust}"
    );
    assert!(
        !rust.contains("let target_os"),
        "cfg! inside cstd::run became a let:\n{rust}"
    );
    assert!(
        rust.contains("cmd") && rust.contains("\"/C\""),
        "windows cmd branch missing:\n{rust}"
    );
}

#[test]
fn cfg_macro_is_not_a_let_binding() {
    let rust = transpile(
        "func String run(cmd: &str) {\n\
             if cfg!(target_os = \"windows\") {\n\
                 return cmd.to_string()\n\
             }\n\
             return cmd.to_string()\n\
         }\n",
    );
    assert!(
        rust.contains("cfg!(target_os = \"windows\")") || rust.contains("cfg !"),
        "cfg! was rewritten:\n{rust}"
    );
    assert!(
        !rust.contains("let target_os"),
        "cfg! assignment became a let:\n{rust}"
    );
}

#[test]
fn method_body_auto_borrows_nested_calls() {
    let rust = transpile(
        "func void show(msg: &str) {\n\
             println!(\"{}\", msg)\n\
         }\n\
         class Greeter {\n\
             void hello(name: string) {\n\
                 show(name)\n\
             }\n\
         }\n",
    );
    assert!(
        rust.contains("show(&name)") || rust.contains("show(& name)"),
        "method body should auto-borrow nested call:\n{rust}"
    );
}

#[test]
fn field_access_gets_borrowed_for_refstr() {
    let rust = transpile(
        "func void show(msg: &str) {\n\
             println!(\"{}\", msg)\n\
         }\n\
         struct Person { name: string }\n\
         mut p = Person { name: \"ada\".into() }\n\
         show(p.name)\n",
    );
    assert!(
        rust.contains("show(&p.name)") || rust.contains("show(& p.name)"),
        "field place should be borrowed:\n{rust}"
    );
}

#[test]
fn as_str_is_not_double_borrowed() {
    let rust = transpile(
        "func void show(msg: &str) {\n\
             println!(\"{}\", msg)\n\
         }\n\
         mut who = \"ada\".to_string()\n\
         show(who.as_str())\n",
    );
    assert!(
        !rust.contains("show(&who.as_str()") && !rust.contains("show(& who.as_str"),
        "as_str() should not get an extra &:\n{rust}"
    );
    assert!(
        rust.contains("show(who.as_str())") || rust.contains("show(who . as_str ())"),
        "expected bare as_str call:\n{rust}"
    );
}

#[test]
fn already_refstr_param_is_not_double_borrowed() {
    let rust = transpile(
        "class Bag {\n\
             m: std::collections::HashMap<String, i32>\n\
             func i32 get(&self, key: &str) {\n\
                 return self.m.get(key).copied().unwrap_or(0)\n\
             }\n\
             func i32 strength(&self, action: &str) {\n\
                 return self.get(action)\n\
             }\n\
         }\n",
    );
    assert!(
        !rust.contains("get(&action)") && !rust.contains("get(& action)"),
        "action: &str must not become &&str at .get:\n{rust}"
    );
    assert!(
        !rust.contains(".get(&key)") && !rust.contains(".get(& key)"),
        "key: &str must not become &&str at HashMap::get:\n{rust}"
    );
}

#[test]
fn mut_ref_param_is_not_double_mut_borrowed() {
    let rust = transpile(
        "func void migrate(project: &mut i32) {\n\
             *project = 1\n\
         }\n\
         func void run(project: &mut i32) {\n\
             migrate(project)\n\
         }\n",
    );
    assert!(
        !rust.contains("migrate(&mut project)")
            && !rust.contains("migrate(& mut project)")
            && !rust.contains("migrate(&mut  project)"),
        "project: &mut T must not become &mut &mut T:\n{rust}"
    );
    assert!(
        rust.contains("migrate(project)"),
        "expected bare migrate(project):\n{rust}"
    );
}

#[test]
fn iterator_find_closure_is_not_borrowed_like_user_find() {
    let rust = transpile(
        "class Tree {\n\
             func Option<i32> find(&self, path: &str) {\n\
                 return None\n\
             }\n\
             func Option<i32> walk(&self, items: Vec<i32>) {\n\
                 return items.iter().find(|c| *c == 1).copied()\n\
             }\n\
         }\n",
    );
    assert!(
        !rust.contains("find(&|") && !rust.contains("find(& |"),
        "Iterator::find closure must not get a leading & from Tree::find:\n{rust}"
    );
}

#[test]
fn native_vector_and_scalar_parameters_borrow_local_owners_in_nested_calls() {
    let rust = transpile(
        "func int size(v: &Vec<int>) { return v.len() as int }\n\
         func void append(v: &mut Vec<int>) { v.push(2) }\n\
         func int read(x: &int) { return *x }\n\
         func main() {\n mut v: Vec<int> = [1]\n append(v)\n println(size(v))\n\
         x = 7\n println(read(x))\n }",
    );
    for call in ["append(&mut v)", "size(&v)", "read(&x)"] {
        assert!(rust.contains(call), "missing {call}: {rust}");
    }
}

#[test]
fn never_upgrade_shared_or_double_borrow_and_do_not_borrow_vector_temporaries() {
    let rust = transpile(
        "func void append(v: &mut Vec<int>) { v.push(2) }\n\
         func void bump(n: &mut int) { *n += 1 }\n\
         func void forward(v: &mut Vec<int>, n: &mut int) { append(v); bump(n) }\n\
         func main() {\n mut v: Vec<int> = [1]\n mut x = 2\n append(&v)\n bump(&x)\n append([2])\n }",
    );
    for call in ["append(v)", "bump(n)", "append(&v)", "bump(&x)"] {
        assert!(rust.contains(call), "missing {call}: {rust}");
    }
    assert!(!rust.contains("append(&mut vec!"), "{rust}");
}

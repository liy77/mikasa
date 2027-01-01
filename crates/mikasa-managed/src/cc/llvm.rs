//! LLVM IR for the instruction stream the code generator emits. Registers become local
//! variables that LLVM promotes, and every generated function becomes an IR function.

use super::asm::{Ins, JE, JG, JGE, JL, JLE, JNE, JO, R};
use std::fmt::Write;

const REGS: [&str; 16] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];

struct Body<'a> {
    kernels: &'a [usize],
    out: String,
    next: usize,
    open: bool,
    frame: i32,
}

impl Body<'_> {
    fn t(&mut self) -> String {
        self.next += 1;
        format!("%t{}", self.next)
    }
    fn line(&mut self, s: impl AsRef<str>) {
        if !self.open {
            self.next += 1;
            let _ = writeln!(self.out, "d{}:", self.next);
            self.open = true;
        }
        let _ = writeln!(self.out, "  {}", s.as_ref());
    }
    fn def(&mut self, s: impl AsRef<str>) -> String {
        let t = self.t();
        self.line(format!("{t} = {}", s.as_ref()));
        t
    }
    fn get(&mut self, r: R) -> String {
        self.def(format!("load i64, ptr %{}", REGS[r.0 as usize]))
    }
    fn set(&mut self, r: R, v: &str) {
        self.line(format!("store i64 {v}, ptr %{}", REGS[r.0 as usize]));
    }
    /// The address `base + off`. `rbp` is the end of the frame.
    fn addr(&mut self, base: R, off: i32) -> String {
        if base.0 == 5 {
            let at = self.frame + off;
            return self.def(format!("getelementptr i8, ptr %frame, i64 {at}"));
        }
        // r15 holds the runtime context.
        let p = if base.0 == 15 {
            self.def("load ptr, ptr @mikasa_ctx")
        } else {
            let v = self.get(base);
            self.def(format!("inttoptr i64 {v} to ptr"))
        };
        self.def(format!("getelementptr i8, ptr {p}, i64 {off}"))
    }
    fn flags(&mut self, a: &str, b: &str) {
        self.line(format!("store i64 {a}, ptr %fa"));
        self.line(format!("store i64 {b}, ptr %fb"));
    }
    fn condition(&mut self, cc: u8) -> String {
        if cc == JO {
            return self.def("load i1, ptr %of");
        }
        let a = self.def("load i64, ptr %fa");
        let b = self.def("load i64, ptr %fb");
        let op = match cc {
            JE => "eq",
            JNE => "ne",
            JL => "slt",
            JGE => "sge",
            JLE => "sle",
            JG => "sgt",
            _ => unreachable!("condition {cc:#x}"),
        };
        self.def(format!("icmp {op} i64 {a}, {b}"))
    }
    fn checked(&mut self, what: &str, d: R, x: &str, y: &str) {
        let pair = self.def(format!(
            "call {{i64, i1}} @llvm.{what}.with.overflow.i64(i64 {x}, i64 {y})"
        ));
        let v = self.def(format!("extractvalue {{i64, i1}} {pair}, 0"));
        let o = self.def(format!("extractvalue {{i64, i1}} {pair}, 1"));
        self.line(format!("store i1 {o}, ptr %of"));
        self.set(d, &v);
        self.flags(&v, "0");
    }
    fn arith(&mut self, what: &str, d: R, y: &str) {
        let x = self.get(d);
        match what {
            "add" => self.checked("sadd", d, &x, y),
            "sub" => self.checked("ssub", d, &x, y),
            "mul" => self.checked("smul", d, &x, y),
            _ => {
                let v = self.def(format!("{what} i64 {x}, {y}"));
                self.set(d, &v);
                self.flags(&v, "0");
            }
        }
    }
}

/// The symbol the linker puts at the start of the program.
pub fn image_symbol() -> &'static str {
    if cfg!(windows) {
        "__ImageBase"
    } else if cfg!(target_os = "macos") {
        "_mh_execute_header"
    } else {
        "__ehdr_start"
    }
}

/// `table` lists the labels the runtime metadata refers to, by position.
pub fn emit(
    ins: &[Ins],
    frames: &[(usize, i32)],
    table: &[usize],
    kernels: &[usize],
) -> Result<String, String> {
    let triple = if cfg!(windows) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "arm64-apple-macosx11.0.0"
    } else if cfg!(target_os = "macos") {
        "x86_64-apple-macosx10.15.0"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let mut ir = format!("target triple = \"{triple}\"\n");
    ir.push_str(
        "@__ImageBase = external constant i8\n\
         @mikasa_ctx = global ptr null\n\
         declare {i64, i1} @llvm.sadd.with.overflow.i64(i64, i64)\n\
         declare {i64, i1} @llvm.ssub.with.overflow.i64(i64, i64)\n\
         declare {i64, i1} @llvm.smul.with.overflow.i64(i64, i64)\n",
    );
    for k in kernels {
        let _ = writeln!(ir, "declare i64 @mikasa_k{k}(i64, i64, i64)");
    }
    // A function starts at a label that is followed by `push rbp`, or by the entry stub.
    let starts: Vec<usize> = (0..ins.len().saturating_sub(1))
        .filter(|&i| matches!(ins[i], Ins::Bind(_)) && matches!(ins[i + 1], Ins::Push | Ins::Enter))
        .collect();
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(ins.len());
        let Ins::Bind(label) = ins[start] else {
            unreachable!()
        };
        let frame = frames
            .iter()
            .find(|f| f.0 > start && f.0 < end)
            .map_or(0, |f| f.1);
        let mut b = Body {
            out: String::new(),
            next: 0,
            open: true,
            frame,
            kernels,
        };
        for i in &ins[start + 1..end] {
            one(&mut b, i)?;
        }
        if b.open {
            b.line("unreachable");
        }
        let _ = writeln!(
            ir,
            "define internal i64 @f{label}(i64 %a, i64 %d, i64 %c) uwtable {{\nentry:"
        );
        for r in REGS {
            if r != "rsp" && r != "rbp" && r != "r15" {
                let _ = writeln!(ir, "  %{r} = alloca i64");
            }
        }
        let _ = writeln!(
            ir,
            "  %fa = alloca i64\n  %fb = alloca i64\n  %of = alloca i1\n  %frame = alloca i8, i64 {}, align 16",
            frame.max(16)
        );
        let _ = writeln!(
            ir,
            "  store i64 %a, ptr %rcx\n  store i64 %d, ptr %rdx\n  store i64 %c, ptr %r8"
        );
        ir.push_str(&b.out);
        ir.push_str("}\n");
    }
    let functions: Vec<String> = table.iter().map(|l| format!("ptr @f{l}")).collect();
    let _ = writeln!(
        ir,
        "@mikasa_funcs = constant [{} x ptr] [{}]",
        functions.len(),
        functions.join(", ")
    );
    // The metadata names a function by its distance from the start of the image.
    let image = image_symbol();
    ir = ir.replace("@__ImageBase", &format!("@{image}"));
    if cfg!(target_os = "linux") {
        ir = ir.replace(
            "@__ehdr_start = external constant i8",
            "@__ehdr_start = external hidden constant i8",
        );
    }
    Ok(ir)
}

fn one(b: &mut Body, i: &Ins) -> Result<(), String> {
    match *i {
        Ins::Bind(l) => {
            if b.open {
                b.line(format!("br label %L{l}"));
            }
            let _ = writeln!(b.out, "L{l}:");
            b.open = true;
        }
        Ins::Push | Ins::Enter => {}
        Ins::Mov(d, s) => {
            // The stack registers only matter to the hand written prologue.
            if !matches!(d.0, 4 | 5) && !matches!(s.0, 4 | 5) {
                let v = b.get(s);
                b.set(d, &v);
            }
        }
        Ins::Imm(d, v) => b.set(d, &(v as i64).to_string()),
        Ins::Load(d, base, off) => {
            let p = b.addr(base, off);
            let v = b.def(format!("load i64, ptr {p}"));
            b.set(d, &v);
        }
        Ins::Store(base, off, s) => {
            let v = b.get(s);
            let p = b.addr(base, off);
            b.line(format!("store i64 {v}, ptr {p}"));
        }
        Ins::Lea(d, base, off) => {
            let p = b.addr(base, off);
            let v = b.def(format!("ptrtoint ptr {p} to i64"));
            b.set(d, &v);
        }
        Ins::Op(what, d, s) => {
            let y = b.get(s);
            b.arith(what, d, &y);
        }
        Ins::OpImm(what, d, v) => {
            if d.0 != 4 {
                b.arith(what, d, &v.to_string());
            }
        }
        Ins::Sar1(d) => {
            let x = b.get(d);
            let v = b.def(format!("ashr i64 {x}, 1"));
            b.set(d, &v);
        }
        Ins::Cmp(x, y) => {
            let x = b.get(x);
            let y = b.get(y);
            b.flags(&x, &y);
        }
        Ins::CmpImm(x, v) => {
            let x = b.get(x);
            b.flags(&x, &v.to_string());
        }
        Ins::TestImm(x, v) => {
            let x = b.get(x);
            let t = b.def(format!("and i64 {x}, {v}"));
            b.flags(&t, "0");
        }
        Ins::Set(cc) => {
            let c = b.condition(cc);
            let v = b.def(format!("zext i1 {c} to i64"));
            b.set(R(0), &v);
        }
        Ins::Jmp(l) => {
            b.line(format!("br label %L{l}"));
            b.open = false;
        }
        Ins::Jcc(cc, l) => {
            let c = b.condition(cc);
            b.next += 1;
            let next = b.next;
            b.line(format!("br i1 {c}, label %L{l}, label %n{next}"));
            let _ = writeln!(b.out, "n{next}:");
        }
        Ins::Call(l) => {
            let (x, y, z) = (b.get(R(1)), b.get(R(2)), b.get(R(8)));
            let name = if b.kernels.contains(&l) {
                "mikasa_k"
            } else {
                "f"
            };
            let v = b.def(format!("call i64 @{name}{l}(i64 {x}, i64 {y}, i64 {z})"));
            b.set(R(0), &v);
        }
        Ins::CallMem(base, off) => {
            let (x, y, z, w) = (b.get(R(1)), b.get(R(2)), b.get(R(8)), b.get(R(9)));
            let p = b.addr(base, off);
            let f = b.def(format!("load ptr, ptr {p}"));
            let v = b.def(format!("call i64 {f}(i64 {x}, i64 {y}, i64 {z}, i64 {w})"));
            b.set(R(0), &v);
        }
        Ins::Ret => {
            let v = b.get(R(0));
            b.line(format!("ret i64 {v}"));
            b.open = false;
        }
        Ins::Offset(d, l) => {
            let image = image_symbol();
            let at = b.def(format!("ptrtoint ptr @f{l} to i64"));
            let base = b.def(format!("ptrtoint ptr @{image} to i64"));
            let v = b.def(format!("sub i64 {at}, {base}"));
            b.set(d, &v);
        }
        Ins::Raw => {
            return Err("`#[kernel]` functions are not supported by the LLVM backend".into())
        }
    }
    Ok(())
}

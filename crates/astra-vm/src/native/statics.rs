//! The cells of the program's changing `static` items, zeroed by the loader and written first
//! by the statements `rust_forms::statics` puts at the start.
use super::{Compiler, NativeResult, Ty};
use mikasa_syntax::{
    expr::{Expr, ExprKind, Literal},
    rust_forms::statics::{self, ADD, LOAD, MAX, STORE},
};

impl<'ast> Compiler<'ast> {
    pub(super) fn static_cell(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<Ty> {
        let cell = match args.first().map(|a| &a.kind) {
            Some(ExprKind::Literal(Literal::Int(n))) if (0..MAX as i64).contains(n) => *n as u32,
            _ => return Err("invalid private static cell".into()),
        };
        if statics::arity(name) != Some(args.len()) {
            return Err("invalid private static cell arity".into());
        }
        if let Some(value) = args.get(1) {
            self.expr(value)?.expect(Ty::Int, "static value")?;
        }
        let (label, cells) = match self.statics {
            Some((label, cells)) => (label, cells.max(cell + 1)),
            None => (self.code.label(), cell + 1),
        };
        self.statics = Some((label, cells));
        self.code.emit(&[0x48, 0x8d, 0x15]); // lea rdx,[rip+cells]
        self.code.relative(label);
        // Aligned loads are indivisible, and locked writes make the order sequential.
        self.code.emit(match name {
            LOAD => &[0x48, 0x8b, 0x82][..],        // mov rax,[rdx+disp32]
            ADD => &[0xf0, 0x48, 0x0f, 0xc1, 0x82], // lock xadd [rdx+disp32],rax
            _ => &[0x48, 0x87, 0x82],               // xchg [rdx+disp32],rax
        });
        self.code.emit(&(cell * 8).to_le_bytes());
        if name == STORE {
            self.code.constant(0);
            return Ok(Ty::Unit);
        }
        Ok(Ty::Int)
    }
}

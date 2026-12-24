//! Evaluate all output arguments before writing any bytes, as Astra does in
//! the interpreter. Interpolations are rendered from slots, not a VM or heap.
use super::{Compiler, Cond, Expr, ExprKind, Literal, NativeResult, Slot, StrPart, Ty};

use crate::native_ir::{each_format_piece, FormatPart, Output};

enum Piece {
    Text(String),
    Value(Ty, Slot),
}

impl<'ast> Compiler<'ast> {
    fn parts(&mut self, arg: &'ast Expr) -> NativeResult<Vec<Piece>> {
        if let ExprKind::Literal(Literal::Str(template)) = &arg.kind {
            let mut parts = Vec::new();
            for part in &template.parts {
                match part {
                    StrPart::Lit(text) => parts.push(Piece::Text(text.clone())),
                    StrPart::Expr(inner) => parts.extend(self.parts(inner)?),
                }
            }
            Ok(parts)
        } else {
            let ty = self.expr(arg)?;
            if ty.is_vec() {
                return Err(
                    "printing a vector directly is not supported; print its elements".into(),
                );
            }
            let slot = self.frame.slot()?;
            self.code.store(slot);
            Ok(vec![Piece::Value(ty, slot)])
        }
    }

    /// Value-producing stderr output. The operand is evaluated exactly once,
    /// stored before any output syscall, and loaded after those calls.
    pub(super) fn debug_output(
        &mut self,
        at: mikasa_syntax::ast::Span,
        args: &'ast [Expr],
    ) -> NativeResult<Ty> {
        let site = self.layout.debug_site(at);
        let frame = self.frame.mark();
        let result =
            match args {
                [] => {
                    self.write_text(2, &site);
                    self.write_text(2, "\n");
                    self.code.constant(0);
                    Ty::Unit
                }
                [operand] => {
                    let ty = self.expr(operand)?;
                    let name = ty.debug_name()?;
                    let slot = self.frame.slot()?;
                    self.code.store(slot);
                    self.write_text(2, &format!("{site} {name} = "));
                    // Native strings use length-prefixed UTF-8; render their
                    // actual bytes, not their pointer or a fabricated value.
                    self.write_pieces(2, &[Piece::Value(ty, slot)]);
                    self.write_text(2, "\n");
                    if ty == Ty::Unit {
                        self.code.constant(0);
                    } else {
                        self.code.load(slot);
                    }
                    ty
                }
                _ => return Err(
                    "native/JIT dbg accepts zero or one operand; tuple results are not supported"
                        .into(),
                ),
            };
        self.frame.restore(frame);
        Ok(result)
    }

    pub(super) fn output(&mut self, output: Output, args: &'ast [Expr]) -> NativeResult<()> {
        let frame = self.frame.mark();
        let parts = args
            .iter()
            .map(|arg| self.parts(arg))
            .collect::<NativeResult<Vec<_>>>()?;
        let fd = if output.stderr { 2 } else { 1 };
        let format = match args.first().map(|a| &a.kind) {
            Some(ExprKind::Literal(Literal::Str(template))) if args.len() > 1 => {
                let mut literal = String::new();
                for part in &template.parts {
                    let StrPart::Lit(chunk) = part else {
                        return Err("a native format string must be a literal".into());
                    };
                    literal.push_str(chunk);
                }
                Some(literal).filter(|s| s.contains('{'))
            }
            _ if args.len() > 1 && matches!(parts[0].first(), Some(Piece::Value(Ty::Str, _))) => {
                return Err("a native format string must be a literal".into());
            }
            _ => None,
        };
        if let Some(format) = format {
            self.format(fd, &format, &parts[1..]);
        } else {
            for (i, pieces) in parts.iter().enumerate() {
                if i != 0 {
                    self.write_text(fd, " ");
                }
                self.write_pieces(fd, pieces);
            }
        }
        if output.newline {
            self.write_text(fd, "\n");
        }
        // Canonical unit value. Do not expose a residual syscall result.
        self.code.constant(0);
        self.frame.restore(frame);
        Ok(())
    }

    // Mirror interp::format_with, including escaped braces, ignored format
    // specs, and empty replacement when an argument is missing.
    fn format(&mut self, fd: u8, template: &str, args: &[Vec<Piece>]) {
        let mut args = args.iter();
        each_format_piece(template, |part| match part {
            FormatPart::Text(text) => self.write_text(fd, text),
            FormatPart::Slot => {
                if let Some(value) = args.next() {
                    self.write_pieces(fd, value);
                }
            }
        });
    }

    fn write_text(&mut self, fd: u8, text: &str) {
        if !text.is_empty() {
            self.code.string(text);
            self.code.emit(&[0xbf, fd, 0, 0, 0]); // mov edi,fd
            self.rt.string(&mut self.code);
        }
    }

    fn write_pieces(&mut self, fd: u8, parts: &[Piece]) {
        for part in parts {
            match part {
                Piece::Text(s) => self.write_text(fd, s),
                Piece::Value(Ty::Unit, _) => self.write_text(fd, "()"),
                Piece::Value(ty, slot) => {
                    self.code.emit(&[0xbf, fd, 0, 0, 0]);
                    self.code.load(*slot);
                    if ty.is_float() {
                        if *ty == Ty::Float32 {
                            // Convert exactly to binary64 before decimal rendering.
                            self.code.emit(&[
                                0x66, 0x0f, 0x6e, 0xc0, 0xf3, 0x0f, 0x5a, 0xc0, 0x66, 0x48, 0x0f,
                                0x7e, 0xc0,
                            ]);
                        }
                        self.rt.float_output(&mut self.code);
                    } else if *ty == Ty::Int {
                        self.code.call(self.rt.number);
                    } else {
                        if *ty == Ty::Bool {
                            let falsy = self.code.label();
                            let show = self.code.label();
                            self.code.emit(&[0x85, 0xc0]); // test eax,eax
                            self.code.branch(Cond::Equal, falsy);
                            self.code.string("true");
                            self.code.jump(show);
                            self.code.bind(falsy);
                            self.code.string("false");
                            self.code.bind(show);
                        }
                        self.rt.string(&mut self.code);
                    }
                }
            }
        }
    }
}

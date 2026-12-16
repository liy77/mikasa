//! Evaluate all output arguments before writing any bytes, as Astra does in
//! the interpreter. Interpolations are rendered from slots, not a VM or heap.
use super::{Compiler, Cond, Expr, ExprKind, Literal, NativeResult, Slot, StrPart, Ty};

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
            let slot = self.frame.slot()?;
            self.code.store(slot);
            Ok(vec![Piece::Value(ty, slot)])
        }
    }

    pub(super) fn output(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<()> {
        let frame = self.frame.mark();
        let parts = args
            .iter()
            .map(|arg| self.parts(arg))
            .collect::<NativeResult<Vec<_>>>()?;
        let fd = if name.starts_with('e') { 2 } else { 1 };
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
        if name.ends_with("ln") {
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
        let mut text = String::new();
        let mut chars = template.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '{' | '}' if chars.peek() == Some(&ch) => {
                    chars.next();
                    text.push(ch);
                }
                '{' => {
                    for b in chars.by_ref() {
                        if b == '}' {
                            break;
                        }
                    }
                    self.write_text(fd, &text);
                    text.clear();
                    if let Some(value) = args.next() {
                        self.write_pieces(fd, value);
                    }
                }
                _ => text.push(ch),
            }
        }
        self.write_text(fd, &text);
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
                    if *ty == Ty::Int {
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

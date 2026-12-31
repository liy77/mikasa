//! AOT IEEE-754 scalar operations. Bits travel through the existing 64-bit
//! integer register/slot calling convention; SSE2 instructions implement the
//! real binary32/binary64 arithmetic. No host floating-point call is emitted.
use super::{Compiler, Cond, NativeResult, Ty};
use mikasa_syntax::expr::{BinOp, Expr, ExprKind, Literal, UnOp};

fn literal(expr: &Expr) -> Option<f64> {
    match &expr.kind {
        ExprKind::Literal(Literal::Float(n)) => Some(*n),
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => literal(expr).map(|n| -n),
        _ => None,
    }
}

impl<'ast> Compiler<'ast> {
    pub(super) fn expr_expected(
        &mut self,
        expr: &'ast Expr,
        ty: Ty,
        context: &str,
    ) -> NativeResult<()> {
        // Unsuffixed literals are binary64 unless the surrounding annotation,
        // argument or operator explicitly determines binary32.
        if ty == Ty::Float32 {
            if let Some(n) = literal(expr) {
                let value = n as f32;
                if !value.is_finite() {
                    return Err(
                        "float literal exceeds f32 range; use an explicit conversion".into(),
                    );
                }
                self.code.constant(i64::from(value.to_bits()));
                return Ok(());
            }
        }
        self.expr(expr)?.expect(ty, context)
    }

    fn float_load(&mut self, ty: Ty, two: bool) {
        if ty == Ty::Float32 {
            self.code.emit(&[0x66, 0x0f, 0x6e, 0xc0]); // movd xmm0,eax
            if two {
                self.code.emit(&[0x66, 0x0f, 0x6e, 0xc9]);
            }
        } else {
            self.code.emit(&[0x66, 0x48, 0x0f, 0x6e, 0xc0]); // movq xmm0,rax
            if two {
                self.code.emit(&[0x66, 0x48, 0x0f, 0x6e, 0xc9]);
            }
        }
    }

    fn float_save(&mut self, ty: Ty) {
        if ty == Ty::Float32 {
            self.code.emit(&[0x66, 0x0f, 0x7e, 0xc0]); // movd eax,xmm0
        } else {
            self.code.emit(&[0x66, 0x48, 0x0f, 0x7e, 0xc0]); // movq rax,xmm0
        }
    }

    pub(super) fn float_negate(&mut self, ty: Ty) {
        if ty == Ty::Float32 {
            self.code.emit(&[0x35, 0, 0, 0, 0x80]); // xor eax, sign
        } else {
            self.code.emit(&[0x48, 0x0f, 0xba, 0xf8, 63]); // btc rax,63
        }
    }

    pub(super) fn float_binary(&mut self, ty: Ty, op: BinOp) -> NativeResult<()> {
        if op == BinOp::Rem {
            self.float_remainder(ty);
            return Ok(());
        }
        let opcode = match op {
            BinOp::Add => 0x58,
            BinOp::Sub => 0x5c,
            BinOp::Mul => 0x59,
            BinOp::Div => 0x5e,
            _ => return Err("unsupported native floating-point operator".into()),
        };
        self.float_load(ty, true);
        self.code.emit(&[
            if ty == Ty::Float32 { 0xf3 } else { 0xf2 },
            0x0f,
            opcode,
            0xc1,
        ]);
        self.float_save(ty);
        Ok(())
    }

    // FPREM returns the exact truncating remainder, but for a wide exponent
    // difference it may first report a partial remainder. Repeat until C2
    // clears. Save/pop both operands; the x87 register stack remains empty.
    fn float_remainder(&mut self, ty: Ty) {
        let invalid = self.code.label();
        let done = self.code.label();
        // Exceptional operands never enter the partial-remainder loop. C2
        // is not a reliable loop discriminator for a masked invalid operation.
        self.code.emit(&[0x48, 0x89, 0xc2, 0x49, 0x89, 0xc8]);
        if ty == Ty::Float32 {
            self.code.emit(&[
                0x81, 0xe2, 0xff, 0xff, 0xff, 0x7f, 0x41, 0x81, 0xe0, 0xff, 0xff, 0xff, 0x7f,
            ]);
            self.code.emit(&[0x81, 0xfa, 0, 0, 0x80, 0x7f]);
            self.code.branch(Cond::AboveEqual, invalid);
            self.code.emit(&[0x41, 0x81, 0xf8, 0, 0, 0x80, 0x7f]);
            self.code.branch(Cond::Above, invalid);
            self.code.branch(Cond::Equal, done);
            self.code.emit(&[0x45, 0x85, 0xc0]);
        } else {
            self.code.emit(&[
                0x48, 0x0f, 0xba, 0xf2, 63, 0x49, 0x0f, 0xba, 0xf0, 63, 0x49, 0xb9,
            ]);
            self.code.emit(&0x7ff0_0000_0000_0000u64.to_le_bytes());
            self.code.emit(&[0x4c, 0x39, 0xca]);
            self.code.branch(Cond::AboveEqual, invalid);
            self.code.emit(&[0x4d, 0x39, 0xc8]);
            self.code.branch(Cond::Above, invalid);
            self.code.branch(Cond::Equal, done);
            self.code.emit(&[0x4d, 0x85, 0xc0]);
        }
        self.code.branch(Cond::Equal, invalid);
        self.code.emit(&[
            0x48, 0x83, 0xec, 16, 0x48, 0x89, 0x04, 0x24, 0x48, 0x89, 0x4c, 0x24, 8,
        ]);
        let (load, store) = if ty == Ty::Float32 {
            (0xd9, 0xd9)
        } else {
            (0xdd, 0xdd)
        };
        self.code.emit(&[load, 0x44, 0x24, 8, load, 0x04, 0x24]); // fld rhs; fld lhs
        let again = self.code.label();
        self.code.bind(again);
        self.code.emit(&[0xd9, 0xf8, 0xdf, 0xe0, 0xf6, 0xc4, 4]); // fprem; fnstsw ax; test ah,4
        self.code.branch(Cond::NotEqual, again);
        self.code.emit(&[store, 0x1c, 0x24, 0xdd, 0xd8]); // fstp [rsp]; fstp st(0)
        if ty == Ty::Float32 {
            self.code.emit(&[0x8b, 0x04, 0x24]);
        } else {
            self.code.emit(&[0x48, 0x8b, 0x04, 0x24]);
        }
        self.code.emit(&[0x48, 0x83, 0xc4, 16]);
        self.code.jump(done);
        self.code.bind(invalid);
        self.code.constant(if ty == Ty::Float32 {
            0x7fc00000
        } else {
            0x7ff8000000000000
        });
        self.code.bind(done);
    }

    pub(super) fn float_compare(&mut self, ty: Ty, op: BinOp) {
        self.float_load(ty, true);
        if ty != Ty::Float32 {
            self.code.emit(&[0x66]);
        }
        self.code.emit(&[0x0f, 0x2e, 0xc1]); // ucomis{s,d} xmm0,xmm1
                                             // Unordered comparisons set ZF, PF and CF. Mask those conditions
                                             // explicitly: ==, <, <= must be false on NaN; != must be true.
        let (cond, combine) = match op {
            BinOp::Eq => (Cond::Equal, Some(false)),
            BinOp::Ne => (Cond::NotEqual, Some(true)),
            BinOp::Lt => (Cond::Below, Some(false)),
            BinOp::Le => (Cond::BelowEqual, Some(false)),
            BinOp::Gt => (Cond::Above, None),
            BinOp::Ge => (Cond::AboveEqual, None),
            _ => unreachable!("not a comparison"),
        };
        self.code.emit(&[0x0f, 0x90 + cond as u8, 0xc0]); // setcc al
        if let Some(unordered) = combine {
            self.code
                .emit(&[0x0f, if unordered { 0x9a } else { 0x9b }, 0xc1]); // setp/setnp cl
            self.code.emit(&[if unordered { 0x08 } else { 0x20 }, 0xc8]); // or/and al,cl
        }
        self.code.emit(&[0x0f, 0xb6, 0xc0]); // movzx eax,al
    }

    pub(super) fn float_cast(&mut self, source: Ty, target: Ty) -> NativeResult<()> {
        if !(source.is_float() || source == Ty::Int) || !(target.is_float() || target == Ty::Int) {
            return Err("native numeric cast requires int, f32 or f64".into());
        }
        if source == target {
            return Ok(());
        }
        if source == Ty::Int {
            // cvtsi2ss/sd xmm0,rax uses round-to-nearest-even.
            self.code.emit(&[
                if target == Ty::Float32 { 0xf3 } else { 0xf2 },
                0x48,
                0x0f,
                0x2a,
                0xc0,
            ]);
            self.float_save(target);
        } else if target == Ty::Int {
            // Rust's saturating numeric cast semantics: truncating conversion,
            // NaN -> 0, out-of-range positive -> MAX, negative -> MIN.
            self.float_load(source, false);
            self.code.emit(&[0x49, 0x89, 0xc0]); // original bits, for sign
            self.code.emit(&[
                if source == Ty::Float32 { 0xf3 } else { 0xf2 },
                0x48,
                0x0f,
                0x2c,
                0xc0,
            ]);
            self.code.rhs_constant(i64::MIN);
            self.code.emit(&[0x48, 0x39, 0xc8]);
            let done = self.code.label();
            let nan = self.code.label();
            self.code.branch(Cond::NotEqual, done);
            if source != Ty::Float32 {
                self.code.emit(&[0x66]);
            }
            self.code.emit(&[0x0f, 0x2e, 0xc0]); // ucomis[s,d] xmm0,xmm0
                                                 // JPE / parity for NaN.
            self.code.branch(Cond::Parity, nan);
            if source == Ty::Float32 {
                self.code.emit(&[0x45, 0x85, 0xc0]); // test r8d,r8d (binary32 sign)
            } else {
                self.code.emit(&[0x4d, 0x85, 0xc0]); // test r8,r8
            }
            self.code.branch(Cond::Negative, done); // MIN already in rax
            self.code.constant(i64::MAX);
            self.code.jump(done);
            self.code.bind(nan);
            self.code.constant(0);
            self.code.bind(done);
        } else {
            self.float_load(source, false);
            self.code.emit(&[
                if target == Ty::Float32 { 0xf2 } else { 0xf3 },
                0x0f,
                0x5a,
                0xc0,
            ]); // cvtsd2ss/cvtss2sd
            self.float_save(target);
        }
        Ok(())
    }

    pub(super) fn float_method(&mut self, ty: Ty, name: &str) -> NativeResult<Ty> {
        if name == "int_abs" {
            if ty != Ty::Int {
                return Err("abs requires an int, f32 or f64 receiver".into());
            }
            // i64::MIN has no positive counterpart.
            let done = self.code.label();
            self.code.emit(&[0x48, 0x85, 0xc0]); // test rax,rax
            self.code.branch(Cond::GreaterEqual, done);
            self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax
            self.code.branch(Cond::Overflow, self.rt.arithmetic_error);
            self.code.bind(done);
            return Ok(Ty::Int);
        }
        if !ty.is_float() {
            return Err(format!("{name} requires an f32 or f64 receiver"));
        }
        match name {
            "abs" | "is_finite" | "is_infinite" | "is_nan" => {
                if ty == Ty::Float32 {
                    self.code.emit(&[0x25, 0xff, 0xff, 0xff, 0x7f]); // and eax,0x7fffffff
                } else {
                    self.code.emit(&[0x48, 0x0f, 0xba, 0xf0, 63]); // btr rax,63
                }
                if name == "abs" {
                    return Ok(ty);
                }
                self.code.rhs_constant(if ty == Ty::Float32 {
                    0x7f800000
                } else {
                    0x7ff0000000000000
                });
                self.code.emit(&[0x48, 0x39, 0xc8]);
                self.code.boolean(match name {
                    "is_finite" => Cond::Below,
                    "is_infinite" => Cond::Equal,
                    "is_nan" => Cond::Above,
                    _ => unreachable!(),
                });
                return Ok(Ty::Bool);
            }
            "sqrt" => {
                self.float_load(ty, false);
                self.code.emit(&[
                    if ty == Ty::Float32 { 0xf3 } else { 0xf2 },
                    0x0f,
                    0x51,
                    0xc0,
                ]);
                self.float_save(ty);
            }
            "recip" => {
                self.code.emit(&[0x48, 0x89, 0xc1]); // x -> rcx
                self.code.constant(if ty == Ty::Float32 {
                    i64::from(1f32.to_bits())
                } else {
                    1f64.to_bits() as i64
                });
                self.float_binary(ty, BinOp::Div)?;
            }
            "floor" | "ceil" | "round" | "trunc" => {
                if ty == Ty::Float32 {
                    self.float_cast(ty, Ty::JitFloat)?;
                }
                self.round_double(name);
                if ty == Ty::Float32 {
                    self.float_cast(Ty::JitFloat, ty)?;
                }
            }
            "sin" | "cos" | "atan" | "log2" | "ln" | "log10" | "exp2" | "exp" => {
                self.float_transcendental(ty, name);
            }
            _ => return Err("unknown native float method".into()),
        }
        Ok(ty)
    }

    // The x87 extended precision stack is empty before and after every
    // emitted operation. Temporarily establish nearest/even, masked exceptions
    // and 64-bit significand precision regardless of the OS thread's defaults.
    // Store the result directly to the requested IEEE width, then restore CW.
    fn x87_begin(&mut self, ty: Ty) {
        self.code.emit(&[
            0x48, 0x83, 0xec, 16, // sub rsp,16
            0x48, 0x89, 0x04, 0x24, // save bits
            0xd9, 0x7c, 0x24, 8, // fnstcw [rsp+8]
            0x66, 0xc7, 0x44, 0x24, 10, 0x7f, 0x03, // control word 0x037f
            0xd9, 0x6c, 0x24, 10, // fldcw [rsp+10]
        ]);
        self.code
            .emit(&[if ty == Ty::Float32 { 0xd9 } else { 0xdd }, 0x04, 0x24]);
    }

    fn x87_end(&mut self, ty: Ty) {
        self.code
            .emit(&[if ty == Ty::Float32 { 0xd9 } else { 0xdd }, 0x1c, 0x24]);
        self.code.emit(&[0xdb, 0xe2, 0xd9, 0x6c, 0x24, 8]); // fnclex; fldcw original
        if ty == Ty::Float32 {
            self.code.emit(&[0x8b, 0x04, 0x24]);
        } else {
            self.code.emit(&[0x48, 0x8b, 0x04, 0x24]);
        }
        self.code.emit(&[0x48, 0x83, 0xc4, 16]);
    }

    fn float_transcendental(&mut self, ty: Ty, name: &str) {
        let trig = matches!(name, "sin" | "cos");
        let exponential = matches!(name, "exp" | "exp2");
        let done = self.code.label();
        // A bounded argument-reduction implementation cannot promise a
        // meaningful phase for arbitrarily large finite arguments. Trap on
        // |x| > 2^16 radians instead of returning an untrustworthy value.
        if trig || exponential {
            let normal = self.code.label();
            let special = self.code.label();
            // RAX is original bits, R8 = signless bits.
            self.code.emit(&[0x49, 0x89, 0xc0]);
            if ty == Ty::Float32 {
                self.code.emit(&[0x41, 0x81, 0xe0, 0xff, 0xff, 0xff, 0x7f]);
            } else {
                self.code.emit(&[0x49, 0x0f, 0xba, 0xf0, 63]);
            }
            self.code.rhs_constant(if ty == Ty::Float32 {
                0x7f800000
            } else {
                0x7ff0000000000000
            });
            self.code.emit(&[0x49, 0x39, 0xc8]); // cmp r8,rcx
            self.code.branch(Cond::Above, done); // preserve original NaN
            self.code.branch(Cond::Equal, special);
            let limit = if trig { 65536.0f64 } else { 2048.0f64 };
            self.code.rhs_constant(if ty == Ty::Float32 {
                (limit as f32).to_bits() as i64
            } else {
                limit.to_bits() as i64
            });
            self.code.emit(&[0x49, 0x39, 0xc8]);
            self.code.branch(Cond::BelowEqual, normal);
            if trig {
                self.code.emit(&[0x48, 0x83, 0xe4, 0xf0]);
                self.code
                    .string("astra: sin/cos supports finite angles up to 65536 radians\n");
                self.code.emit(&[0xbf, 2, 0, 0, 0]);
                self.rt.string(&mut self.code);
                self.rt.exit(&mut self.code, 1);
            }
            self.code.bind(special);
            if trig {
                self.code.constant(if ty == Ty::Float32 {
                    0x7fc00000
                } else {
                    0x7ff8000000000000
                });
            } else {
                // exp(large negative) = +0, exp(large positive) = +inf.
                let negative = self.code.label();
                if ty == Ty::Float32 {
                    self.code.emit(&[0x85, 0xc0]);
                } else {
                    self.code.emit(&[0x48, 0x85, 0xc0]);
                }
                self.code.branch(Cond::Negative, negative);
                self.code.constant(if ty == Ty::Float32 {
                    0x7f800000
                } else {
                    0x7ff0000000000000
                });
                self.code.jump(done);
                self.code.bind(negative);
                self.code.constant(0);
            }
            self.code.jump(done);
            self.code.bind(normal);
        }
        self.x87_begin(ty);
        match name {
            "sin" | "cos" => {
                // Reduce |x| to [-pi/4, pi/4] using nearest quotient to
                // extended-precision pi/2. FPREM1 reports quotient low bits
                // in C1 (Q0) and C3 (Q1), sufficient to select quadrant.
                self.code.emit(&[
                    0xd9, 0xe1, // fabs
                    0xd9, 0xeb, // fldpi
                    0xd9, 0xe8, // fld1
                    0xd8, 0xc0, // fadd st0,st0 => 2
                    0xde, 0xf9, // fdivp st1,st0 => pi/2
                    0xd9, 0xc9, // fxch => |x|, pi/2
                    0xd9, 0xf5, // fprem1
                    0xdf, 0xe0, // fnstsw ax
                    0xdd, 0xd9, // fstp st1 discards denominator
                    0x0f, 0xb7, 0xd0, // movzx edx,ax
                    0xc1, 0xea, 14, // shr edx,14
                    0x83, 0xe2, 1, // and edx,1 (quadrant sign)
                    0xf6, 0xc4, 2, // test ah,2 (odd quadrant)
                ]);
                let odd = self.code.label();
                let select_sign = self.code.label();
                let positive = self.code.label();
                self.code.branch(Cond::NotEqual, odd);
                self.code
                    .emit(&[0xd9, if name == "sin" { 0xfe } else { 0xff }]);
                self.code.jump(select_sign);
                self.code.bind(odd);
                self.code
                    .emit(&[0xd9, if name == "sin" { 0xff } else { 0xfe }]);
                if name == "cos" {
                    self.code.emit(&[0x83, 0xf2, 1]);
                }
                self.code.bind(select_sign);
                if name == "sin" {
                    // sin is odd: combine phase sign with original input sign.
                    self.code.emit(&[0x48, 0x8b, 0x0c, 0x24]);
                    self.code
                        .emit(&[0x48, 0xc1, 0xe9, if ty == Ty::Float32 { 31 } else { 63 }]);
                    self.code.emit(&[0x31, 0xca]);
                }
                self.code.emit(&[0x85, 0xd2]);
                self.code.branch(Cond::Equal, positive);
                self.code.emit(&[0xd9, 0xe0]); // fchs
                self.code.bind(positive);
            }
            "atan" => self.code.emit(&[0xd9, 0xe8, 0xd9, 0xf3]), // fld1; fpatan
            "log2" | "ln" | "log10" => {
                self.code.emit(&[
                    0xd9,
                    match name {
                        "log2" => 0xe8,
                        "ln" => 0xed,
                        _ => 0xec,
                    },
                    0xd9,
                    0xc9, // fxch to x, multiplier
                    0xd9,
                    0xf1, // fyl2x
                ]);
            }
            "exp" | "exp2" => {
                if name == "exp" {
                    self.code.emit(&[0xd9, 0xea, 0xde, 0xc9]); // fldl2e; fmulp
                }
                self.code.emit(&[
                    0xd9, 0xc0, // fld st0
                    0xd9, 0xfc, // frndint
                    0xd9, 0xc9, // fxch
                    0xd8, 0xe1, // fsub st0,st1
                    0xd9, 0xf0, // f2xm1 (residual <= 0.5)
                    0xd9, 0xe8, // fld1
                    0xde, 0xc1, // faddp
                    0xd9, 0xfd, // fscale
                    0xdd, 0xd9, // fstp st1
                ]);
            }
            _ => unreachable!(),
        }
        self.x87_end(ty);
        self.code.bind(done);
    }

    // For magnitude >= 2^52 the value is already integral (or special).
    // Otherwise SSE2 truncation to i64 and back is exact; compare/adjust to
    // implement Rust's floor/ceil/round (half away from zero), preserving -0.
    fn round_double(&mut self, name: &str) {
        self.code.emit(&[
            0x49, 0x89, 0xc0, 0x48, 0x89, 0xc2, 0x48, 0x0f, 0xba, 0xf2, 63,
        ]);
        self.code
            .rhs_constant((4503599627370496f64).to_bits() as i64);
        self.code.emit(&[0x48, 0x39, 0xca]); // cmp rdx,rcx
        let done = self.code.label();
        let save = self.code.label();
        self.code.branch(Cond::AboveEqual, done);
        self.float_load(Ty::JitFloat, false);
        self.code
            .emit(&[0xf2, 0x48, 0x0f, 0x2c, 0xc0, 0xf2, 0x48, 0x0f, 0x2a, 0xc8]); // truncate to rax, convert to xmm1
        if name != "trunc" {
            self.code.rhs_constant(1f64.to_bits() as i64);
            self.code.emit(&[0x66, 0x48, 0x0f, 0x6e, 0xd1]); // xmm2=1
            if name == "round" {
                self.code.emit(&[
                    0xf2, 0x0f, 0x5c, 0xc1, 0x66, 0x48, 0x0f, 0x7e, 0xc0, 0x48, 0x0f, 0xba, 0xf0,
                    63,
                ]);
                self.code.rhs_constant(0.5f64.to_bits() as i64);
                self.code.emit(&[0x48, 0x39, 0xc8]);
                self.code.branch(Cond::Below, save);
                let negative = self.code.label();
                self.code.emit(&[0x4d, 0x85, 0xc0]); // original sign
                self.code.branch(Cond::Negative, negative);
                self.code.emit(&[0xf2, 0x0f, 0x58, 0xca]);
                self.code.jump(save);
                self.code.bind(negative);
                self.code.emit(&[0xf2, 0x0f, 0x5c, 0xca]);
            } else {
                self.code.emit(&[0x66, 0x0f, 0x2e, 0xc1]); // compare input vs trunc
                self.code.branch(
                    if name == "floor" {
                        Cond::AboveEqual
                    } else {
                        Cond::BelowEqual
                    },
                    save,
                );
                self.code
                    .emit(&[0xf2, 0x0f, if name == "floor" { 0x5c } else { 0x58 }, 0xca]);
            }
        }
        self.code.bind(save);
        self.code
            .emit(&[0x66, 0x48, 0x0f, 0x7e, 0xc8, 0x48, 0x85, 0xc0]); // movq rax,xmm1; test zero
        self.code.branch(Cond::NotEqual, done);
        self.code
            .emit(&[0x49, 0xc1, 0xe8, 63, 0x49, 0xc1, 0xe0, 63, 0x4c, 0x09, 0xc0]);
        self.code.bind(done);
    }
}

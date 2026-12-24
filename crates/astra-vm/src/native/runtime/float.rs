//! Exact, locale-independent decimal rendering for binary64. A finite value
//! is M*2^e. For e<0 convert to M*5^-e with the matching decimal scale.
//! At most 767 decimal coefficient digits and 1077 rendered bytes occur.
//! All scratch is per-call stack storage (no allocator, no shared state).
use super::{Code, Cond, Label, Runtime};

const STACK: i32 = 2248;
const OUT: i32 = 1024;
const FD: i32 = 2200;
const SIGN: i32 = 2204;
const SCALE: i32 = 2208;

fn offset(c: &mut Code, instruction: &[u8], disp: i32) {
    c.emit(instruction);
    c.emit(&disp.to_le_bytes());
}

impl Runtime {
    pub(in crate::native) fn float_output(&mut self, c: &mut Code) {
        let entry = *self.float_number.get_or_insert_with(|| c.label());
        c.call(entry);
    }

    pub(super) fn emit_float_decimal(&self, c: &mut Code, entry: Label) {
        c.bind(entry);
        offset(c, &[0x48, 0x81, 0xec], STACK); // sub rsp,2248; align for writer
        offset(c, &[0x89, 0xbc, 0x24], FD); // save edi (fd)
        c.emit(&[
            0x49, 0x89, 0xc0, 0x48, 0xc1, 0xe8, 52, 0x25, 0xff, 7, 0, 0, 0x89, 0xc1,
        ]); // r8=bits, ecx=exponent
        c.emit(&[0x4c, 0x89, 0xc0, 0x48, 0xc1, 0xe0, 12, 0x48, 0xc1, 0xe8, 12]); // low 52 bits
        c.emit(&[0x49, 0xc1, 0xe8, 63]); // r8d=sign
        offset(c, &[0x44, 0x89, 0x84, 0x24], SIGN);
        let special = c.label();
        let subnormal = c.label();
        let finite = c.label();
        let positive = c.label();
        let reduce = c.label();
        let setup = c.label();
        let zero = c.label();
        let digits = c.label();
        let product = c.label();
        let digit = c.label();
        let carry = c.label();
        let render = c.label();
        let no_sign = c.label();
        let zeros = c.label();
        let integer = c.label();
        let output = c.label();
        let write = c.label();
        let infinity = c.label();
        let negative_inf = c.label();
        let finish = c.label();
        c.emit(&[0x81, 0xf9, 0xff, 7, 0, 0]); // cmp ecx,2047
        c.branch(Cond::Equal, special);
        c.emit(&[0x85, 0xc9]);
        c.branch(Cond::Equal, subnormal);
        c.emit(&[0x48, 0x0f, 0xba, 0xe8, 52, 0x81, 0xe9, 0x33, 4, 0, 0]); // bts rax,52; sub ecx,1075
        c.jump(finite);
        c.bind(subnormal);
        c.emit(&[0xb9]);
        c.emit(&(-1074i32).to_le_bytes());
        c.bind(finite);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Equal, zero);
        c.emit(&[0x85, 0xc9]);
        c.branch(Cond::NonNegative, positive);
        c.bind(reduce);
        c.emit(&[0xa8, 1]); // test al,1
        c.branch(Cond::NotEqual, positive);
        c.emit(&[0x48, 0xd1, 0xe8, 0xff, 0xc1]); // shift factor of two out; increase exponent
        c.branch(Cond::NotEqual, reduce);
        c.jump(positive);
        c.bind(zero);
        c.emit(&[0x31, 0xc9]); // e=0
        c.bind(positive);
        c.emit(&[
            0x41, 0x89, 0xcb, 0x41, 0xba, 2, 0, 0, 0, 0x45, 0x31, 0xc9, 0x85, 0xc9,
        ]); // r11d=e; r10d=2; r9d=scale=0
        c.branch(Cond::NonNegative, setup);
        c.emit(&[0x41, 0xf7, 0xdb, 0x45, 0x89, 0xd9, 0x41, 0xba, 5, 0, 0, 0]); // repetitions=-e; scale=-e; multiply by 5
        c.bind(setup);
        offset(c, &[0x44, 0x89, 0x8c, 0x24], SCALE);
        c.emit(&[0x45, 0x31, 0xc0, 0xb9, 10, 0, 0, 0]); // r8d=digit count, ecx=10
        c.bind(digits);
        c.emit(&[
            0x31, 0xd2, 0x48, 0xf7, 0xf1, 0x42, 0x88, 0x14, 0x04, 0x41, 0xff, 0xc0, 0x48, 0x85,
            0xc0,
        ]); // div; digit[r8++]=dl
        c.branch(Cond::NotEqual, digits);
        c.emit(&[0x45, 0x85, 0xdb]); // test r11d,repetitions
        c.branch(Cond::Equal, render);
        c.bind(product);
        c.emit(&[0x45, 0x31, 0xc9, 0x31, 0xf6]); // r9d=index, esi=carry
        c.bind(digit);
        c.emit(&[
            0x42, 0x0f, 0xb6, 0x04, 0x0c, 0x41, 0x0f, 0xaf, 0xc2, 0x01, 0xf0, 0x31, 0xd2, 0xf7,
            0xf1,
        ]); // digit*mult+carry; div 10
        c.emit(&[
            0x42, 0x88, 0x14, 0x0c, 0x89, 0xc6, 0x41, 0xff, 0xc1, 0x45, 0x39, 0xc1,
        ]); // digit[index++]=dl; carry=eax; cmp index,len
        c.branch(Cond::Below, digit);
        c.emit(&[0x85, 0xf6]);
        c.branch(Cond::Equal, carry);
        c.emit(&[0x42, 0x88, 0x34, 0x04, 0x41, 0xff, 0xc0]); // digit[len++]=sil
        c.bind(carry);
        c.emit(&[0x41, 0xff, 0xcb]); // dec repetitions
        c.branch(Cond::NotEqual, product);

        c.bind(render);
        offset(c, &[0x48, 0x8d, 0xbc, 0x24], OUT); // rdi=output start
        offset(c, &[0x83, 0xbc, 0x24], SIGN);
        c.emit(&[0]);
        c.branch(Cond::Equal, no_sign);
        c.emit(&[0xc6, 0x07, b'-', 0x48, 0xff, 0xc7]);
        c.bind(no_sign);
        offset(c, &[0x44, 0x8b, 0x8c, 0x24], SCALE); // r9d=scale
        c.emit(&[0x45, 0x39, 0xc8]); // cmp r8d=count,r9d=scale
        c.branch(Cond::Above, integer);
        // No integral coefficient digits: "0." + leading fractional zeroes.
        c.emit(&[
            0x66, 0xc7, 0x07, b'0', b'.', 0x48, 0x83, 0xc7, 2, 0x44, 0x89, 0xc9, 0x44, 0x29, 0xc1,
        ]); // ecx=scale-count
        c.emit(&[0x45, 0x31, 0xc9, 0x85, 0xc9]); // do not insert another decimal point
        c.branch(Cond::Equal, integer);
        c.bind(zeros);
        c.emit(&[0xc6, 0x07, b'0', 0x48, 0xff, 0xc7, 0xff, 0xc9]);
        c.branch(Cond::NotEqual, zeros);
        c.bind(integer);
        c.emit(&[
            0x41, 0xff, 0xc8, 0x42, 0x8a, 0x04, 0x04, 0x04, b'0', 0x88, 0x07, 0x48, 0xff, 0xc7,
            0x45, 0x85, 0xc0,
        ]); // output next digit
        c.branch(Cond::Equal, write);
        c.emit(&[0x45, 0x39, 0xc8]); // remaining digits == scale?
        c.branch(Cond::NotEqual, integer);
        c.emit(&[0xc6, 0x07, b'.', 0x48, 0xff, 0xc7]);
        c.jump(integer);
        c.bind(write);
        offset(c, &[0x48, 0x8d, 0xb4, 0x24], OUT); // rsi=output start
        c.emit(&[0x48, 0x89, 0xfa, 0x48, 0x29, 0xf2]); // rdx=rdi-rsi
        offset(c, &[0x8b, 0xbc, 0x24], FD);
        c.call(self.write);
        c.jump(finish);

        c.bind(special);
        // Mantissa zero means infinity; otherwise NaN (sign irrelevant).
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Equal, infinity);
        c.string("NaN");
        c.jump(output);
        c.bind(infinity);
        offset(c, &[0x83, 0xbc, 0x24], SIGN);
        c.emit(&[0]);
        c.branch(Cond::NotEqual, negative_inf);
        c.string("inf");
        c.jump(output);
        c.bind(negative_inf);
        c.string("-inf");
        c.bind(output);
        offset(c, &[0x8b, 0xbc, 0x24], FD);
        self.string(c);
        c.bind(finish);
        offset(c, &[0x48, 0x81, 0xc4], STACK);
        c.emit(&[0xc3]);
    }
}

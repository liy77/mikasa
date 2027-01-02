//! Relocatable objects (COFF and ELF x86-64) of a program's functions, for C and
//! other linkers. The code is self-contained: a function that needs the runtime
//! (text, output, vectors) is refused, and a failed check traps.
use super::{Compiler, NativeResult, Target, Ty};
use crate::native_ir::Layout;
use mikasa_syntax::program::Program;

/// Each function but `main` becomes a symbol of its own name, called as C calls
/// it: up to four `int` or `bool` arguments and one such result.
pub fn compile_object(program: &Program, target: Target) -> NativeResult<Vec<u8>> {
    let layout = Layout::library(program)?;
    if !layout.top.is_empty() {
        return Err("an object holds functions only, without top-level statements".into());
    }
    let mut exports = Vec::new();
    for (i, def) in layout.functions.iter().enumerate() {
        if def.name == "main" {
            continue;
        }
        let plain = |ty: &Ty| matches!(ty, Ty::Int | Ty::Bool);
        let params = &layout.arg_types[def.arg_start..def.arg_start + def.params.len()];
        if params.len() > 4
            || !params.iter().all(plain)
            || !(plain(&def.result) || def.result == Ty::Unit)
        {
            return Err(format!(
                "`{}` cannot be exported: at most four int or bool parameters and one such result",
                def.name
            ));
        }
        exports.push((i, def.name.to_owned(), params.len()));
    }
    if exports.is_empty() {
        return Err("no function to export".into());
    }
    let mut c = Compiler::new(layout, target, false);
    let mut entries = Vec::new();
    for &(i, _, count) in &exports {
        let label = c.code.label();
        c.code.bind(label);
        thunk(&mut c, target, count, i);
        entries.push(label);
    }
    for i in 0..c.layout.functions.len() {
        let def = &c.layout.functions[i];
        let (name, params, body, arg_start, result) =
            (def.name, def.params, def.body, def.arg_start, def.result);
        c.function = name;
        c.scope = c.scopes.open(c.code.len(), Some(i));
        c.function(c.entries[i], params, body, arg_start, result)
            .map_err(|e| format!("in `{name}`: {e}"))?;
        c.code.end_frame();
        c.scopes.close(c.scope, c.code.len());
    }
    std::mem::take(&mut c.scopes).prune(&mut c.code, &c.entries, None);
    // Failed checks stop the process: there is no runtime to report them.
    c.code.bind(c.rt.arithmetic_error);
    c.code.bind(c.rt.stack_error);
    for label in c.rt.contract_labels() {
        c.code.bind(label);
    }
    c.code.emit(&[0x0f, 0x0b]); // ud2
    c.code.finish_pool()?;
    c.code.compact_branches()?;
    let symbols: Vec<(String, usize)> = exports
        .iter()
        .zip(&entries)
        .map(|((_, name, _), label)| (name.clone(), c.code.position(*label)))
        .collect();
    let text = c.code.link().map_err(|_| {
        "an exported function uses text, output, collections or raw allocation, which need the runtime"
            .to_owned()
    })?;
    Ok(match target {
        Target::WindowsX64 => coff(&text, &symbols),
        Target::LinuxX64 => elf(&text, &symbols),
    })
}

/// Saves what C expects kept, moves the arguments to where the function takes
/// them and calls it.
fn thunk(c: &mut Compiler, target: Target, count: usize, function: usize) {
    let code = &mut c.code;
    // rbx, rbp, rsi, rdi, r12 to r15.
    code.emit(&[
        0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
    ]);
    code.emit(&[0x45, 0x31, 0xff]); // r15 = 0: the caller's stack has no budget here
    let slots = count | 1; // keeps rsp aligned at the call
    code.emit(&[0x48, 0x83, 0xec, 8 * slots as u8]);
    let registers: [(u8, u8); 4] = match target {
        Target::WindowsX64 => [(0x48, 1), (0x48, 2), (0x4c, 0), (0x4c, 1)],
        Target::LinuxX64 => [(0x48, 7), (0x48, 6), (0x48, 2), (0x48, 1)],
    };
    let at = |i: usize| (8 * (slots - 1 - i)) as u8;
    for (i, &(rex, reg)) in registers.iter().take(count).enumerate() {
        code.emit(&[rex, 0x89, 0x44 | (reg << 3), 0x24, at(i)]);
    }
    match count {
        0 => {}
        1 => code.emit(&[0x48, 0x8b, 0x44, 0x24, at(0)]), // rax
        2 => {
            code.emit(&[0x48, 0x8b, 0x44, 0x24, at(0)]); // rax
            code.emit(&[0x48, 0x8b, 0x4c, 0x24, at(1)]); // rcx
        }
        _ => code.emit(&[0x4c, 0x8d, 0x44, 0x24, at(0)]), // r8 = the first slot
    }
    code.call(c.entries[function]);
    code.emit(&[0x48, 0x83, 0xc4, 8 * slots as u8]);
    code.emit(&[
        0x41, 0x5f, 0x41, 0x5e, 0x41, 0x5d, 0x41, 0x5c, 0x5f, 0x5e, 0x5d, 0x5b,
    ]);
    code.emit(&[0xc3]); // a bare return: there is no frame to leave
}

fn put(out: &mut Vec<u8>, values: &[(u64, usize)]) {
    for &(value, bytes) in values {
        out.extend_from_slice(&value.to_le_bytes()[..bytes]);
    }
}

fn coff(text: &[u8], symbols: &[(String, usize)]) -> Vec<u8> {
    const HEADERS: usize = 20 + 40;
    let mut out = Vec::new();
    let table = HEADERS + text.len();
    // File header: AMD64, one section, the symbol table after the code.
    put(&mut out, &[(0x8664, 2), (1, 2), (0, 4), (table as u64, 4)]);
    put(&mut out, &[(symbols.len() as u64, 4), (0, 2), (0, 2)]);
    out.extend_from_slice(b".text\0\0\0");
    put(
        &mut out,
        &[(0, 4), (0, 4), (text.len() as u64, 4), (HEADERS as u64, 4)],
    );
    // Code, executable, readable, aligned to 16 bytes.
    put(
        &mut out,
        &[(0, 4), (0, 4), (0, 2), (0, 2), (0x6050_0020, 4)],
    );
    out.extend_from_slice(text);
    let mut strings = Vec::new();
    for (name, value) in symbols {
        // Names live in the string table, whose offsets start after its size.
        put(&mut out, &[(0, 4), (4 + strings.len() as u64, 4)]);
        put(
            &mut out,
            &[(*value as u64, 4), (1, 2), (0x20, 2), (2, 1), (0, 1)],
        );
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
    }
    put(&mut out, &[(4 + strings.len() as u64, 4)]);
    out.extend_from_slice(&strings);
    out
}

fn elf(text: &[u8], symbols: &[(String, usize)]) -> Vec<u8> {
    const NAMES: &[u8] = b"\0.text\0.symtab\0.strtab\0.shstrtab\0.note.GNU-stack\0";
    let mut strings = vec![0];
    let mut table = vec![0; 24];
    for (name, value) in symbols {
        // Global function of section 1.
        put(
            &mut table,
            &[(strings.len() as u64, 4), (0x12, 1), (0, 1), (1, 2)],
        );
        put(&mut table, &[(*value as u64, 8), (0, 8)]);
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
    }
    let text_at = 64;
    let table_at = (text_at + text.len()).next_multiple_of(8);
    let strings_at = table_at + table.len();
    let names_at = strings_at + strings.len();
    let sections_at = (names_at + NAMES.len()).next_multiple_of(8);
    let mut out = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
    // Relocatable, x86-64.
    put(
        &mut out,
        &[
            (1, 2),
            (62, 2),
            (1, 4),
            (0, 8),
            (0, 8),
            (sections_at as u64, 8),
        ],
    );
    put(
        &mut out,
        &[(0, 4), (64, 2), (0, 2), (0, 2), (64, 2), (6, 2), (4, 2)],
    );
    out.extend_from_slice(text);
    out.resize(table_at, 0);
    out.extend_from_slice(&table);
    out.extend_from_slice(&strings);
    out.extend_from_slice(NAMES);
    out.resize(sections_at, 0);
    // name, type, flags, offset, size, link, info, alignment, entry size
    let mut section = |v: [u64; 9]| {
        put(
            &mut out,
            &[(v[0], 4), (v[1], 4), (v[2], 8), (0, 8), (v[3], 8)],
        );
        put(
            &mut out,
            &[(v[4], 8), (v[5], 4), (v[6], 4), (v[7], 8), (v[8], 8)],
        );
    };
    section([0; 9]);
    section([1, 1, 6, text_at as u64, text.len() as u64, 0, 0, 16, 0]);
    section([7, 2, 0, table_at as u64, table.len() as u64, 3, 1, 8, 24]);
    section([
        15,
        3,
        0,
        strings_at as u64,
        strings.len() as u64,
        0,
        0,
        1,
        0,
    ]);
    section([23, 3, 0, names_at as u64, NAMES.len() as u64, 0, 0, 1, 0]);
    section([33, 1, 0, names_at as u64, 0, 0, 0, 1, 0]);
    out
}

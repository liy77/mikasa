// Only converts byte buffers. The parser, encoders and verifier are the
// Mikasa standard library compiled through the Rust backend.
use std::cell::RefCell;
thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn put(byte: u8) {
    INPUT.with_borrow_mut(|s| s.push(byte));
}

#[no_mangle]
pub extern "C" fn assemble(bits: i32, params: i32, locals: i32) -> i32 {
    let data = INPUT.take();
    OUTPUT.with_borrow_mut(Vec::clear);
    let Ok(source) = std::str::from_utf8(&data) else {
        return -2;
    };
    let result = if bits == 0 {
        mikasa_asm::assemble_x64(source)
    } else if bits == -2 {
        mikasa_asm::assemble_arm64(source)
    } else if bits == -3 {
        mikasa_asm::assemble_arm32(source)
    } else if bits == -4 {
        mikasa_asm::assemble_riscv64(source)
    } else if (-12..=-6).contains(&bits) {
        let target =
            ["x86", "x64", "arm32", "thumb", "arm64", "rv32", "rv64"][(-bits - 6) as usize];
        mikasa_asm::assemble_target(target, source)
    } else if bits == -5 {
        mikasa_asm::assemble_component(source)
    } else if bits == -1 {
        mikasa_asm::assemble_wat(source)
    } else {
        mikasa_asm::assemble_wasm_fn(source, params.into(), locals.into(), bits.into())
    };
    match result {
        Ok(bytes) => {
            let length = bytes.len() as i32;
            OUTPUT.set(bytes);
            length
        }
        Err(n) => -(n as i32),
    }
}

#[no_mangle]
pub extern "C" fn byte_at(index: usize) -> i32 {
    OUTPUT.with_borrow(|bytes| bytes.get(index).copied().unwrap_or(-1) as i32)
}

// WAT accepts modules containing imports, start functions and arbitrary
// memory/table declarations. They can be downloaded but are never started here.
#[no_mangle]
pub extern "C" fn preview_safe() -> bool {
    use wasmparser::{Parser, Payload};
    OUTPUT.with_borrow(|bytes| {
        let wasm = bytes.iter().map(|b| *b as u8).collect::<Vec<_>>();
        if !Parser::is_core_wasm(&wasm) {
            return false;
        }
        for part in Parser::new(0).parse_all(&wasm) {
            match part {
                Ok(Payload::MemorySection(memories)) => {
                    if memories.count() > 1 {
                        return false;
                    }
                    for memory in memories {
                        let Ok(m) = memory else { return false };
                        if m.memory64 || m.shared || m.maximum.is_none_or(|max| max > 16) {
                            return false;
                        }
                    }
                }
                Ok(
                    Payload::ImportSection(_)
                    | Payload::TableSection(_)
                    | Payload::StartSection { .. },
                )
                | Err(_) => return false,
                _ => {}
            }
        }
        true
    })
}

// Count only the public interface. Nested module and component names are private.
#[no_mangle]
pub extern "C" fn component_count(exports: bool) -> i32 {
    use wasmparser::{Parser, Payload};
    OUTPUT.with_borrow(|bytes| {
        if bytes.get(..8) != Some(&[0, 97, 115, 109, 13, 0, 1, 0]) {
            return -1;
        }
        let wasm = bytes.iter().map(|b| *b as u8).collect::<Vec<_>>();
        let mut depth = 0;
        let mut count = 0;
        for part in Parser::new(0).parse_all(&wasm) {
            match part {
                Ok(Payload::ModuleSection { .. } | Payload::ComponentSection { .. }) => depth += 1,
                Ok(Payload::End(_)) if depth > 0 => depth -= 1,
                Ok(Payload::ComponentExportSection(section)) if depth == 0 && exports => {
                    count += section.count()
                }
                Ok(Payload::ComponentImportSection(section)) if depth == 0 && !exports => {
                    count += section.count()
                }
                Err(_) => return -1,
                _ => {}
            }
        }
        count as i32
    })
}

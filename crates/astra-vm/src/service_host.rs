//! The shared native service bank for other Mikasa runtimes.

use crate::native_ir::service::{Gateway, Op};

/// One process-wide byte bank and the services that use it.
#[derive(Default)]
pub struct ServiceHost(Gateway);

/// A blocking network call that may run while other threads use the host.
pub struct Detached(crate::native_services::Detached);
pub struct Finished(crate::native_services::Finished);

impl Detached {
    pub fn run(self) -> Finished {
        Finished(self.0.run())
    }
}

impl Finished {
    pub fn error(&self) -> Option<&str> {
        match &self.0 {
            crate::native_services::Finished::Failed(e) => Some(e),
            _ => None,
        }
    }
}

impl ServiceHost {
    pub fn detach(&mut self, op: i64, args: [i64; 4]) -> Option<Detached> {
        self.0.detach(op, args).map(Detached)
    }
    pub fn attach(&mut self, done: Finished) -> i64 {
        self.0.attach(done.0)
    }
    pub fn service(&mut self, op: i64, args: [i64; 4]) -> Result<i64, String> {
        self.0
            .invoke(Op::Service, &[op, args[0], args[1], args[2], args[3]])
    }
    pub fn get(&mut self, at: i64) -> Result<i64, String> {
        self.0.invoke(Op::Get, &[at])
    }
    pub fn set(&mut self, at: i64, value: i64) -> Result<(), String> {
        self.0.invoke(Op::Set, &[at, value]).map(drop)
    }
    pub fn copy(&mut self, to: i64, from: i64, len: i64) -> Result<(), String> {
        self.0.invoke(Op::Move, &[to, from, len]).map(drop)
    }
    pub fn fill(&mut self, at: i64, len: i64, value: i64) -> Result<(), String> {
        self.0.invoke(Op::Fill, &[at, len, value]).map(drop)
    }
    pub fn utf8(&mut self, at: i64, len: i64) -> Result<String, String> {
        let bytes = self.bytes(at, len)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| "Buffer: invalid UTF-8".into())
    }
    pub fn write(&mut self, at: i64, data: &[u8]) -> Result<(), String> {
        self.bytes(at, data.len() as i64)?.copy_from_slice(data);
        Ok(())
    }
    pub fn bytes(&mut self, at: i64, len: i64) -> Result<&mut [u8], String> {
        let bank = self.0.bank_mut();
        let start = usize::try_from(at).map_err(|_| "Buffer: invalid offset".to_owned())?;
        let len = usize::try_from(len).map_err(|_| "Buffer: invalid length".to_owned())?;
        let end = start
            .checked_add(len)
            .filter(|e| *e <= bank.len())
            .ok_or("Buffer: out of range")?;
        Ok(&mut bank[start..end])
    }
}

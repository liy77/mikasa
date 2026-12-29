//! Checked gateway shared by the tree-walker and Cranelift host.
//! All offsets are validated before slicing or copying.
#[path = "../../../../std/stream_host.rs"]
mod stream;
use super::Scalar;
use mikasa_syntax::capabilities::Capability;
use std::ops::Range;

pub(crate) const CAPACITY: usize = crate::native_services::BANK_SIZE;

#[repr(i32)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
    Service,
    Get,
    Set,
    Move,
    Fill,
    DecodeUtf8,
    Read,
    Write,
    Pairs,
    Unpairs,
}
impl Op {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "native_read" => Self::Read,
            "native_write" => Self::Write,
            "native_base64_pairs" => Self::Pairs,
            "native_base64_unpairs" => Self::Unpairs,
            "native_service" => Self::Service,
            "native_byte_get" => Self::Get,
            "native_byte_set" => Self::Set,
            "native_move" => Self::Move,
            "native_buffer_fill" => Self::Fill,
            "native_buffer_utf8" => Self::DecodeUtf8,
            _ => return None,
        })
    }

    #[cfg(feature = "jit")]
    pub(crate) fn from_id(id: i32) -> Option<Self> {
        Some(match id {
            0 => Self::Service,
            1 => Self::Get,
            2 => Self::Set,
            3 => Self::Move,
            4 => Self::Fill,
            5 => Self::DecodeUtf8,
            6 => Self::Read,
            7 => Self::Write,
            8 => Self::Pairs,
            9 => Self::Unpairs,
            _ => return None,
        })
    }

    pub(crate) fn arity(self) -> usize {
        match self {
            Self::Service => 5,
            Self::Pairs | Self::Unpairs => 4,
            Self::Read | Self::Write => 2,
            Self::Get => 1,
            Self::Set | Self::DecodeUtf8 => 2,
            Self::Move | Self::Fill => 3,
        }
    }

    pub(crate) fn result(self) -> Scalar {
        match self {
            Self::Read | Self::Unpairs | Self::Service | Self::Get => Scalar::Int,
            Self::DecodeUtf8 => Scalar::Str,
            _ => Scalar::Unit,
        }
    }

    pub(crate) fn capabilities(self) -> &'static [Capability] {
        use Capability::{Env, Fs, Io, Net, Process};
        match self {
            Self::Service => &[Io, Net, Fs, Env, Process],
            _ => &[Io],
        }
    }

    #[cfg(feature = "jit")]
    fn byte_cost(self, args: &[i64; 5], live: usize) -> usize {
        match self {
            Self::Service => match args[0] {
                crate::portable_host::FIRST..=crate::portable_host::LAST => 0,
                // Keep the old 1 MiB conservative base charge for metadata
                // calls; allocation/free and real scans still charge bytes.
                230 | 751 | 752 | 755 => crate::native_services::BANK_FLOOR,
                750 => live.max(usize::try_from(args[1]).unwrap_or(CAPACITY).min(CAPACITY)),
                _ => live,
            },
            Self::Read | Self::Write => usize::try_from(args[1]).unwrap_or(CAPACITY).min(CAPACITY),
            Self::Pairs | Self::Unpairs => {
                usize::try_from(args[2]).unwrap_or(CAPACITY).min(CAPACITY)
            }
            Self::DecodeUtf8 => usize::try_from(args[1]).unwrap_or(CAPACITY).min(CAPACITY),
            Self::Move => usize::try_from(args[2]).unwrap_or(CAPACITY).min(CAPACITY),
            Self::Fill => usize::try_from(args[1]).unwrap_or(CAPACITY).min(CAPACITY),
            _ => 1,
        }
    }
}

#[derive(Default)]
pub(crate) struct Gateway {
    pub(crate) portable: crate::portable_host::Session,
    bank: Option<Vec<u8>>,
    services: Option<crate::native_services::ServiceState>,
}

fn range(offset: i64, len: i64) -> Result<Range<usize>, String> {
    let bad = || "native byte-buffer range is out of bounds".to_owned();
    let start = usize::try_from(offset).map_err(|_| bad())?;
    let count = usize::try_from(len).map_err(|_| bad())?;
    let end = start
        .checked_add(count)
        .filter(|&n| n <= CAPACITY)
        .ok_or_else(bad)?;
    Ok(start..end)
}

fn byte(n: i64) -> Result<u8, String> {
    u8::try_from(n).map_err(|_| "native byte value must be in 0..=255".to_owned())
}

impl Gateway {
    #[cfg(feature = "jit")]
    pub(crate) fn byte_cost(&self, op: Op, args: &[i64; 5]) -> usize {
        let live = self
            .services
            .as_ref()
            .map(|state| state.bank_extent())
            .unwrap_or(crate::native_services::BANK_FLOOR);
        op.byte_cost(args, live)
    }

    pub(crate) fn detach(
        &mut self,
        op: i64,
        args: [i64; 4],
    ) -> Option<crate::native_services::Detached> {
        let bank = self.bank.as_ref()?;
        self.services.as_mut()?.detach(op, args, bank)
    }
    pub(crate) fn attach(&mut self, done: crate::native_services::Finished) -> i64 {
        self.services
            .get_or_insert_with(Default::default)
            .attach(done)
    }
    /// The whole byte bank, for runtimes that copy into it in bulk.
    pub(crate) fn bank_mut(&mut self) -> &mut [u8] {
        self.bank.get_or_insert_with(|| vec![0; CAPACITY])
    }
    pub(crate) fn decode_utf8(&mut self, offset: i64, len: i64) -> Result<String, String> {
        if len > 65536 {
            return Err("Buffer: UTF-8 conversion exceeds 65536 bytes".into());
        }
        let bytes = self.bank.get_or_insert_with(|| vec![0; CAPACITY]);
        let range = range(offset, len)?;
        std::str::from_utf8(&bytes[range])
            .map(str::to_owned)
            .map_err(|_| "Buffer: invalid UTF-8".into())
    }
    pub(crate) fn invoke(&mut self, op: Op, args: &[i64]) -> Result<i64, String> {
        if args.len() != op.arity() {
            return Err(format!(
                "native gateway operation expects {} arguments",
                op.arity()
            ));
        }
        if let (
            Op::Service,
            [op @ crate::portable_host::FIRST..=crate::portable_host::LAST, a, b, c, d],
        ) = (op, args)
        {
            return self.portable.call(*op, [*a, *b, *c, *d]);
        }
        let bank = self.bank.get_or_insert_with(|| vec![0; CAPACITY]);
        let [a, b, c, d, e] = std::array::from_fn(|i| args.get(i).copied().unwrap_or(0));
        match op {
            Op::Service => {
                self.services
                    .get_or_insert_with(Default::default)
                    .invoke(a, [b, c, d, e], bank)
            }
            Op::Read => stream::read(bank, a, b),
            Op::Write => stream::write(bank, a, b).map(|()| 0),
            Op::Pairs | Op::Unpairs => stream::pairs(bank, a, b, c, d, matches!(op, Op::Unpairs)),
            Op::DecodeUtf8 => Err("Buffer: string operation requires text result lane".into()),
            Op::Get => Ok(i64::from(bank[range(a, 1)?.start])),
            Op::Set => {
                let index = range(a, 1)?.start;
                bank[index] = byte(b)?;
                Ok(0)
            }
            Op::Move => {
                let dst = range(a, c)?;
                let src = range(b, c)?;
                bank.copy_within(src, dst.start);
                Ok(0)
            }
            Op::Fill => {
                let dst = range(a, b)?;
                bank[dst].fill(byte(c)?);
                Ok(0)
            }
        }
    }
}

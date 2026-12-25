//! Bounded i64 storage with explicit owner and borrow tokens. Safe Rust only;
//! a token is not a pointer, and copying one does not acquire another owner.
use std::collections::BTreeMap;

const INVALID: i64 = -1;
const DEAD: i64 = -2;
const KIND: i64 = -3;
const BUSY: i64 = -4;
const LIMIT: i64 = -5;
const OUTPUT: i64 = -6;
const MAX_OBJECTS: usize = 128;
const MAX_TOKENS: usize = 512;
const RC: i64 = 1;
const CELL: i64 = 2;
const REF_CELL: i64 = 3;
const BORROW: i64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Owner { object: i64, kind: i64 },
    Lease { object: i64, mutable: bool },
}

struct Object {
    value: i64,
    owners: usize,
    readers: usize,
    writer: bool,
}

#[derive(Default)]
pub(super) struct SharedIntState {
    next: i64,
    objects: BTreeMap<i64, Object>,
    tokens: BTreeMap<i64, Token>,
}

impl SharedIntState {
    fn allocate_token(&mut self) -> Result<i64, i64> {
        if self.tokens.len() >= MAX_TOKENS {
            return Err(LIMIT);
        }
        self.next = self.next.checked_add(1).ok_or(LIMIT)?;
        Ok(self.next)
    }

    fn resolve(&self, handle: i64, kind: i64) -> Result<Token, i64> {
        let token = self.tokens.get(&handle).copied().ok_or(DEAD)?;
        match token {
            Token::Owner { kind: actual, .. } if kind == actual => Ok(token),
            Token::Lease { .. } if kind == BORROW => Ok(token),
            _ => Err(KIND),
        }
    }

    fn object_id(token: Token) -> i64 {
        match token {
            Token::Owner { object, .. } | Token::Lease { object, .. } => object,
        }
    }

    fn buffer(bank: &mut [u8], offset: i64, capacity: i64) -> Result<&mut [u8], i64> {
        let offset = usize::try_from(offset).map_err(|_| OUTPUT)?;
        let capacity = usize::try_from(capacity).map_err(|_| OUTPUT)?;
        let end = offset.checked_add(capacity).ok_or(OUTPUT)?;
        if capacity < 8 {
            return Err(OUTPUT);
        }
        bank.get_mut(offset..end).map(|s| &mut s[..8]).ok_or(OUTPUT)
    }

    fn operation(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
        match op {
            // new(kind, value)
            1290 if c == 0 && d == 0 && matches!(a, RC | CELL | REF_CELL) => {
                if self.objects.len() >= MAX_OBJECTS {
                    return Err(LIMIT);
                }
                let id = self.allocate_token()?;
                self.objects.insert(
                    id,
                    Object {
                        value: b,
                        owners: 1,
                        readers: 0,
                        writer: false,
                    },
                );
                self.tokens.insert(
                    id,
                    Token::Owner {
                        object: id,
                        kind: a,
                    },
                );
                Ok(id)
            }
            // read_into(handle, kind, offset, capacity)
            1291 => {
                let token = self.resolve(a, b)?;
                if matches!(token, Token::Owner { kind: REF_CELL, .. }) {
                    return Err(KIND); // RefCell owners must first acquire a lease.
                }
                let value = self.objects.get(&Self::object_id(token)).ok_or(DEAD)?.value;
                Self::buffer(bank, c, d)?.copy_from_slice(&value.to_le_bytes());
                Ok(0)
            }
            // set(handle, kind, value)
            1292 if d == 0 => {
                let token = self.resolve(a, b)?;
                if !matches!(
                    token,
                    Token::Owner { kind: CELL, .. } | Token::Lease { mutable: true, .. }
                ) {
                    return Err(KIND);
                }
                self.objects
                    .get_mut(&Self::object_id(token))
                    .ok_or(DEAD)?
                    .value = c;
                Ok(0)
            }
            // Rc clone: the new owner is a distinct token.
            1293 if b == 0 && c == 0 && d == 0 => {
                let object = Self::object_id(self.resolve(a, RC)?);
                let owners = self
                    .objects
                    .get(&object)
                    .ok_or(DEAD)?
                    .owners
                    .checked_add(1)
                    .ok_or(LIMIT)?;
                let id = self.allocate_token()?;
                self.objects.get_mut(&object).ok_or(DEAD)?.owners = owners;
                self.tokens.insert(id, Token::Owner { object, kind: RC });
                Ok(id)
            }
            // Rc strong count, positive on success.
            1294 if b == 0 && c == 0 && d == 0 => {
                let object = Self::object_id(self.resolve(a, RC)?);
                Ok(self.objects.get(&object).ok_or(DEAD)?.owners as i64)
            }
            // close(handle, kind); copied handles lose access together.
            1295 if c == 0 && d == 0 => {
                let token = self.resolve(a, b)?;
                let object = Self::object_id(token);
                let state = self.objects.get_mut(&object).ok_or(DEAD)?;
                match token {
                    Token::Owner { .. } => {
                        if state.writer || state.readers != 0 {
                            return Err(BUSY);
                        }
                        state.owners = state.owners.checked_sub(1).ok_or(INVALID)?;
                    }
                    Token::Lease { mutable: false, .. } => {
                        state.readers = state.readers.checked_sub(1).ok_or(INVALID)?;
                    }
                    Token::Lease { mutable: true, .. } => {
                        if !state.writer {
                            return Err(INVALID);
                        }
                        state.writer = false;
                    }
                }
                let drop_object = state.owners == 0;
                self.tokens.remove(&a);
                if drop_object {
                    self.objects.remove(&object);
                }
                Ok(0)
            }
            // borrow RefCell owner, mode 0=shared, 1=unique mutable.
            1296 if c == 0 && d == 0 && matches!(b, 0 | 1) => {
                let object = Self::object_id(self.resolve(a, REF_CELL)?);
                let value = self.objects.get(&object).ok_or(DEAD)?;
                if value.writer || (b == 1 && value.readers != 0) {
                    return Err(BUSY);
                }
                let readers = value.readers.checked_add(1).ok_or(LIMIT)?;
                let id = self.allocate_token()?;
                let value = self.objects.get_mut(&object).ok_or(DEAD)?;
                if b == 1 {
                    value.writer = true;
                } else {
                    value.readers = readers;
                }
                self.tokens.insert(
                    id,
                    Token::Lease {
                        object,
                        mutable: b == 1,
                    },
                );
                Ok(id)
            }
            // status(handle,kind)
            1297 if c == 0 && d == 0 => {
                self.resolve(a, b)?;
                Ok(0)
            }
            // cell replace(handle, new value, output offset, capacity)
            1298 => {
                let object = Self::object_id(self.resolve(a, CELL)?);
                let output = Self::buffer(bank, c, d)?;
                let state = self.objects.get_mut(&object).ok_or(DEAD)?;
                output.copy_from_slice(&state.value.to_le_bytes());
                state.value = b;
                Ok(0)
            }
            _ => Err(INVALID),
        }
    }

    pub(super) fn invoke(&mut self, op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
        self.operation(op, args, bank).unwrap_or_else(|e| e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(s: &mut SharedIntState, op: i64, args: [i64; 4]) -> i64 {
        s.invoke(op, args, &mut [0u8; 16])
    }

    #[test]
    fn explicit_owner_tokens_are_not_copy_counts() {
        let mut s = SharedIntState::default();
        let h = call(&mut s, 1290, [RC, i64::MIN, 0, 0]);
        let h2 = call(&mut s, 1293, [h, 0, 0, 0]);
        assert_ne!(h, h2);
        assert_eq!(call(&mut s, 1294, [h, 0, 0, 0]), 2);
        assert_eq!(call(&mut s, 1295, [h, RC, 0, 0]), 0);
        assert_eq!(call(&mut s, 1295, [h, RC, 0, 0]), DEAD);
        assert_eq!(call(&mut s, 1294, [h2, 0, 0, 0]), 1);
        let mut bank = [0u8; 16];
        assert_eq!(s.invoke(1291, [h2, RC, 8, 8], &mut bank), 0);
        assert_eq!(i64::from_le_bytes(bank[8..].try_into().unwrap()), i64::MIN);
        assert_eq!(call(&mut s, 1295, [h2, RC, 0, 0]), 0);
        assert!(s.objects.is_empty());
        let h3 = call(&mut s, 1290, [RC, 0, 0, 0]);
        assert!(h3 > h2);
    }

    #[test]
    fn checked_borrow_lifecycle_and_copy_aliases() {
        let mut s = SharedIntState::default();
        let h = call(&mut s, 1290, [REF_CELL, 1, 0, 0]);
        let r = call(&mut s, 1296, [h, 0, 0, 0]);
        let r2 = call(&mut s, 1296, [h, 0, 0, 0]);
        assert_eq!(call(&mut s, 1296, [h, 1, 0, 0]), BUSY);
        assert_eq!(call(&mut s, 1292, [r, BORROW, 42, 0]), KIND);
        assert_eq!(call(&mut s, 1295, [h, REF_CELL, 0, 0]), BUSY);
        assert_eq!(call(&mut s, 1295, [r, BORROW, 0, 0]), 0);
        assert_eq!(call(&mut s, 1295, [r, BORROW, 0, 0]), DEAD);
        assert_eq!(call(&mut s, 1296, [h, 1, 0, 0]), BUSY);
        assert_eq!(call(&mut s, 1295, [r2, BORROW, 0, 0]), 0);
        let w = call(&mut s, 1296, [h, 1, 0, 0]);
        assert_eq!(call(&mut s, 1296, [h, 0, 0, 0]), BUSY);
        assert_eq!(call(&mut s, 1292, [w, BORROW, 42, 0]), 0);
        assert_eq!(call(&mut s, 1295, [w, BORROW, 0, 0]), 0);
        assert_eq!(call(&mut s, 1292, [w, BORROW, 9, 0]), DEAD);
        let r3 = call(&mut s, 1296, [h, 0, 0, 0]);
        let mut bank = [0u8; 16];
        assert_eq!(s.invoke(1291, [r3, BORROW, 0, 8], &mut bank), 0);
        assert_eq!(i64::from_le_bytes(bank[..8].try_into().unwrap()), 42);
        assert_eq!(call(&mut s, 1295, [r3, BORROW, 0, 0]), 0);
        assert_eq!(call(&mut s, 1295, [h, REF_CELL, 0, 0]), 0);
        assert!(s.objects.is_empty());
    }

    #[test]
    fn cell_replace_validates_output_before_mutation_and_limits_are_bounded() {
        let mut s = SharedIntState::default();
        let h = call(&mut s, 1290, [CELL, i64::MAX, 0, 0]);
        let mut bank = [0u8; 16];
        assert_eq!(s.invoke(1298, [h, 42, 8, 7], &mut bank), OUTPUT);
        assert_eq!(s.invoke(1298, [h, 42, 8, 8], &mut bank), 0);
        assert_eq!(i64::from_le_bytes(bank[8..].try_into().unwrap()), i64::MAX);
        assert_eq!(s.invoke(1291, [h, CELL, 0, 8], &mut bank), 0);
        assert_eq!(i64::from_le_bytes(bank[..8].try_into().unwrap()), 42);
        for _ in 1..MAX_OBJECTS {
            assert!(call(&mut s, 1290, [CELL, 0, 0, 0]) > 0);
        }
        assert_eq!(call(&mut s, 1290, [CELL, 0, 0, 0]), LIMIT);
        let mut s = SharedIntState::default();
        let h = call(&mut s, 1290, [RC, 0, 0, 0]);
        for _ in 1..MAX_TOKENS {
            assert!(call(&mut s, 1293, [h, 0, 0, 0]) > 0);
        }
        assert_eq!(call(&mut s, 1293, [h, 0, 0, 0]), LIMIT);
        assert_eq!(call(&mut s, 1294, [h, 0, 0, 0]), MAX_TOKENS as i64);
        s.next = i64::MAX;
        assert_eq!(call(&mut s, 1295, [h, RC, 0, 0]), 0);
        assert_eq!(call(&mut s, 1290, [CELL, 0, 0, 0]), LIMIT);
    }
}

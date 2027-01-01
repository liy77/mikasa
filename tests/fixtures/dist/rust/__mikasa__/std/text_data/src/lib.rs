#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]


// Bounded, deterministic text and integer collection helpers shared by both hosts.
mod implementation {
    #![forbid(unsafe_code)]

    use std::collections::BTreeSet;

    pub(crate) const MAX_TEXT_BYTES: usize = 65_536;
    pub(crate) const MAX_ITEMS: usize = 65_536;

    fn check_text(input: &str) -> Result<(), String> {
        if input.len() > MAX_TEXT_BYTES {
            return Err("text_data: text exceeds 65536 UTF-8 bytes".into());
        }
        Ok(())
    }

    /// Count Unicode scalars, not bytes or grapheme clusters.
    pub fn scalar_count(input: &str) -> Result<i64, String> {
        check_text(input)?;
        Ok(input.chars().count() as i64)
    }

    /// Copy a half-open interval of Unicode-scalar indices.
    pub fn scalar_slice(input: &str, start: i64, end: i64) -> Result<String, String> {
        check_text(input)?;
        let invalid = || "text_data: scalar interval is out of range".to_string();
        let start = usize::try_from(start).map_err(|_| invalid())?;
        let end = usize::try_from(end).map_err(|_| invalid())?;
        if end < start || end > input.len() {
            return Err(invalid());
        }
        let mut offsets = input
            .char_indices()
            .map(|(offset, _)| offset)
            .chain(std::iter::once(input.len()));
        let first = offsets.nth(start).ok_or_else(invalid)?;
        let after_last = if start == end {
            first
        } else {
            offsets.nth(end - start - 1).ok_or_else(invalid)?
        };
        Ok(input[first..after_last].to_owned())
    }

    pub fn utf8_to_bytes(input: &str) -> Result<Vec<i64>, String> {
        check_text(input)?;
        Ok(input.bytes().map(i64::from).collect())
    }

    pub fn utf8_from_bytes(input: Vec<i64>) -> Result<String, String> {
        if input.len() > MAX_TEXT_BYTES {
            return Err("text_data: byte vector exceeds 65536 items".into());
        }
        let bytes: Vec<u8> = input
            .into_iter()
            .map(|item| u8::try_from(item).map_err(|_| "text_data: byte must be in 0..=255"))
            .collect::<Result<_, _>>()?;
        String::from_utf8(bytes).map_err(|err| {
            format!(
                "text_data: invalid UTF-8 at byte {}",
                err.utf8_error().valid_up_to()
            )
        })
    }

    /// Keep the first occurrence of every integer in encounter order.
    pub fn stable_unique_ints(mut input: Vec<i64>) -> Result<Vec<i64>, String> {
        if input.len() > MAX_ITEMS {
            return Err("text_data: integer vector exceeds 65536 items".into());
        }
        let mut seen = BTreeSet::new();
        input.retain(|item| seen.insert(*item));
        Ok(input)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn scalar_bounds_and_roundtrip_with_nul() {
            let text = "é🦀e\u{301}\0";
            assert_eq!(scalar_count(text).unwrap(), 5);
            assert_eq!(scalar_slice(text, 1, 3).unwrap(), "🦀e");
            assert_eq!(scalar_slice(text, 5, 5).unwrap(), "");
            assert_eq!(scalar_slice("", 0, 0).unwrap(), "");
            for (start, end) in [(-1, 0), (1, 0), (6, 6), (0, 6), (i64::MAX, i64::MAX)] {
                assert!(scalar_slice(text, start, end).is_err());
            }
            assert_eq!(utf8_from_bytes(utf8_to_bytes(text).unwrap()).unwrap(), text);
        }

        #[test]
        fn malformed_sequences_are_never_replaced() {
            for bytes in [
                vec![0xf0, 0x9f],
                vec![0xc0, 0xaf],
                vec![0xed, 0xa0, 0x80],
                vec![0xf4, 0x90, 0x80, 0x80],
            ] {
                assert!(utf8_from_bytes(bytes).unwrap_err().contains("byte 0"));
            }
            assert!(utf8_from_bytes(vec![65, 0xff])
                .unwrap_err()
                .contains("byte 1"));
            for value in [-1, 256, i64::MAX] {
                assert!(utf8_from_bytes(vec![value])
                    .unwrap_err()
                    .contains("0..=255"));
            }
        }

        #[test]
        fn input_caps_and_order_are_deterministic() {
            let text = "x".repeat(MAX_TEXT_BYTES + 1);
            assert!(scalar_count(&text).is_err());
            assert!(scalar_slice(&text, 0, 0).is_err());
            assert!(utf8_to_bytes(&text).is_err());
            assert!(utf8_from_bytes(vec![0; MAX_TEXT_BYTES + 1]).is_err());
            assert!(stable_unique_ints(vec![0; MAX_ITEMS + 1]).is_err());
            assert_eq!(
                stable_unique_ints(vec![3, -1, 3, 0, -1]).unwrap(),
                [3, -1, 0]
            );
            assert_eq!(stable_unique_ints(vec![9; MAX_ITEMS]).unwrap(), [9]);
        }
    }
}

pub use implementation::{
    scalar_count, scalar_slice, stable_unique_ints, utf8_from_bytes, utf8_to_bytes,
};
pub(crate) use implementation::{MAX_ITEMS, MAX_TEXT_BYTES};


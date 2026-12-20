# Direct-native `text_data::utf8_from_bytes`

This operation is supported by the standalone native CLI with a named
`text_data` import, without a provider or interpreter. It preserves the Rust/VM
`Result<String, String>` and the exact byte offset rather than substituting
lossy text. The bundled native module is not supported by source-lock builds.
The checked caller and runtime enforce the following requirements.

1. Verify the source owns a `Vec<int>` and enforce the 65,536 item limit before
   scanning or allocating. Check every element lies in 0..=255 before validating
   UTF-8, even when a lower offset is malformed. This preserves
   `text_data.rs` error precedence.
2. Validate UTF-8 using the same rules as `utf8_bytes_first_invalid`. Report
   the start of the first malformed scalar (including a truncated sequence)
   as the zero-based UTF-8 byte offset. Never substitute a replacement character.
3. Materialize a string only on success. A sealed native operation accepts a
   checked integer vector and reads its bounded length/elements via the existing
   vector layout checks. Reserve the complete descriptor and payload in the bounded
   UTF-8 arena before copying a byte. The input owner is consumed as the API
   promises, and neither a mutable partial string nor a vector address reaches
   source code.
4. A native-only string error lane is needed for
   `text_data: invalid UTF-8 at byte N`. Build the bounded decimal suffix with
   checked integer arithmetic and a measured allocation. Store only an opaque
   immutable string handle in the private Result backing; never expose handle bits
   via indexing or conversions. Preserve the existing size and byte-range
   diagnostics and no-success-payload behavior on every error.

Proof targets: the same authored program in Rust, VM, JIT, Windows PE, Linux
ELF; empty/NUL and mixed-width round trips; exact cap ±1; leading/late invalid
bytes, bad continuations, truncation, overlong encodings, surrogates, out-of-range
values, and a malformed byte earlier than a later non-byte integer. Assert error
messages and offsets, failed construction cannot leak a partial string, and the
first invalid unwrap stops execution.

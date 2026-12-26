# Post-quantum key establishment

[Português (Brasil)](../pt-br/pqc-quickstart.md)

Use the `pqc` module to exercise the **ML-KEM-768** key-encapsulation mechanism specified in [NIST FIPS 203](https://csrc.nist.gov/pubs/fips/203/final). It calls the existing pinned AWS-LC-RS provider; Mikasa does not implement the cryptographic algorithm itself. Using the standardized algorithm is not a claim that this SDK build or provider configuration is FIPS validated.

ML-KEM establishes a shared secret. It does not encrypt a file or application message, sign anything, authenticate the peer or public key, or create a secure channel on its own. A completed decapsulation is not proof that the key or ciphertext came from the intended peer. For production, use an established authenticated protocol and independently establish key identity. This quickstart is a local API exercise only.

## Try a local key establishment

Use the Mikasa and Astra binaries from the same revision as this guide, built with the bundled provider. An older CLI that does not recognize `pqc` needs a matching SDK; do not replace the import with legacy cryptography or a hand-written algorithm. `mikasa run --backend rust` exercises the generated Rust route when Cargo is available.

For the Windows x64 generated-Rust build, have Cargo and the MSVC C/C++ Build Tools. The x86-64 build can use the provider’s bundled NASM objects when local NASM is unavailable. See the [provider’s Windows requirements](https://aws.github.io/aws-lc-rs/requirements/windows.html) for other build configurations. A compatible prebuilt Astra can run the source VM example without Cargo.

[ml-kem-768.mika](../../examples/mikasa/ml-kem-768.mika)

```mika
import { keygen, public_key, export_public_key, import_public_key, encapsulate, decapsulate, derive_key_bytes } from @pqc

func main() {
    recipient = keygen().unwrap()
    recipient_public = public_key(&recipient).unwrap()
    public_wire = export_public_key(&recipient_public).unwrap()
    sender_key = import_public_key(public_wire).unwrap()
    outgoing = encapsulate(&sender_key).unwrap()
    label = "mikasa-local-example"
    sender_bytes = derive_key_bytes(&outgoing.1, label).unwrap()
    receiver_secret = decapsulate(&recipient, outgoing.0).unwrap()
    receiver_bytes = derive_key_bytes(&receiver_secret, label).unwrap()
    println("ML-KEM-768 exchange complete")
}
```

```sh
astra run examples/mikasa/ml-kem-768.mika
mikasa run --backend rust examples/mikasa/ml-kem-768.mika
```

Expected output: `ML-KEM-768 exchange complete`.

## API calls used here

| Call | Result on success |
| --- | --- |
| `keygen()` | Create a recipient private key. |
| `public_key(&private)` | Get the corresponding public-key handle. |
| `export_public_key(&public) / import_public_key(bytes)` | Move only the public-key bytes across the API boundary. |
| `encapsulate(&public)` | Return the ciphertext and an opaque sender secret. |
| `decapsulate(&private, ciphertext)` | Return the opaque recipient secret. |
| `derive_key_bytes(&secret, context)` | Return 32 sensitive derived bytes. |

## Handle keys, ciphertext and errors

Only the public key (1,184 bytes) and the encapsulated key ciphertext (1,088 bytes) travel between peers. They are represented as `Vec<i64>` with integers from 0 to 255, not as Unicode text. Preserve their bytes exactly. Inputs outside the expected shape are errors, not permission to retry using an older algorithm.

Private keys and raw shared secrets are opaque handles, not wire data. The sample prints only a completion message, not proof of authentication or secret equality. The module does not provide direct extraction of the raw KEM secret, key persistence, signing, encryption or a protocol construction API.

If your established protocol can use this interface, `derive_key_bytes(&secret, context)` uses the provider's HKDF-SHA-256 with the module's fixed domain separator and a 1–128 byte UTF-8 context. Both sides must agree on the exact context; different purposes should have different agreed labels. The result is 32 bytes of secret key material, not a public fingerprint. These bytes live in an ordinary caller-managed vector: do not log, transmit or assume they are wiped from memory.

Interoperability: the public key and ciphertext use the standard ML-KEM-768 wire format. The application derivation is Mikasa-specific: AWS-LC HKDF-SHA-256 with empty salt, and `info` equal to the ASCII bytes `mikasa:pqc:ml-kem-768:key-derivation:v1`, one NUL byte, then the exact UTF-8 context bytes. The same shared secret and context always produce the same 32 application key bytes. A peer using this derivation must use the same parameters.

This fixed local example uses `unwrap()` to keep the steps readable. In application code branch on `Result`; for example, handle `pqc_invalid_public_key`, `pqc_invalid_ciphertext` and `pqc_invalid_context` without dumping input bytes, and stop the operation if the provider returns an error.

## Backend support

| Backend | Availability |
| --- | --- |
| Mikasa generated Rust | Supported with the matching SDK and Rust toolchain. |
| Astra ordinary source VM | Supported via astra run on plain .mika. |
| Explicit hosted machine-code AOT | [Closed ML-KEM-768 profile](astra-hosted-native-pqc.md), with `--allow-ml-kem768`; a restricted source plan and opaque derived-key handles, not the ordinary byte-vector API. |
| Explicit hosted JIT | [Closed JIT profile](astra-jit-pqc.md), with `--allow-ml-kem768`; same restricted source plan. |
| Astra artifacts, standalone AOT, ordinary JIT, checked ownership, guarded or deterministic test mode | Not supported by the ordinary PQC API. No alternative provider or backend is selected. |

This first version does not model the provider’s randomness source in `#[needs(...)]`. Annotated callers still reject this module; do not weaken a project’s effect requirements to work around that.

[NIST guidance on key-encapsulation mechanisms](https://csrc.nist.gov/pubs/sp/800/227/final).

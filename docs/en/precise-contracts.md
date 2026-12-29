# Contracts and generated Rust

With `syntax = "rust"`, use contracts on synchronous scalar functions. Write side-effect-free Rust expressions in the clauses. The compiler checks `requires` on entry and `ensures` on every normal return, including early returns. A `ghost` binding captures an entry value for use in the contract. The function body cannot read that binding.

```mikasa
func i64 step(n: i64)
    requires { n >= 0 && n <= 100 }
    ghost { before = n }
    ensures { result >= before && result <= 100 }
{
    if n == 100 { return n }
    return n + 1
}
```

Generated Rust emits Rust assertions that remain active in release builds. Avoid costly work inside contracts. The optimizer may remove redundant checks.

## Incremental builds

The compiler reuses translations when the source, compiler stamp and generated output still match. Files that may depend on external paths go through translation again. Cargo still checks dependencies.

The optional `development_profile` key in `properties.kson` selects a Cargo profile for development builds. Release builds keep using `profile`. Use the same profile for both if the application relies on LTO to eliminate references to absent libraries. Set `CFORGE_CHECK=1` to check targets without linking an executable.

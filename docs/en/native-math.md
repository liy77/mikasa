# @math: native numerical kernels

[Português (Brasil)](../pt-br/native-math.md)

Import named functions from the reserved `@math` library. This is Astra-native numerical computation, not Rust transpilation. Scalar f64/f32 functions use the common runtime's host math facilities; bulk kernels execute a whole vector or matrix per gateway call. The f32 lane stores actual binary32 words, accumulates in f64, and rounds the returned result or stored elements to f32. The existing JIT scalar ABI widens f32 values internally; these math boundary conversions explicitly round to binary32.

## Example

```mika
import { math_write, math_dot, math_norm, math_sqrt } from @math

func main() {
    math_write(0,3.0)
    math_write(8,4.0)
    println(math_dot(0,2,0) == 25.0)
    println(math_norm(0,2) == math_sqrt(25.0))
}
```

Both lines are true. The larger [native math example](../../examples/native/math.mika) covers scalar, signed zero, statistics, matrices, FFT, and binary32.

Execute with `astra run FILE.mika`, `astra run --owned FILE.mika`, `astra jit FILE.mika` (Cranelift feature) or `astra native-services FILE.mika` (real PE/ELF guest with native broker). Bulk calls use the [shared 1 MiB byte bank](native_services_buffer.md). Service-dependent AOT uses the broker, not a freestanding executable; no interpreter fallback is used. The general service gateway is host-effectful and unavailable in Pure/guarded execution. Constants, bit conversions and plain arithmetic have no gateway effect by themselves.

## Scalar functions

Each following name has a second form ending in `_f32`, with the same signature shape but f32 in place of f64. Scalar calculations follow IEEE floating-point domain behavior (e.g. sqrt of a negative number yields NaN, overflow can yield infinity). Do not use float bit patterns as status codes.

| Function names | Arguments and result |
| --- | --- |
| math_pi, math_tau, math_e | () -> f64 |
| math_abs, math_sqrt, math_cbrt | (x: f64) -> f64 |
| math_sin, math_cos, math_tan, math_asin, math_acos, math_atan | (x: f64) -> f64, radians |
| math_exp, math_exp2, math_ln, math_log2, math_log10 | (x: f64) -> f64 |
| math_floor, math_ceil, math_round, math_trunc | (x: f64) -> f64; round ties away from zero |
| math_sinh, math_cosh, math_tanh, math_expm1, math_log1p | (x: f64) -> f64 |
| math_pow, math_atan2, math_hypot, math_log | (x: f64, y: f64) -> f64; atan2(y-coordinate,x-coordinate) uses first then second argument; log uses second argument as base |
| math_lerp | (a: f64, b: f64, t: f64) -> f64; extrapolation is allowed |

## Typed storage

| Name | Signature |
| --- | --- |
| math_bits | (x: f64) -> int |
| math_from_bits | (bits: int) -> f64 |
| math_bits_f32 | (x: f32) -> int (zero-extended 32-bit word) |
| math_from_bits_f32 | (bits: int) -> f32 (low 32 bits used) |
| math_write / math_write_f32 | (offset: int, x: f64 / f32) -> void |
| math_read / math_read_f32 | (offset: int) -> f64 / f32 |

These are bit-preserving conversions, not numerical casts. Bank storage is little-endian IEEE binary64 (8 bytes per value) or binary32 (4 bytes). Offsets are byte offsets, lengths below count elements. Allocate disjoint regions deliberately; no guest pointer is exposed. Signed zero is preserved. Binary32 NaN payload fidelity is not guaranteed when passing through the VM/JIT widened scalar representation. Output ranges are validated before writing and input/output overlap is safe for all bulk kernels (inputs are snapshotted before output).

## Vector reductions

All names below also have `_f32` forms returning f32 and reading binary32 input. All binary vectors must have the same length. Bulk input values must be finite; invalid ranges or domains trap.

| Names | Signature and definition |
| --- | --- |
| math_sum | (offset: int, length: int) -> f64; compensated sum |
| math_mean | (offset, length) -> f64; arithmetic mean |
| math_variance, math_sample_variance | (offset, length) -> f64; population N or sample N-1 denominator |
| math_stddev | (offset, length) -> f64; population standard deviation |
| math_min, math_max | (offset, length) -> f64 |
| math_norm | (offset, length) -> f64; Euclidean L2 norm |
| math_dot | (offset, length, other: int) -> f64; compensated dot |
| math_distance | (offset, length, other) -> f64; Euclidean distance |
| math_cosine_similarity | (offset, length, other) -> f64; nonzero norms required |
| math_covariance | (offset, length, other) -> f64; population covariance |

Sum, dot, norm and distance accept length zero and return zero. Mean, variance, standard deviation, min, max, covariance and cosine similarity require at least one element; sample variance requires at least two. Scaled norm avoids gratuitous overflow from squaring large numbers; compensated summation improves cancellation behavior but is not arbitrary precision. Extremely large intermediate differences/products can still overflow.

## Vector transformations

Build a 32-byte descriptor with `math_vector_descriptor(desc: int, left: int, right: int, output: int, length: int) -> void`. It contains four little-endian i64 words at +0/+8/+16/+24. For scaling, use `math_scale_descriptor(desc: int, input: int, scale: f64, output: int, length: int) -> void` (or math_scale_descriptor_f32 with f32 scale), which encodes scale bits in the right field. For normalization set right to 0. The following functions take (desc: int) -> int and return the element count written; every name has an `_f32` counterpart using binary32:

- math_vector_add, math_vector_sub, math_vector_mul, math_vector_div: elementwise.
- math_vector_scale: multiply each element by scalar.
- math_vector_normalize: divide by L2 norm; zero vector traps; scale-first normalization also works when the mathematical norm exceeds f64 range.

Inputs must be finite; IEEE operations such as division by zero may produce nonfinite output.

## Matrices and FFT

`math_matrix_descriptor(desc: int, left: int, right: int, output: int, rows: int, inner: int, cols: int) -> void` writes six i64 words (48 bytes). Matrices are dense row-major arrays. `math_matmul(desc: int) -> int` multiplies rows × inner and inner × cols and returns rows × cols. Matrix-vector multiplication is the same operation with cols=1. Dimensions must be positive, ranges must fit the bank, and rows × inner × cols cannot exceed 16,777,216. The contiguous inner-output loop improves locality and offers compiler vectorization opportunities without a BLAS or GPU dependency.

`math_transpose(input: int, output: int, rows: int, cols: int) -> int` writes cols × rows in row-major order and returns the element count. `math_fft(input: int, output: int, length: int, inverse: int) -> int` computes radix-2 complex FFT on interleaved [re0,im0,re1,im1,...] words. Length counts complex samples, must be a power of two in 1..32768; inverse=0 performs forward transform, inverse=1 inverse with 1/N scaling. It returns the number of complex samples written. These functions have `_f32` equivalents. No implicit padding is performed.

## Failures and performance

Invalid offsets, dimensions, descriptor sizes, length arithmetic or unsupported domain arguments produce runtime errors/traps, not negative status codes or partial writes. Pure scalar IEEE domain errors return IEEE values instead. The bank and bounded working allocations limit storage; there is no general Vec<f64> ABI, SIMD guarantee, complex type, arbitrary-size BLAS, GPU acceleration, or automatic threading. Bulk kernels are O(N) for vector operations, O(rows × inner × cols) for multiplication and O(N log N) for FFT. JIT/AOT performance depends on host CPU, compiler profile, data sizes and gateway overhead; scalar AOT service calls may be dominated by broker overhead. Prefer one batched operation rather than scalar gateway calls in an inner loop.

Local optimized kernel measurement using `rustc --edition=2021 -O scripts/native_math_benchmark.rs`: Ryzen 7 5700G, Windows, Rust 1.95.0, one thread; medians after three warmups: f64 65,536-element dot 0.902 ms (31 samples), f64 128 × 128 matrix multiplication 0.679 ms (21), and f64 16,384-complex-sample FFT 0.710 ms (21). This includes kernel validation and in-bank data movement but excludes program compilation, VM/JIT and AOT broker transport. This is a local observation, not a performance guarantee.

See [native services](native-services.md) and [native_buffer](native_services_buffer.md).

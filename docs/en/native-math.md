# @math: native numerical kernels

[Português (Brasil)](../pt-br/native-math.md)

Import named functions from the reserved `@math` library. Scalar f64/f32 functions use the common runtime's host math facilities; bulk kernels execute a whole vector or matrix per gateway call. The f32 lane stores actual binary32 words, accumulates in f64, and rounds the returned result or stored elements to f32. The existing JIT scalar ABI widens f32 values internally; these math boundary conversions explicitly round to binary32.

## Standalone geometry for 3D applications

The fixed-size value classes below require no GPU, Buffer, math broker or Rust
transpilation. Import only these names for a standalone x86-64 executable.
The same classes and algorithms also transpile to Rust, with Rust providing only the exact bit conversions. Mixing names with existing service-based math still selects the hosted Astra route.

```mika
import { Vec3F64, QuaternionF64, transform_point_f64 } from @math

func main() {
    point = Vec3F64::new(1.0, 2.0, 3.0)
    scale = Vec3F64::new(2.0, 2.0, 2.0)
    rotation = QuaternionF64::new(0.0, 0.0, 1.0, 0.0)
    origin = Vec3F64::new(10.0, 10.0, 10.0)
    result = transform_point_f64(point, scale, rotation, origin)
    println(result.valid() && result.x() == 8.0 && result.y() == 6.0 && result.z() == 16.0)
}
```

- **Vec3F64:** new(x,y,z), invalid(), valid(), x(), y(), z(), add, sub,
  scaled, hadamard, cross, dot, length, distance, normalized, reflected, lerp.
- **QuaternionF64:** new(x,y,z,w), invalid(), identity(), valid(), x(), y(), z(),
  w(), normalized, conjugate, multiply, rotate, from_axis_half_angle(axis,sine,cosine).
- **geometry_f64_from_bits(bits), geometry_f64_bits(value):** exact binary64 interchange, including sign, subnormals and NaN.
- **transform_point_f64(point,scale,rotation,translation):** component-wise scale,
  then rotation, then translation, with right-handed column-vector convention.

Quaternion multiplication is ordered: q.multiply(r) applies r before q when
both are unit rotations. The rotate method normalizes its quaternion before
rotating. from_axis_half_angle accepts precomputed sine and cosine of the half-angle,
not an angle in radians; it normalizes that pair and the axis.

All components store exact binary64 words in fixed-size value records. Do not
edit the backing fields; use the class methods. Constructors and vector-returning
operations reject NaN/infinity and return invalid values on nonfinite results.
Normalization rejects zero length, uses max-component scaling to avoid squaring
large or tiny values, and a fixed Newton iteration on the scaled sum. Invalid
values have zero components; always inspect valid() rather than using zero as a
sentinel. Scalar dot/length return IEEE values (NaN for invalid inputs,
infinity on overflow). Distance returns NaN if a component difference is
nonfinite. Intermediate overflow in extreme cross, reflect or rotate
can invalidate an otherwise representable mathematical result. Lerp accepts
finite extrapolation t. There is no claim of exact rounding of a libm sqrt or
general arbitrary matrix/graphics support.

The [geometry conformance fixture](../../examples/native/math_geometry.mika)
covers transformations, invalid/nonfinite and extreme inputs. Run with VM or
compile without services:

```sh
mikasa vm run examples/native/math_geometry.mika
mikasa vm build examples/native/math_geometry.mika --native --target linux-x86_64 -o geometry
./geometry
```

Expected output: 23 lines of `true`. The same file also runs with
`mikasa run --backend rust examples/native/math_geometry.mika`.

`VectorF64`, `VectorF32`, `MatrixF64` and `MatrixF32` share the same calculations on `Buffer` in Native, VM, JIT and generated Rust. Save [the vector and matrix example](https://github.com/liy77/mikasa/blob/main/examples/native/math_classes.mika) as `main.mika` in a project. Each command prints 11 lines of `true`, including a check of the Fourier transform and its inverse.

```sh
mikasa run main.mika
astra run main.mika
mikasa jit main.mika
astra jit main.mika
mikasa run --backend rust main.mika
```

## Example: vectors and matrices without bank offsets

Use the native vector/matrix classes rather than manually selecting storage offsets. They own typed managed Buffer storage and expose scalar indices and dimensions.

```mika
import { VectorF64, MatrixF64 } from @math

func main() {
    vector = VectorF64::alloc(2)
    vector.set(0,3.0)
    vector.set(1,4.0)
    println(vector.dot(vector) == 25.0)
    println(vector.norm() == 5.0)

    matrix = MatrixF64::alloc(2,2)
    matrix.set(0,0,1.0)
    matrix.set(1,1,2.0)
    result = matrix.multiply_vector(vector)
    println(result.get(0) == 3.0 && result.get(1) == 8.0)
    result.free()
    matrix.free()
    vector.free()
}
```

Runnable file: [math_vector_example.mika](../../examples/native/math_vector_example.mika). Three checks print `true`.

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

## Vector and matrix classes (preferred object API)

```mika
import { VectorF64, MatrixF64 } from @math

func main() {
    vector = VectorF64::alloc(2)
    vector.set(0,3.0)
    vector.set(1,4.0)
    println(vector.dot(vector) == 25.0)

    matrix = MatrixF64::alloc(2,2)
    matrix.set(0,0,1.0)
    matrix.set(1,1,2.0)
    result = matrix.multiply_vector(vector)
    println(result.get(0) == 3.0 && result.get(1) == 8.0)
    result.free()
    matrix.free()
    vector.free()
}
```

Both lines print true. Import `VectorF64`, `VectorF32`, `MatrixF64`, or `MatrixF32` directly from `@math`. The classes use the same managed Buffer pool and kernels as the procedural API, not a new accelerator. There are no offsets, raw pointers, descriptor arguments or external dimension arguments for ordinary object operations.

For the following signatures, V means VectorF64 or VectorF32, M means its matching MatrixF64 or MatrixF32, and F means the matching scalar f64 or f32.

| Vector constructor or method | Signature / meaning |
| --- | --- |
| V::alloc | (count: int) -> V; zero-initialized count elements |
| V::from_buffer | (data: Buffer) -> V; aliases the live, width-aligned allocation |
| V::copy_from | (data: Buffer) -> V; new allocation and byte copy |
| buffer | () -> Buffer; alias of the same live allocation |
| copy | () -> V; independent allocation |
| length | () -> int; count of elements |
| get, set | (index: int) -> F; (index: int, value: F) -> void |
| sum, mean, variance, sample_variance, stddev, min, max, norm | () -> F |
| dot, distance, cosine_similarity, covariance | (other: V) -> F; equal lengths |
| add, sub, mul, div | (other: V) -> V; elementwise, fresh output |
| scale | (value: F) -> V; fresh output |
| normalize | () -> V; fresh unit-norm output |
| fft | (inverse: int) -> V; interleaved complex samples, 0 forward / 1 inverse |
| free | () -> void; releases managed allocation |

| Matrix constructor or method | Signature / meaning |
| --- | --- |
| M::alloc | (rows: int, cols: int) -> M; zero-initialized dense matrix |
| M::from_buffer, M::copy_from | (data: Buffer, rows: int, cols: int) -> M; alias or independent copy |
| buffer, copy | () -> Buffer (alias); () -> M (independent copy) |
| rows, cols, length | () -> int; dimensions or total element count |
| get, set | (row: int, col: int) -> F; (row: int, col: int, value: F) -> void |
| multiply | (other: M) -> M; left columns must equal right rows |
| multiply_vector | (other: V) -> V; vector length must equal columns |
| transpose | () -> M; swaps dimensions |
| add, sub | (other: M) -> M; identical dimensions required |
| scale | (value: F) -> M |
| norm | () -> F; Frobenius norm |
| free | () -> void; releases managed allocation |

All indices are zero-based; matrices are dense row-major. Each matrix method that reads data validates positive dimensions against its exact live byte length before indexing or calculation. Vector operations validate element alignment and operand lengths. FFT accepts the same power-of-two complex sample limit as the managed procedural API. No automatic geometry inference or precision conversion occurs.

Lifetime rules are explicit: classes are scalar handle records. Passing or assigning an object copies its handle, not its elements. `from_buffer` and `buffer()` also alias; mutation through an alias is visible to all aliasing objects, and `free()` invalidates all aliases. Call `copy()` or `copy_from()` for an independent allocation. Do not free aliases separately or use any alias after free. Arithmetic and transforms always create new output allocations and leave inputs unchanged. Shapes and handles can be checked but the underlying Buffer has no precision tag; don't reinterpret a live f64 allocation as f32. The 31 MiB managed pool is shared across live allocations and temporary descriptors. See the full [class example](../../examples/native/math_classes.mika) and procedural API below.

## Managed numerical buffers (procedural)

```mika
import { alloc_f64, set_f64, dot_f64, norm_f64 } from @math

func main() {
    v = alloc_f64(2)
    set_f64(v,0,3.0)
    set_f64(v,1,4.0)
    println(dot_f64(v,v) == 25.0)
    println(norm_f64(v) == 5.0)
    v.free()
}
```

Both lines print true. The managed API avoids manual offsets, descriptors and output capacities; it uses the shared `Buffer` pool and the same numerical kernels. Each of the following functions has a suffix `_f64` or `_f32`, identifying the element format; in the signatures below F is that precision.

| Function | Managed signature and result |
| --- | --- |
| alloc_F | (count: int) -> Buffer, zeroed count elements |
| length_F | (data: Buffer) -> int, number of elements |
| get_F | (data: Buffer, index: int) -> F |
| set_F | (data: Buffer, index: int, value: F) -> void |
| sum_F, mean_F, variance_F, sample_variance_F, stddev_F, min_F, max_F, norm_F | (data: Buffer) -> F |
| dot_F, distance_F, cosine_similarity_F, covariance_F | (data: Buffer, other: Buffer) -> F |
| vector_add_F, vector_sub_F, vector_mul_F, vector_div_F | (data: Buffer, other: Buffer) -> Buffer |
| vector_scale_F | (data: Buffer, scale: F) -> Buffer |
| vector_normalize_F | (data: Buffer) -> Buffer |
| matmul_F | (left: Buffer, right: Buffer, rows: int, inner: int, cols: int) -> Buffer |
| transpose_F | (input: Buffer, rows: int, cols: int) -> Buffer |
| fft_F | (input: Buffer, inverse: int) -> Buffer |

Indexing is zero-based. Lengths count elements, not bytes. Matrix inputs must contain exactly rows × inner and inner × cols elements; the output contains rows × cols elements. The transpose input must contain exactly rows × cols. To create a complex FFT signal of N samples, allocate 2 × N elements and fill alternating real and imaginary positions; the output has identical shape. Use inverse=0 for forward or inverse=1 for inverse transform. The raw-kernel dimensional and numerical limits still apply.

Transformations return fresh buffers; inputs remain unchanged and the caller owns the returned allocation. Call .free() on each no-longer-needed buffer; copied Buffer values alias the same allocation and freeing one invalidates all copies. The managed pool is 31 MiB in total across live buffers and temporary descriptors, not 31 MiB per result; allocation may fail before reaching theoretical raw-bank limits.

Buffer is byte storage and does not carry a lane tag. Use the same precision that was used to allocate and fill it; a differently typed view is not detected if its byte extent happens to be divisible by the new width. The library rejects invalid handles, misaligned byte lengths, negative or excessive counts/indices, mismatched vector lengths, wrong matrix shapes and FFT lengths outside the power-of-two limit. Failures trap rather than silently returning partial numeric outputs. Each input range is authorized by its live managed handle before the raw kernel is invoked. This interface is independent of raw offsets; do not manipulate the reserved upper-half pool using low-level bank calls while holding managed allocations.

For all four routes (normal VM, ownership VM, JIT and native-services AOT), see the full [managed example](../../examples/native/math_managed.mika).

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

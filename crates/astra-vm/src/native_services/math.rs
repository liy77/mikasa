//! Bounded bulk numerical kernels. The guest supplies checked bank offsets, never pointers.
#![forbid(unsafe_code)]
use std::ops::Range;

#[derive(Clone, Copy)]
enum Lane {
    F64,
    F32,
}
impl Lane {
    fn size(self) -> usize {
        match self {
            Self::F64 => 8,
            Self::F32 => 4,
        }
    }
    fn decode(self, bits: i64) -> f64 {
        match self {
            Self::F64 => f64::from_bits(bits as u64),
            Self::F32 => f64::from(f32::from_bits(bits as u32)),
        }
    }
    fn encode(self, x: f64) -> i64 {
        match self {
            Self::F64 => x.to_bits() as i64,
            Self::F32 => i64::from((x as f32).to_bits()),
        }
    }
    fn load(self, bank: &[u8], offset: i64, n: usize) -> Result<Vec<f64>, String> {
        let bytes = &bank[range(bank, offset, n, self.size())?];
        Ok(match self {
            Self::F64 => bytes
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| f64::from_le_bytes(*b))
                .collect(),
            Self::F32 => bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f64::from(f32::from_le_bytes(*b)))
                .collect(),
        })
    }
    fn store(self, bank: &mut [u8], offset: i64, values: &[f64]) -> Result<(), String> {
        let r = range(bank, offset, values.len(), self.size())?;
        let dest = &mut bank[r];
        match self {
            Self::F64 => {
                for (b, v) in dest.as_chunks_mut::<8>().0.iter_mut().zip(values) {
                    b.copy_from_slice(&v.to_le_bytes())
                }
            }
            Self::F32 => {
                for (b, v) in dest.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    b.copy_from_slice(&(*v as f32).to_le_bytes())
                }
            }
        }
        Ok(())
    }
}
fn range(bank: &[u8], offset: i64, n: usize, width: usize) -> Result<Range<usize>, String> {
    let start = usize::try_from(offset).map_err(|_| "math: negative offset")?;
    let len = n.checked_mul(width).ok_or("math: size overflow")?;
    let end = start
        .checked_add(len)
        .filter(|&end| end <= bank.len())
        .ok_or("math: out-of-bank range")?;
    Ok(start..end)
}
fn count(n: i64) -> Result<usize, String> {
    usize::try_from(n).map_err(|_| "math: negative element count".into())
}
fn descriptor<const N: usize>(bank: &[u8], offset: i64, len: i64) -> Result<[i64; N], String> {
    if len != (N * 8) as i64 {
        return Err(format!("math: descriptor requires {} bytes", N * 8));
    }
    let r = range(bank, offset, N, 8)?;
    Ok(std::array::from_fn(|i| {
        i64::from_le_bytes(
            bank[r.start + i * 8..r.start + i * 8 + 8]
                .try_into()
                .expect("8-byte word"),
        )
    }))
}
fn unary(code: i64, x: f64) -> Result<f64, String> {
    Ok(match code {
        0 => x.abs(),
        1 => x.sqrt(),
        2 => x.cbrt(),
        3 => x.sin(),
        4 => x.cos(),
        5 => x.tan(),
        6 => x.asin(),
        7 => x.acos(),
        8 => x.atan(),
        9 => x.exp(),
        10 => x.exp2(),
        11 => x.ln(),
        12 => x.log2(),
        13 => x.log10(),
        14 => x.floor(),
        15 => x.ceil(),
        16 => x.round(),
        17 => x.trunc(),
        18 => x.sinh(),
        19 => x.cosh(),
        20 => x.tanh(),
        21 => x.exp_m1(),
        22 => x.ln_1p(),
        _ => return Err("math: unknown unary operation".into()),
    })
}
fn binary(code: i64, x: f64, y: f64) -> Result<f64, String> {
    Ok(match code {
        0 => x.powf(y),
        1 => x.atan2(y),
        2 => x.hypot(y),
        3 => x.log(y),
        _ => return Err("math: unknown binary operation".into()),
    })
}
// Neumaier compensated summation; falling back to IEEE addition for nonfinite intermediates.
fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut s, mut c) = (0.0_f64, 0.0_f64);
    for x in values {
        let t = s + x;
        if t.is_finite() && s.is_finite() && x.is_finite() {
            c += if s.abs() >= x.abs() {
                (s - t) + x
            } else {
                (x - t) + s
            };
        } else {
            c = 0.0
        }
        s = t;
    }
    s + c
}
// Scale first to avoid overflow/underflow from squaring a finite representable value.
fn norm(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut scale, mut ss) = (0.0_f64, 1.0_f64);
    let mut infinite = false;
    for x in values {
        let a = x.abs();
        if a.is_nan() {
            return f64::NAN;
        }
        if a.is_infinite() {
            infinite = true;
            continue;
        }
        if a != 0.0 {
            if a > scale {
                let ratio = scale / a;
                ss = 1.0 + ss * ratio * ratio;
                scale = a;
            } else {
                let ratio = a / scale;
                ss += ratio * ratio;
            }
        }
    }
    if infinite {
        f64::INFINITY
    } else {
        scale * ss.sqrt()
    }
}
fn max_magnitude(x: &[f64]) -> f64 {
    x.iter().map(|v| v.abs()).fold(0.0, f64::max)
}
fn mean(x: &[f64]) -> f64 {
    let scale = max_magnitude(x);
    if scale == 0.0 {
        return 0.0;
    }
    (sum(x.iter().map(|v| v / scale)) / x.len() as f64) * scale
}
fn scaled_norm(x: &[f64]) -> (f64, f64) {
    let scale = max_magnitude(x);
    if scale == 0.0 {
        return (0.0, 0.0);
    }
    (scale, norm(x.iter().map(|v| v / scale)))
}
fn finite(x: &[f64]) -> Result<(), String> {
    if x.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err("math: bulk input contains a nonfinite value".into())
    }
}
fn reduction(
    lane: Lane,
    code: i64,
    offset: i64,
    n: i64,
    other: i64,
    bank: &[u8],
) -> Result<i64, String> {
    let n = count(n)?;
    let a = lane.load(bank, offset, n)?;
    finite(&a)?;
    let ans = match code {
        0 => sum(a.iter().copied()),
        1 if n > 0 => mean(&a),
        2..=4 if n > 0 && (code != 3 || n > 1) => {
            let scale = max_magnitude(&a);
            let denom = if code == 3 { n - 1 } else { n } as f64;
            let sd = if scale == 0.0 {
                0.0
            } else {
                let mid = sum(a.iter().map(|x| x / scale)) / n as f64;
                (norm(a.iter().map(|x| x / scale - mid)) / denom.sqrt()) * scale
            };
            if code == 4 {
                sd
            } else {
                sd * sd
            }
        }
        5 if n > 0 => a.iter().copied().fold(f64::INFINITY, f64::min),
        6 if n > 0 => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        7 => norm(a.iter().copied()),
        8..=11 => {
            let b = lane.load(bank, other, n)?;
            finite(&b)?;
            match code {
                8 => sum(a.iter().zip(&b).map(|(x, y)| x * y)),
                9 => norm(a.iter().zip(&b).map(|(x, y)| x - y)),
                10 if n > 0 => {
                    let (sa, na) = scaled_norm(&a);
                    let (sb, nb) = scaled_norm(&b);
                    if na == 0.0 || nb == 0.0 {
                        return Err("math: cosine similarity requires nonzero norms".into());
                    }
                    sum(a.iter().zip(&b).map(|(x, y)| (x / sa / na) * (y / sb / nb)))
                        .clamp(-1.0, 1.0)
                }
                11 if n > 0 => {
                    let mean_a = mean(&a);
                    let mean_b = mean(&b);
                    sum(a
                        .iter()
                        .zip(&b)
                        .map(|(x, y)| ((x - mean_a) / n as f64) * (y - mean_b)))
                }
                _ => return Err("math: invalid reduction element count".into()),
            }
        }
        _ => return Err("math: invalid reduction or element count".into()),
    };
    Ok(lane.encode(ans))
}
fn transform(
    lane: Lane,
    code: i64,
    desc: i64,
    len: i64,
    reserved: i64,
    bank: &mut [u8],
) -> Result<i64, String> {
    if reserved != 0 {
        return Err("math: reserved field must be zero".into());
    }
    let [a, b, out, n] = descriptor::<4>(bank, desc, len)?;
    let n = count(n)?;
    range(bank, out, n, lane.size())?;
    let mut x = lane.load(bank, a, n)?;
    finite(&x)?;
    match code {
        0..=3 => {
            let y = lane.load(bank, b, n)?;
            finite(&y)?;
            for (v, w) in x.iter_mut().zip(y) {
                *v = match code {
                    0 => *v + w,
                    1 => *v - w,
                    2 => *v * w,
                    _ => *v / w,
                }
            }
        }
        4 => {
            let s = lane.decode(b);
            if !s.is_finite() {
                return Err("math: nonfinite scale".into());
            }
            for v in &mut x {
                *v *= s
            }
        }
        5 => {
            if b != 0 {
                return Err("math: reserved norm field must be zero".into());
            }
            let (scale, unit) = scaled_norm(&x);
            if scale == 0.0 {
                return Err("math: normalization requires nonzero norm".into());
            }
            for v in &mut x {
                *v = (*v / scale) / unit;
            }
        }
        _ => return Err("math: unknown vector transform".into()),
    }
    lane.store(bank, out, &x)?;
    Ok(n as i64)
}
fn product(a: usize, b: usize) -> Result<usize, String> {
    a.checked_mul(b).ok_or("math: dimension overflow".into())
}
const MAX_PRODUCTS: usize = 16_777_216;
fn matmul(lane: Lane, desc: i64, len: i64, c: i64, d: i64, bank: &mut [u8]) -> Result<i64, String> {
    if c != 0 || d != 0 {
        return Err("math: reserved fields must be zero".into());
    }
    let [a, b, out, m, k, n] = descriptor::<6>(bank, desc, len)?;
    let (m, k, n) = (count(m)?, count(k)?, count(n)?);
    if m == 0 || k == 0 || n == 0 {
        return Err("math: matrix dimensions must be positive".into());
    }
    if product(product(m, k)?, n)? > MAX_PRODUCTS {
        return Err("math: matrix multiply work limit exceeded".into());
    }
    let total = product(m, n)?;
    range(bank, out, total, lane.size())?;
    let a = lane.load(bank, a, product(m, k)?)?;
    let b = lane.load(bank, b, product(k, n)?)?;
    finite(&a)?;
    finite(&b)?;
    let mut result = vec![0.0; total];
    // Contiguous rows of B and C; loop order improves locality and autovectorization.
    for (ar, cr) in a.chunks_exact(k).zip(result.chunks_exact_mut(n)) {
        for (&x, br) in ar.iter().zip(b.chunks_exact(n)) {
            for (v, &y) in cr.iter_mut().zip(br) {
                *v += x * y;
            }
        }
    }
    lane.store(bank, out, &result)?;
    Ok(total as i64)
}
fn transpose(
    lane: Lane,
    input: i64,
    output: i64,
    rows: i64,
    cols: i64,
    bank: &mut [u8],
) -> Result<i64, String> {
    let (rows, cols) = (count(rows)?, count(cols)?);
    if rows == 0 || cols == 0 {
        return Err("math: matrix dimensions must be positive".into());
    }
    let n = product(rows, cols)?;
    range(bank, output, n, lane.size())?;
    let a = lane.load(bank, input, n)?;
    finite(&a)?;
    let mut out = vec![0.0; n];
    for r in 0..rows {
        for c in 0..cols {
            out[c * rows + r] = a[r * cols + c]
        }
    }
    lane.store(bank, output, &out)?;
    Ok(n as i64)
}
fn fft(
    lane: Lane,
    src: i64,
    dst: i64,
    n: i64,
    inverse: i64,
    bank: &mut [u8],
) -> Result<i64, String> {
    let n = count(n)?;
    if n == 0 || !n.is_power_of_two() || n > 32768 || !(0..=1).contains(&inverse) {
        return Err(
            "math: FFT length must be a power of two in 1..=32768; inverse must be 0 or 1".into(),
        );
    }
    let total = product(n, 2)?;
    range(bank, dst, total, lane.size())?;
    let mut a = lane.load(bank, src, total)?;
    finite(&a)?;
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            a.swap(2 * i, 2 * j);
            a.swap(2 * i + 1, 2 * j + 1);
        }
    }
    let mut size = 2;
    while size <= n {
        let half = size / 2;
        let sign = if inverse == 1 { 1.0 } else { -1.0 };
        // Precompute twiddles once per stage. Avoid repeated trig in each block.
        let tw: Vec<_> = (0..half)
            .map(|k| (sign * std::f64::consts::TAU * k as f64 / size as f64).sin_cos())
            .collect();
        for start in (0..n).step_by(size) {
            for (k, &(s, c)) in tw.iter().enumerate() {
                let p = 2 * (start + k);
                let q = 2 * (start + k + half);
                let re = a[q] * c - a[q + 1] * s;
                let im = a[q] * s + a[q + 1] * c;
                let ur = a[p];
                let ui = a[p + 1];
                a[p] = ur + re;
                a[p + 1] = ui + im;
                a[q] = ur - re;
                a[q + 1] = ui - im;
            }
        }
        size *= 2;
    }
    if inverse == 1 {
        for x in &mut a {
            *x /= n as f64
        }
    }
    lane.store(bank, dst, &a)?;
    Ok(n as i64)
}
pub(super) fn invoke(op: i64, args: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
    let [a, b, c, d] = args;
    let lane = if op % 2 == 0 { Lane::F64 } else { Lane::F32 };
    match op {
        850 | 851 => {
            if c != 0 || d != 0 {
                return Err("math: reserved fields must be zero".into());
            }
            Ok(lane.encode(unary(a, lane.decode(b))?))
        }
        852 | 853 => {
            if d != 0 {
                return Err("math: reserved field must be zero".into());
            }
            Ok(lane.encode(binary(a, lane.decode(b), lane.decode(c))?))
        }
        854 | 855 => reduction(lane, a, b, c, d, bank),
        856 | 857 => transform(lane, a, b, c, d, bank),
        858 | 859 => matmul(lane, a, b, c, d, bank),
        860 | 861 => transpose(lane, a, b, c, d, bank),
        862 | 863 => fft(lane, a, b, c, d, bank),
        _ => Err("math: unknown operation".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_sum_norm_and_fft() {
        assert_eq!(sum([1e16, 1., -1e16]), 1.);
        assert_eq!(norm([3., 4.]), 5.);
        assert!((norm([1e308, 1e308]) / 1e308 - 2f64.sqrt()).abs() < 1e-15);
        let mut bank = vec![0; 128];
        Lane::F64
            .store(&mut bank, 0, &[1., 0., 1., 0., 1., 0., 1., 0.])
            .unwrap();
        assert_eq!(fft(Lane::F64, 0, 64, 4, 0, &mut bank).unwrap(), 4);
        assert_eq!(
            Lane::F64.load(&bank, 64, 8).unwrap(),
            [4., 0., 0., 0., 0., 0., 0., 0.]
        );
        fft(Lane::F64, 64, 0, 4, 1, &mut bank).unwrap();
        assert_eq!(
            Lane::F64.load(&bank, 0, 8).unwrap(),
            [1., 0., 1., 0., 1., 0., 1., 0.]
        );
    }
    #[test]
    fn extreme_finite_vector_scaling() {
        assert_eq!(mean(&[f64::from_bits(1); 2]).to_bits(), 1);
        let mut extreme = vec![0; 64];
        Lane::F64
            .store(&mut extreme, 0, &[f64::MAX, f64::MAX])
            .unwrap();
        let cosine = f64::from_bits(reduction(Lane::F64, 10, 0, 2, 0, &extreme).unwrap() as u64);
        assert!((cosine - 1.).abs() < 1e-15);
        for (i, x) in [0i64, 0, 16, 2].into_iter().enumerate() {
            extreme[32 + i * 8..40 + i * 8].copy_from_slice(&x.to_le_bytes());
        }
        transform(Lane::F64, 5, 32, 32, 0, &mut extreme).unwrap();
        assert!((Lane::F64.load(&extreme, 16, 2).unwrap()[0] - 0.5f64.sqrt()).abs() < 1e-15);
    }
    #[test]
    fn rejects_bounds_and_preserves_destination() {
        let mut bank = vec![0x55; 64];
        let original = bank.clone();
        assert!(fft(Lane::F64, 0, 40, 4, 0, &mut bank).is_err());
        assert_eq!(bank, original);
        assert!(reduction(Lane::F64, 0, 0, i64::MAX, 0, &bank).is_err());
        assert!(reduction(Lane::F32, 1, 0, 0, 0, &bank).is_err());
    }
}

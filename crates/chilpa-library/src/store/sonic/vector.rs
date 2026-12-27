//! A vector as it is kept: 16 bits a number, scaled so its largest one is the
//! largest that fits. Only its direction is ever used, and that is what stays:
//! on 1,875 analyzed tracks, the ten closest to each of 200 seeds came out the
//! same and in the same order for all of them.

use super::VECTOR_LENGTH;

/// `None` when it is not a vector of ours.
pub fn pack(vector: &[f32]) -> Option<Vec<u8>> {
    if vector.len() != VECTOR_LENGTH || !vector.iter().all(|value| value.is_finite()) {
        return None;
    }
    let largest = vector.iter().fold(0.0f32, |most, value| most.max(value.abs()));
    let scale = if largest > 0.0 { f64::from(i16::MAX) / f64::from(largest) } else { 0.0 };
    Some(vector.iter().flat_map(|value| ((f64::from(*value) * scale).round() as i16).to_le_bytes()).collect())
}

/// The kept vector, made of length one. `None` when it points nowhere.
pub fn unit(bytes: &[u8]) -> Option<Vec<f32>> {
    let mut out = Vec::new();
    unit_into(bytes, &mut out).then_some(out)
}

/// The same into a buffer that is used again.
pub fn unit_into(bytes: &[u8], out: &mut Vec<f32>) -> bool {
    out.clear();
    if bytes.len() != VECTOR_LENGTH * 2 {
        return false;
    }
    out.extend(bytes.chunks_exact(2).map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]]))));
    normalize(out)
}

/// Makes it of length one. `false` when it points nowhere.
pub fn normalize(vector: &mut [f32]) -> bool {
    let norm = dot(vector, vector).sqrt();
    if !norm.is_finite() || norm <= f32::EPSILON {
        return false;
    }
    vector.iter_mut().for_each(|value| *value /= norm);
    true
}

/// The middle of several vectors of length one, of length one too.
pub fn centre<'a>(vectors: impl IntoIterator<Item = &'a [f32]>) -> Option<Vec<f32>> {
    let mut sum = vec![0.0f32; VECTOR_LENGTH];
    for vector in vectors {
        sum.iter_mut().zip(vector).for_each(|(s, v)| *s += v);
    }
    normalize(&mut sum).then_some(sum)
}

/// Eight sums at a time, so the compiler can add them together.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (a8, b8) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = a8.remainder().iter().zip(b8.remainder()).map(|(x, y)| x * y).sum();
    let mut sums = [0.0f32; 8];
    for (x, y) in a8.zip(b8) {
        for at in 0..8 {
            sums[at] += x[at] * y[at];
        }
    }
    sums.iter().sum::<f32>() + rest
}

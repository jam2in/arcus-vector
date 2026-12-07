use numkong::{EachScale, cast, f16};
use usearch::ScalarKind;

use crate::error::Error;

#[derive(Clone, Debug, PartialEq)]
pub enum Quantized {
    F32(Vec<f32>),
    F16(Vec<f16>),
    I8(Vec<i8>),
    B1(Vec<u8>),
}

impl Quantized {
    pub fn new(vector: Vec<f32>, kind: ScalarKind) -> Result<Self, Error> {
        match kind {
            ScalarKind::F32 => Ok(Self::F32(vector)),
            ScalarKind::F16 => Self::f16(&vector),
            ScalarKind::I8 => Self::i8(&vector),
            ScalarKind::B1 => Ok(Self::b1(&vector)),
            _ => Err(Error::Internal),
        }
    }

    pub fn from_bytes(bytes: &[u8], kind: ScalarKind) -> Option<Self> {
        match kind {
            ScalarKind::F32 => {
                let (words, rest) = bytes.as_chunks();
                if !rest.is_empty() {
                    return None;
                }
                Some(Self::F32(
                    words.iter().map(|&w| f32::from_le_bytes(w)).collect(),
                ))
            }
            ScalarKind::F16 => {
                let (halves, rest) = bytes.as_chunks();
                if !rest.is_empty() {
                    return None;
                }
                Some(Self::F16(
                    halves.iter().map(|&h| f16(u16::from_le_bytes(h))).collect(),
                ))
            }
            ScalarKind::I8 => Some(Self::I8(bytes.iter().map(|&b| b as i8).collect())),
            ScalarKind::B1 => Some(Self::B1(bytes.to_vec())),
            _ => None,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::F32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
            Self::F16(v) => v.iter().flat_map(|x| x.0.to_le_bytes()).collect(),
            Self::I8(v) => v.iter().map(|&x| x as u8).collect(),
            Self::B1(v) => v.clone(),
        }
    }

    pub const fn byte_len(dim: usize, kind: ScalarKind) -> usize {
        match kind {
            ScalarKind::F16 => dim * 2,
            ScalarKind::I8 => dim,
            ScalarKind::B1 => dim.div_ceil(8),
            _ => dim * 4,
        }
    }

    fn f16(vector: &[f32]) -> Result<Self, Error> {
        let mut out = vec![f16::default(); vector.len()];
        cast(vector, &mut out).ok_or(Error::Internal)?;
        Ok(Self::F16(out))
    }

    fn i8(vector: &[f32]) -> Result<Self, Error> {
        let mut out = vec![0; vector.len()];
        let mut max = 0.0_f32;

        for x in vector {
            if x.is_nan() {
                return Ok(Self::I8(out));
            }

            max = max.max(x.abs());
        }

        if !max.is_finite() || max <= 0.0 {
            return Ok(Self::I8(out));
        }

        let mut scaled = vec![0.0; vector.len()];

        f32::each_scale(vector, 127.0 / max, 0.0, &mut scaled).ok_or(Error::Internal)?;
        cast(&scaled, &mut out).ok_or(Error::Internal)?;

        Ok(Self::I8(out))
    }

    fn b1(vector: &[f32]) -> Self {
        let mut out = vec![0; vector.len().div_ceil(8)];

        for (i, &x) in vector.iter().enumerate() {
            if x > 0.0 {
                out[i / 8] |= 0x80 >> (i % 8);
            }
        }

        Self::B1(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_takes_its_bytes() {
        let kinds = [
            ScalarKind::F32,
            ScalarKind::F16,
            ScalarKind::I8,
            ScalarKind::B1,
        ];
        assert_eq!(
            kinds.map(|kind| Quantized::byte_len(9, kind)),
            [36, 18, 9, 2]
        );
    }

    #[test]
    fn f32_is_kept_as_is() {
        assert_eq!(
            Quantized::new(vec![1.0, -2.5], ScalarKind::F32),
            Ok(Quantized::F32(vec![1.0, -2.5]))
        );
    }

    #[test]
    fn f16_rounds_to_half_precision() {
        let Ok(Quantized::F16(half)) = Quantized::new(vec![1.0, -2.5, 0.1], ScalarKind::F16) else {
            panic!("not f16");
        };
        let back: Vec<f32> = half.iter().map(|h| h.to_f32()).collect();
        assert_eq!(back[..2], [1.0, -2.5]);
        assert!((back[2] - 0.1).abs() < 1e-3);
    }

    #[test]
    fn i8_scales_the_largest_magnitude_to_127_and_rounds() {
        // 3/4 * 127 = 95.25.
        assert_eq!(
            Quantized::new(vec![3.0, -4.0], ScalarKind::I8),
            Ok(Quantized::I8(vec![95, -127]))
        );
        assert_eq!(
            Quantized::new(vec![0.0, 9.0, 0.0], ScalarKind::I8),
            Ok(Quantized::I8(vec![0, 127, 0]))
        );
    }

    #[test]
    fn i8_of_no_length_is_zero() {
        assert_eq!(
            Quantized::new(vec![0.0, 0.0], ScalarKind::I8),
            Ok(Quantized::I8(vec![0, 0]))
        );
        assert_eq!(
            Quantized::new(vec![f32::NAN, 1.0], ScalarKind::I8),
            Ok(Quantized::I8(vec![0, 0]))
        );
        assert_eq!(
            Quantized::new(vec![f32::INFINITY, 1.0], ScalarKind::I8),
            Ok(Quantized::I8(vec![0, 0]))
        );
    }

    #[test]
    fn b1_sets_a_bit_per_positive_value_from_the_high_bit() {
        let v = [1.0, 0.0, -1.0, 2.0, 0.5, 0.0, 0.0, 3.0, 1.0];
        assert_eq!(
            Quantized::new(v.to_vec(), ScalarKind::B1),
            Ok(Quantized::B1(vec![0b1001_1001, 0b1000_0000]))
        );
    }

    #[test]
    fn bytes_come_back_as_the_same_vector() {
        let values = vec![1.0, -2.5, 0.25, 7.0, -1.0, 0.0, 3.0, 2.0, -0.5];
        for kind in [
            ScalarKind::F32,
            ScalarKind::F16,
            ScalarKind::I8,
            ScalarKind::B1,
        ] {
            let vector = Quantized::new(values.clone(), kind).unwrap();
            assert_eq!(
                Quantized::from_bytes(&vector.to_bytes(), kind),
                Some(vector)
            );
        }
        assert_eq!(Quantized::from_bytes(&[0; 3], ScalarKind::F32), None);
    }
}

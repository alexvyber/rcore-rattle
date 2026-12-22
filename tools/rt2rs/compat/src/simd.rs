//! Array-backed subset of the portable SIMD API. Integer lane additions wrap.
#![allow(non_camel_case_types)]
use std::array::from_fn;
use std::ops::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Simd<T, const N: usize>([T; N]);
pub type u8x16 = Simd<u8, 16>;
pub type u8x32 = Simd<u8, 32>;
pub type u16x8 = Simd<u16, 8>;
pub type u16x32 = Simd<u16, 32>;
pub type i16x32 = Simd<i16, 32>;
pub type u32x8 = Simd<u32, 8>;
pub type u64x4 = Simd<u64, 4>;
pub type f32x8 = Simd<f32, 8>;
pub type mask32x8 = Simd<bool, 8>;

pub mod prelude {
    pub use super::{
        Simd, SimdPartialEq, f32x8, i16x32, mask32x8, u8x16, u8x32, u16x8, u16x32, u32x8, u64x4,
    };
}

impl<T: Copy, const N: usize> Simd<T, N> {
    pub fn from_array(xs: [T; N]) -> Self {
        Self(xs)
    }
    pub fn from_slice(xs: &[T]) -> Self {
        Self(xs[..N].try_into().unwrap())
    }
    pub fn splat(v: T) -> Self {
        Self([v; N])
    }
    pub fn to_array(self) -> [T; N] {
        self.0
    }
    pub fn as_array(&self) -> &[T; N] {
        &self.0
    }
    pub fn as_mut_array(&mut self) -> &mut [T; N] {
        &mut self.0
    }
    pub fn rotate_elements_left<const K: usize>(self) -> Self {
        Self(from_fn(|i| self.0[(i + K) % N]))
    }
    pub fn interleave(self, other: Self) -> (Self, Self) {
        let get = |i: usize| {
            if i.is_multiple_of(2) {
                self.0[i / 2]
            } else {
                other.0[i / 2]
            }
        };
        (Self(from_fn(get)), Self(from_fn(|i| get(i + N))))
    }
    pub fn simd_lt(self, rhs: Self) -> Simd<bool, N>
    where
        T: PartialOrd,
    {
        Simd(from_fn(|i| self.0[i] < rhs.0[i]))
    }
    pub fn reduce_min(self) -> T
    where
        T: Ord,
    {
        self.0.into_iter().min().unwrap()
    }
}
pub trait SimdPartialEq {
    type Mask;
    fn simd_ne(self, rhs: Self) -> Self::Mask;
    fn simd_eq(self, rhs: Self) -> Self::Mask;
}
impl<T: PartialEq, const N: usize> SimdPartialEq for Simd<T, N> {
    type Mask = Simd<bool, N>;
    fn simd_ne(self, rhs: Self) -> Self::Mask {
        Simd(from_fn(|i| self.0[i] != rhs.0[i]))
    }
    fn simd_eq(self, rhs: Self) -> Self::Mask {
        Simd(from_fn(|i| self.0[i] == rhs.0[i]))
    }
}
impl<const N: usize> Simd<bool, N> {
    pub fn first_set(self) -> Option<usize> {
        self.0.iter().position(|b| *b)
    }
    pub fn any(self) -> bool {
        self.0.contains(&true)
    }
    pub fn to_bitmask(self) -> u64 {
        assert!(N <= 64);
        self.0
            .into_iter()
            .enumerate()
            .fold(0, |bits, (i, x)| bits | ((x as u64) << i))
    }
    pub fn select<T: Copy>(self, a: Simd<T, N>, b: Simd<T, N>) -> Simd<T, N> {
        Simd(from_fn(|i| if self.0[i] { a.0[i] } else { b.0[i] }))
    }
}
pub trait StdFloat {
    fn sqrt(self) -> Self;
    fn mul_add(self, b: Self, c: Self) -> Self;
}
impl<const N: usize> StdFloat for Simd<f32, N> {
    fn sqrt(self) -> Self {
        Self(self.0.map(f32::sqrt))
    }
    fn mul_add(self, b: Self, c: Self) -> Self {
        Self(from_fn(|i| self.0[i].mul_add(b.0[i], c.0[i])))
    }
}
pub trait ToBytes {
    type Bytes;
    fn from_le_bytes(bytes: Self::Bytes) -> Self;
}
impl ToBytes for u16x8 {
    type Bytes = u8x16;
    fn from_le_bytes(bytes: u8x16) -> Self {
        Self(from_fn(|i| {
            u16::from_le_bytes([bytes.0[2 * i], bytes.0[2 * i + 1]])
        }))
    }
}
pub trait CastU16 {
    fn cast_u16(n: u16) -> Self;
}
impl CastU16 for i16 {
    fn cast_u16(n: u16) -> Self {
        n as i16
    }
}
impl CastU16 for u32 {
    fn cast_u16(n: u16) -> Self {
        n.into()
    }
}
impl<const N: usize> Simd<u16, N> {
    pub fn cast<U: CastU16>(self) -> Simd<U, N> {
        Simd(self.0.map(U::cast_u16))
    }
}
macro_rules! binary {
    ($ty:ty,$op:ident,$method:ident,$func:expr) => {
        impl<const N: usize> $op for Simd<$ty, N> {
            type Output = Self;
            fn $method(self, rhs: Self) -> Self {
                Self(from_fn(|i| ($func)(self.0[i], rhs.0[i])))
            }
        }
    };
}
binary!(f32, Add, add, f32::add);
binary!(f32, Sub, sub, f32::sub);
binary!(f32, Mul, mul, f32::mul);
binary!(f32, Div, div, f32::div);
binary!(u32, Add, add, u32::wrapping_add);
binary!(u64, Add, add, u64::wrapping_add);
binary!(u32, BitAnd, bitand, u32::bitand);
binary!(u64, BitAnd, bitand, u64::bitand);
binary!(bool, BitOr, bitor, bool::bitor);
binary!(bool, BitAnd, bitand, bool::bitand);
binary!(u32, BitOr, bitor, u32::bitor);
binary!(u64, BitXor, bitxor, u64::bitxor);

impl<const N: usize> Not for Simd<bool, N> {
    type Output = Self;
    fn not(self) -> Self {
        Self(self.0.map(bool::not))
    }
}
impl<const N: usize> Neg for Simd<f32, N> {
    type Output = Self;
    fn neg(self) -> Self {
        Self(self.0.map(f32::neg))
    }
}
impl<const N: usize> Shl<u32> for Simd<u32, N> {
    type Output = Self;
    fn shl(self, n: u32) -> Self {
        Self(self.0.map(|x| x.wrapping_shl(n)))
    }
}
impl<const N: usize> Shr<u32> for Simd<u32, N> {
    type Output = Self;
    fn shr(self, n: u32) -> Self {
        Self(self.0.map(|x| x.wrapping_shr(n)))
    }
}

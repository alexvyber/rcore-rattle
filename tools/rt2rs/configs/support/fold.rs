//! Platform operations used by the translated library/core/src/hash/fold.rt.
mod fold;
pub use fold::FoldHasher;
pub use std::hash::Hasher;
mod hash {
    pub use std::hash::{Hash, Hasher};
}
mod intrinsics {
    pub fn truncating_cast(n: u128) -> u64 {
        n as u64
    }
    pub fn wrapping_add(a: u64, b: u64) -> u64 {
        a.wrapping_add(b)
    }
    pub fn carrying_mul_add(a: u64, b: u64, x: u64, y: u64) -> (u64, u64) {
        let n = a as u128 * b as u128 + x as u128 + y as u128;
        (n as u64, (n >> 64) as u64)
    }
}
mod slice {
    pub fn are_bytes(_: &[u8]) {}
    pub mod loading {
        pub fn load_u64(data: &[u8], end: usize) -> (u64, u16) {
            (
                u64::from_le_bytes(data[end - 8..end].try_into().unwrap()),
                1,
            )
        }
    }
}

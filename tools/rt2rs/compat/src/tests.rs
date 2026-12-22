use super::{VecExt, chunk_at_mut, simd::*, thread};

#[test]
fn zip_and_select() {
    let a = Simd::from_array([1u32, 2, 3, 4]);
    let b = Simd::from_array([10u32, 20, 30, 40]);
    let (lo, hi) = a.interleave(b);
    assert_eq!(lo.to_array(), [1, 10, 2, 20]);
    assert_eq!(hi.to_array(), [3, 30, 4, 40]);
    let mask = a.simd_lt(Simd::splat(3));
    assert_eq!(mask.to_bitmask(), 3);
    assert_eq!(mask.select(a, b).to_array(), [1, 2, 30, 40]);
    assert_eq!(a.rotate_elements_left::<3>().to_array(), [4, 1, 2, 3]);
}
#[test]
fn bitmasks_preserve_lane_order() {
    let mut bytes = u8x32::splat(0);
    bytes.as_mut_array()[31] = 1;
    assert_eq!(bytes.simd_eq(u8x32::splat(0)).to_bitmask(), 0x7fff_ffff);
    assert_eq!(
        u8x32::splat(5).simd_eq(u8x32::splat(5)).to_bitmask() + 1,
        1u64 << 32
    );
    assert_eq!(u16x32::splat(0xffff).cast::<i16>().to_array(), [-1; 32]);
    assert_eq!(
        u16x8::from_le_bytes(u8x16::from_array(std::array::from_fn(|i| i as u8))).to_array()[7],
        0x0f0e
    );
}
#[test]
fn lane_math() {
    assert_eq!(
        (u64x4::splat(u64::MAX) + u64x4::splat(2)).to_array(),
        [1; 4]
    );
    let f = f32x8::splat(4.0);
    assert_eq!(f.sqrt().mul_add(f, f).to_array(), [12.0; 8]);
}
#[test]
fn borrowed_join_and_zero_fill() {
    let mut data = Vec::<u32>::zeroed(3);
    data.extend_zeroed(3);
    let (a, b) = data.split_at_mut(3);
    let result = thread::join(
        || {
            *chunk_at_mut(a, 1) = [4, 5];
            a[0]
        },
        || {
            b[0] = 8;
            b[1]
        },
    );
    assert_eq!(result, (0, 0));
    assert_eq!(data, [0, 4, 5, 8, 0, 0]);
}

#[test]
fn scoped_work_runs_once_on_run_or_drop() {
    use super::sync::Defer;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let count = AtomicUsize::new(0);
    thread::scope(|scope| {
        let work = || {
            count.fetch_add(1, Ordering::SeqCst);
        };
        let first = scope.defer_without_panics(work);
        let second = scope.defer_without_panics(work);
        assert_eq!(count.load(Ordering::SeqCst), 0);
        first.run();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        drop(second);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    });
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn keyed_once_keeps_the_first_value() {
    use super::sync::{KeyedOnce, Suits};
    struct Key;
    impl Suits<Key> for u32 {}
    let cell = KeyedOnce::new(&Key);
    assert_eq!(cell.set(12), Ok(&12));
    assert_eq!(cell.set(13), Err(13));
    assert_eq!(cell.get(), Some(&12));
}

#[test]
fn optimizer_tables_are_zeroed_on_the_heap() {
    // SAFETY: zero bytes form a valid array of u64.
    let table = unsafe { super::one_zeroed::<[u64; 131072]>() };
    assert_eq!(table.len(), 1);
    assert!(table[0].iter().all(|x| *x == 0));
}

//! Stable-Rust counterparts to Rattle standard-library operations.
pub mod simd;

pub fn chunk_at_mut<T, const N: usize>(s: &mut [T], start: usize) -> &mut [T; N] {
    s[start..].first_chunk_mut().expect("chunk out of bounds")
}

pub fn out_of_memory() -> ! {
    std::process::abort()
}

pub trait Zeroable {
    const ZERO: Self;
}
macro_rules! integer_zero {
    ($($t:ty),*) => {$(impl Zeroable for $t { const ZERO: Self=0; })*};
}
integer_zero!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);
impl<T: Zeroable + Copy, const N: usize> Zeroable for [T; N] {
    const ZERO: Self = [T::ZERO; N];
}

pub trait VecExt<T>: Sized {
    fn zeroed(n: usize) -> Self
    where
        T: Zeroable + Copy;
    fn extend_zeroed(&mut self, n: usize)
    where
        T: Zeroable + Copy;
    fn destroy_empty(self);
}
impl<T> VecExt<T> for Vec<T> {
    fn zeroed(n: usize) -> Self
    where
        T: Zeroable + Copy,
    {
        vec![T::ZERO; n]
    }
    fn extend_zeroed(&mut self, n: usize)
    where
        T: Zeroable + Copy,
    {
        self.resize(self.len().checked_add(n).expect("length overflow"), T::ZERO);
    }
    fn destroy_empty(self) {
        assert!(self.is_empty());
    }
}

pub mod thread {
    pub use crate::sync::Deferred;
    pub use std::thread::*;
    pub fn try_sleep(duration: std::time::Duration) -> std::io::Result<()> {
        sleep(duration);
        Ok(())
    }
    pub fn join<A: Send, B>(
        first: impl FnOnce() -> A + Send,
        second: impl FnOnce() -> B,
    ) -> (A, B) {
        scope(|scope| {
            let handle = scope.spawn(first);
            let b = second();
            (
                handle
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e)),
                b,
            )
        })
    }
}

pub struct Args(std::slice::Iter<'static, std::ffi::OsString>);
pub fn args() -> Args {
    static ARGS: std::sync::OnceLock<Vec<std::ffi::OsString>> = std::sync::OnceLock::new();
    Args(ARGS.get_or_init(|| std::env::args_os().collect()).iter())
}
impl Args {
    pub fn next_bytes(&mut self) -> Option<&'static [u8]> {
        use std::os::unix::ffi::OsStrExt;
        self.0.next().map(|s| s.as_bytes())
    }
}
impl Iterator for Args {
    type Item = String;
    fn next(&mut self) -> Option<String> {
        self.0.next().map(|s| s.clone().into_string().unwrap())
    }
}

pub mod linux {
    #[cfg(target_vendor = "apple")]
    type Mode = u16;
    #[cfg(not(target_vendor = "apple"))]
    type Mode = u32;
    unsafe extern "C" {
        #[link_name = "geteuid"]
        fn c_geteuid() -> u32;
        #[link_name = "umask"]
        fn c_umask(mask: Mode) -> Mode;
    }
    pub fn getpid() -> isize {
        std::process::id() as isize
    }
    pub fn geteuid() -> isize {
        // SAFETY: geteuid takes no arguments and returns uid_t on these targets.
        unsafe { c_geteuid() as isize }
    }
    pub fn umask(mask: u32) -> isize {
        // SAFETY: umask takes and returns mode_t and retains no pointers.
        unsafe { c_umask(mask as Mode) as isize }
    }
}

pub mod io {
    pub use std::io::*;
    pub type Errno = Error;
    unsafe extern "C" {
        #[link_name = "read"]
        fn c_read(fd: i32, ptr: *mut std::ffi::c_void, len: usize) -> isize;
        #[link_name = "write"]
        fn c_write(fd: i32, ptr: *const std::ffi::c_void, len: usize) -> isize;
    }
    fn decode(n: isize) -> Result<usize> {
        if n < 0 {
            Err(Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    pub fn read(fd: u32, buffer: &mut [u8]) -> Result<usize> {
        // SAFETY: the exclusive borrow covers the entire writable range for the call.
        decode(unsafe { c_read(fd as i32, buffer.as_mut_ptr().cast(), buffer.len()) })
    }
    pub fn write(fd: u32, bytes: &[u8]) -> Result<usize> {
        // SAFETY: bytes is readable for its length for the duration of write.
        decode(unsafe { c_write(fd as i32, bytes.as_ptr().cast(), bytes.len()) })
    }
    pub fn write_all(fd: u32, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            match write(fd, bytes) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

pub mod sync;
pub mod marker {
    pub use std::marker::*;
    #[derive(Clone, Copy)]
    pub struct Brand;
    pub trait Model {}
    /// # Safety
    /// Implement only on zero-sized proof markers.
    pub unsafe trait Owns {}
    pub trait Droppable: Sized {}
    impl<T> Droppable for T {}
}

// Rattle's heap retains blocks explicitly. Rust's allocator owns its caches.
pub fn release_kept() {}

/// Allocate one zeroed optimizer table without putting it on the stack.
///
/// # Safety
/// The caller must guarantee that all-zero bytes represent a valid `T`.
pub unsafe fn one_zeroed<T>() -> Vec<T> {
    let value = Box::<[T]>::new_zeroed_slice(1);
    // SAFETY: the original unsafe call promises a zero-valid table.
    let slice: Box<[T]> = unsafe { value.assume_init() };
    slice.into_vec()
}

#[allow(clippy::boxed_local)] // The call consumes a Box, like Box::into_inner.
pub fn unbox<T>(x: Box<T>) -> T {
    *x
}
pub fn try_args() -> Result<std::vec::IntoIter<String>, std::ffi::OsString> {
    std::env::args_os()
        .map(|v| v.into_string())
        .collect::<Result<Vec<_>, _>>()
        .map(Vec::into_iter)
}
pub trait Logged {
    fn write_at(&mut self, bytes: &[u8], offset: usize) -> std::io::Result<usize>;
}
impl Logged for std::fs::File {
    fn write_at(&mut self, bytes: &[u8], offset: usize) -> std::io::Result<usize> {
        std::os::unix::fs::FileExt::write_at(self, bytes, offset as u64)
    }
}

pub trait OnceCellExt<T> {
    fn get_or_insert(&self, value: T) -> &T;
}
impl<T> OnceCellExt<T> for std::cell::OnceCell<T> {
    fn get_or_insert(&self, value: T) -> &T {
        self.get_or_init(|| value)
    }
}

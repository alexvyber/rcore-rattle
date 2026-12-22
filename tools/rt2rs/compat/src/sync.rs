//! Host implementations of Rattle concurrency primitives.
pub use std::sync::{Arc, OnceLock, atomic};
use std::{
    marker::PhantomData,
    ops::{Deref, DerefMut},
    sync as host,
    thread::Scope,
};

pub trait Suits<K> {}
pub struct KeyedOnce<K, T>(OnceLock<T>, PhantomData<fn(&K)>);
impl<K, T: Suits<K>> KeyedOnce<K, T> {
    pub fn new(_: &K) -> Self {
        Self(OnceLock::new(), PhantomData)
    }
    pub fn get(&self) -> Option<&T> {
        self.0.get()
    }
    pub fn set(&self, v: T) -> Result<&T, T> {
        self.0.set(v)?;
        Ok(self.0.get().unwrap())
    }
}

pub struct Leveled;
pub struct Mutex<T, L = ()>(host::Mutex<T>, PhantomData<L>);
pub struct MutexGuard<'a, T, L = ()>(host::MutexGuard<'a, T>, PhantomData<L>);
impl<T> Mutex<T> {
    pub const fn new(t: T) -> Self {
        Self(host::Mutex::new(t), PhantomData)
    }
}
impl<T> Mutex<T, Leveled> {
    pub const fn with_level(t: T) -> Self {
        Self(host::Mutex::new(t), PhantomData)
    }
}
impl<T, L> Mutex<T, L> {
    pub fn lock(&self) -> MutexGuard<'_, T, L> {
        MutexGuard(self.0.lock().unwrap(), PhantomData)
    }
    pub fn into_inner(self) -> T {
        self.0.into_inner().unwrap()
    }
    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut().unwrap()
    }
}
impl<T, L> Deref for MutexGuard<'_, T, L> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T, L> DerefMut for MutexGuard<'_, T, L> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}
impl<T, L> MutexGuard<'_, T, L> {
    pub fn unlock(self) {}
}

#[derive(Default)]
pub struct Condvar {
    generation: host::Mutex<u64>,
    signal: host::Condvar,
}
pub struct Listener<'a>(&'a Condvar, u64);
impl Condvar {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn listen(&self) -> Listener<'_> {
        Listener(self, *self.generation.lock().unwrap())
    }
    pub fn notify_one(&self) {
        let mut n = self.generation.lock().unwrap();
        *n = n.wrapping_add(1);
        self.signal.notify_one();
    }
    pub fn notify_all(&self) {
        let mut n = self.generation.lock().unwrap();
        *n = n.wrapping_add(1);
        self.signal.notify_all();
    }
}
impl Listener<'_> {
    pub fn wait(self) {
        let mut n = self.0.generation.lock().unwrap();
        while *n == self.1 {
            n = self.0.signal.wait(n).unwrap();
        }
    }
}

// The queue stores an unbranded handle while the operation borrows scoped
// memory. Keep the closure on a scoped helper thread. Running or dropping
// the handle waits for completion, so an idle worker cannot claim a
// second task while its first is still running. Scope joins propagate panic.
pub struct Deferred {
    start: host::mpsc::Sender<()>,
    finished: host::mpsc::Receiver<()>,
}
impl Deferred {
    pub fn run(self) {
        drop(self)
    }
}
impl Drop for Deferred {
    fn drop(&mut self) {
        let _ = self.start.send(());
        let _ = self.finished.recv();
    }
}
pub trait Defer<'scope> {
    fn defer_without_panics(&'scope self, task: impl FnOnce() + Send + 'scope) -> Deferred;
}
impl<'scope, 'env> Defer<'scope> for Scope<'scope, 'env> {
    fn defer_without_panics(&'scope self, task: impl FnOnce() + Send + 'scope) -> Deferred {
        let (start, ready) = host::mpsc::channel();
        let (done, finished) = host::mpsc::channel();
        self.spawn(move || {
            let _ = ready.recv();
            task();
            let _ = done.send(());
        });
        Deferred { start, finished }
    }
}

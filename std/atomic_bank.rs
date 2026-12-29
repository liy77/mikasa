use std::sync::atomic::{fence, AtomicI64, Ordering};

/// Each hosted execution owns a fresh bank. Generated Rust owns one per process.
pub struct Bank([AtomicI64; 64]);
impl Bank {
    pub const fn new() -> Self {
        Self([const { AtomicI64::new(0) }; 64])
    }
    fn cell(&self, index: i64) -> &AtomicI64 {
        &self.0[index as usize]
    }
    pub fn atomic_load(&self, index: i64) -> i64 {
        self.cell(index).load(Ordering::SeqCst)
    }
    pub fn atomic_store(&self, index: i64, value: i64) {
        self.cell(index).store(value, Ordering::SeqCst);
    }
    pub fn atomic_swap(&self, index: i64, value: i64) -> i64 {
        self.cell(index).swap(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_add(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_add(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_sub(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_sub(value, Ordering::SeqCst)
    }
    pub fn atomic_compare_exchange(&self, index: i64, expected: i64, value: i64) -> bool {
        self.cell(index)
            .compare_exchange(expected, value, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
    pub fn atomic_fence(&self) {
        fence(Ordering::SeqCst);
    }
    pub fn atomic_load_relaxed(&self, index: i64) -> i64 {
        self.cell(index).load(Ordering::Relaxed)
    }
    pub fn atomic_load_acquire(&self, index: i64) -> i64 {
        self.cell(index).load(Ordering::Acquire)
    }
    pub fn atomic_store_relaxed(&self, index: i64, value: i64) {
        self.cell(index).store(value, Ordering::Relaxed);
    }
    pub fn atomic_store_release(&self, index: i64, value: i64) {
        self.cell(index).store(value, Ordering::Release);
    }
    pub fn atomic_fetch_and(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_and(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_or(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_or(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_xor(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_xor(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_nand(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_nand(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_min(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_min(value, Ordering::SeqCst)
    }
    pub fn atomic_fetch_max(&self, index: i64, value: i64) -> i64 {
        self.cell(index).fetch_max(value, Ordering::SeqCst)
    }
    pub fn atomic_compare_exchange_value(&self, index: i64, expected: i64, value: i64) -> i64 {
        match self
            .cell(index)
            .compare_exchange(expected, value, Ordering::SeqCst, Ordering::SeqCst)
        {
            Ok(old) | Err(old) => old,
        }
    }
    pub fn atomic_fence_acquire(&self) {
        fence(Ordering::Acquire);
    }
    pub fn atomic_fence_release(&self) {
        fence(Ordering::Release);
    }
    pub fn atomic_fence_acq_rel(&self) {
        fence(Ordering::AcqRel);
    }
}
impl Default for Bank {
    fn default() -> Self {
        Self::new()
    }
}

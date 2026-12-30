//! Single outstanding call of a locally compiled guest, through memory both processes map.
//! On Linux it is a page of its own and carries the scalar calls. On Windows it lies in the section
//! that already holds the shared bank, so every call takes it.
//! The request flag is 0 (pipes), 1 (broker listening), or 2 (submitted).
//! The response flag is 0 (pending), 1 (complete), or 2 (reply via pipe).
//! A compare/exchange on each transition prevents duplicate sends on timeout.
//! Newer guests also read a table of live buffers, and a newer Linux guest maps its bank from the
//! same file. The host never relies on that table for validation.
use std::sync::atomic::{
    AtomicU64,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};
use std::time::{Duration, Instant};

/// How long the broker listens for the next call before it sleeps on the pipe. Calls come in runs:
/// waking up costs more than this.
const LISTEN: Duration = Duration::from_micros(40);

/// Word the guest sets before its greeting when it reads the buffer table.
pub(crate) const TABLE_MARK_AT: u32 = 112;
pub(crate) const TABLE_MARK: [u8; 8] = *b"MKBUFT01";
/// Direct-mapped table of live buffers: a handle, then its start and length as two halves.
pub(crate) const TABLE_AT: u32 = 128;
pub(crate) const TABLE_SLOTS: u32 = 4096;
pub(crate) const MAILBOX_LEN: usize = (TABLE_AT + TABLE_SLOTS * 16) as usize;
/// On Linux the mailbox takes the first pages of the shared file and the guest's bank follows.
pub(crate) const LINUX_MAIL_LEN: u32 = (MAILBOX_LEN as u32).next_multiple_of(4096);
/// The bank with the sixteen bytes before it, in whole pages.
pub(crate) const LINUX_BANK_LEN: u32 = super::BANK_LEN as u32 + 4096;

pub(super) struct Mailbox {
    #[cfg(target_os = "linux")]
    file: std::fs::File,
    #[cfg(not(windows))]
    words: std::ptr::NonNull<[AtomicU64; 13]>,
    /// The start of the section and its size; the guest says where in it the words are.
    #[cfg(windows)]
    section: (std::ptr::NonNull<u8>, usize),
    #[cfg(windows)]
    words: std::cell::Cell<Option<std::ptr::NonNull<[AtomicU64; 13]>>>,
    /// Whether this guest reads the buffer table.
    table: std::cell::Cell<bool>,
}

// SAFETY: the unique owner moves into the broker thread. The only shared
// accesses to the sealed, fixed-size mapping are aligned atomic word accesses.
unsafe impl Send for Mailbox {}

impl Mailbox {
    #[cfg(target_os = "linux")]
    pub(super) fn new() -> Option<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        // SAFETY: the name is nul-terminated. On success ownership of the
        // new descriptor is transferred to File exactly once.
        let fd = unsafe {
            libc::memfd_create(
                c"astra-service".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return None;
        }
        let file = unsafe { std::fs::File::from_raw_fd(fd) };
        if fd < 3 {
            return None;
        }
        let len = (LINUX_MAIL_LEN + LINUX_BANK_LEN) as usize;
        file.set_len(len as u64).ok()?;
        // SAFETY: the file is live, sealed against resizing before either
        // process maps it, and initially all zeroes. No executable mappings.
        let ptr = unsafe {
            if libc::fcntl(
                fd,
                libc::F_ADD_SEALS,
                libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL,
            ) < 0
            {
                return None;
            }
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return None;
        }
        Some(Self {
            file,
            words: std::ptr::NonNull::new(ptr.cast())?,
            table: std::cell::Cell::new(false),
        })
    }
    #[cfg(all(not(target_os = "linux"), not(windows)))]
    pub(super) fn new() -> Option<Self> {
        None
    }
    /// # Safety
    /// `start..start + size` is mapped, zeroed or written by the guest, and outlives the value.
    #[cfg(windows)]
    pub(super) unsafe fn in_section(start: std::ptr::NonNull<u8>, size: usize) -> Self {
        Self {
            section: (start, size),
            words: std::cell::Cell::new(None),
            table: std::cell::Cell::new(false),
        }
    }
    /// The word at byte `at` of the mailbox, which the caller keeps inside MAILBOX_LEN.
    fn word(&self, at: usize) -> &AtomicU64 {
        debug_assert!(at.is_multiple_of(8) && at + 8 <= MAILBOX_LEN);
        // SAFETY: callers only reach past the thirteen words for a mailbox that holds the table,
        // or for the mark, which lies in the first 128 bytes of every mailbox.
        #[cfg(not(windows))]
        let base = self.words.as_ptr().cast::<AtomicU64>();
        #[cfg(windows)]
        let base = self
            .words
            .get()
            .expect("a connected mailbox")
            .as_ptr()
            .cast::<AtomicU64>();
        // SAFETY: see above.
        unsafe { &*base.add(at / 8) }
    }
    fn marked(&self) -> bool {
        self.word(TABLE_MARK_AT as usize).load(Acquire) == u64::from_le_bytes(TABLE_MARK)
    }
    /// The guest's bank when a Linux guest mapped it from the shared file.
    #[cfg(target_os = "linux")]
    pub(super) fn bank(&self) -> Option<*mut u8> {
        // SAFETY: the mapping holds LINUX_MAIL_LEN + LINUX_BANK_LEN bytes.
        self.table.get().then(|| unsafe {
            self.words
                .as_ptr()
                .cast::<u8>()
                .add(LINUX_MAIL_LEN as usize + usize::from(crate::native::SERVICE_BANK))
        })
    }
    #[cfg(not(target_os = "linux"))]
    pub(super) fn bank(&self) -> Option<*mut u8> {
        None
    }
    /// Records a live buffer for the guest, or forgets it when `region` is None.
    pub(super) fn publish_buffer(&self, id: i64, region: Option<(usize, usize)>) {
        if !self.table.get() || id <= 0 {
            return;
        }
        let at = TABLE_AT as usize + (id as usize % TABLE_SLOTS as usize) * 16;
        let (key, value) = (self.word(at), self.word(at + 8));
        match region {
            Some((start, len)) => {
                key.store(0, Relaxed);
                value.store(start as u64 | (len as u64) << 32, Relaxed);
                key.store(id as u64, Release);
            }
            None if key.load(Relaxed) == id as u64 => key.store(0, Release),
            None => {}
        }
    }
    /// After the guest answered that it uses the mailbox: false when its place makes no sense.
    #[cfg(not(windows))]
    pub(super) fn connect(&self) -> bool {
        self.table.set(self.marked());
        true
    }
    #[cfg(windows)]
    pub(super) fn connect(&self) -> bool {
        let (start, size) = self.section;
        // SAFETY: the section is mapped, page-aligned and holds at least the bank. The guest
        // wrote the place before the greeting that led here.
        let at = unsafe { start.cast::<AtomicU64>().as_ref() }.load(Acquire) as usize;
        let bytes = std::mem::size_of::<[AtomicU64; 13]>();
        if at % 8 != 0 || at.checked_add(bytes).is_none_or(|end| end > size) {
            return false;
        }
        // SAFETY: just checked to be aligned and inside the section.
        self.words.set(Some(unsafe { start.add(at) }.cast()));
        self.table
            .set(at.checked_add(MAILBOX_LEN).is_some_and(|end| end <= size) && self.marked());
        true
    }

    pub(super) fn inherit(&self, _cmd: &mut std::process::Command) {
        #[cfg(target_os = "linux")]
        {
            use std::os::{fd::AsRawFd, unix::process::CommandExt};
            let fd = self.file.as_raw_fd();
            // SAFETY: only async-signal-safe fcntl runs after fork. CLOEXEC
            // is cleared solely in the intended child, never in the parent.
            unsafe {
                _cmd.pre_exec(move || {
                    if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
    }
    pub(super) fn hello(&self) -> [u8; 8] {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let mut hello = *b"MKM1....";
            hello[4..].copy_from_slice(&self.file.as_raw_fd().to_le_bytes());
            hello
        }
        #[cfg(not(target_os = "linux"))]
        {
            super::HELLO
        }
    }
    fn cells(&self) -> &[AtomicU64; 13] {
        // SAFETY: the mmap is page-aligned, initialized, sealed against
        // truncation and kept alive by self. All accesses are atomic.
        #[cfg(not(windows))]
        unsafe {
            self.words.as_ref()
        }
        #[cfg(windows)]
        unsafe {
            self.words.get().expect("a connected mailbox").as_ref()
        }
    }
    // Publish before the reply. The guest never owns the response body,
    // and the host never relies on guest-writable metadata for validation.
    pub(super) fn publish_http(&self, id: i64, metadata: Option<[i64; 3]>) {
        let c = self.cells();
        if let Some([status, len, protocol]) = metadata {
            c[8].store(status as u64, Relaxed);
            c[9].store(len as u64, Relaxed);
            c[10].store(protocol as u64, Relaxed);
            c[11].store(2, Relaxed); // buffered response kind
            c[7].store(id as u64, Release);
        } else {
            c[7].store(0, Release);
        }
    }

    // Offer only the most recently returned buffered response. The guest
    // may exchange its id for zero once. The broker revokes this offer
    // before handling another call or sleeping on the pipe.
    pub(super) fn offer_close(&self, handle: i64) {
        self.cells()[12].store(handle as u64, Release);
    }
    pub(super) fn take_close(&self) -> bool {
        self.cells()[12].swap(0, AcqRel) == 0
    }
    pub(super) fn arm(&self) {
        self.cells()[0].store(1, Release);
    }
    pub(super) fn receive(&self) -> Option<[i64; 5]> {
        let cells = self.cells();
        let start = Instant::now();
        while cells[0].load(Acquire) == 1 && start.elapsed() < LISTEN {
            std::hint::spin_loop();
        }
        if cells[0].swap(0, AcqRel) != 2 {
            return None;
        }
        Some(std::array::from_fn(|i| cells[i + 2].load(Relaxed) as i64))
    }
    pub(super) fn reply(&self, head: &[u8; 40]) -> bool {
        let cells = self.cells();
        for (word, bytes) in cells[2..].iter().zip(head.as_chunks::<8>().0) {
            word.store(u64::from_le_bytes(*bytes), Relaxed);
        }
        cells[1].compare_exchange(0, 1, Release, Relaxed).is_ok()
    }
}
#[cfg(target_os = "linux")]
impl Drop for Mailbox {
    fn drop(&mut self) {
        // SAFETY: only this object owns the host mapping.
        unsafe {
            libc::munmap(
                self.words.as_ptr().cast(),
                (LINUX_MAIL_LEN + LINUX_BANK_LEN) as usize,
            );
        }
    }
}

#[cfg(all(test, windows))]
mod table_tests {
    use super::*;
    #[test]
    fn the_buffer_table_follows_live_buffers() {
        let mut memory = vec![0u64; MAILBOX_LEN / 8 + 1];
        memory[0] = 8;
        memory[1 + TABLE_MARK_AT as usize / 8] = u64::from_le_bytes(TABLE_MARK);
        let size = memory.len() * 8;
        let start = std::ptr::NonNull::new(memory.as_mut_ptr().cast()).unwrap();
        // SAFETY: `memory` outlives the mailbox and is only reached through it.
        let mail = unsafe { Mailbox::in_section(start, size) };
        assert!(mail.connect());
        let slot = TABLE_AT as usize + 5 * 16;
        mail.publish_buffer(5, Some((4096, 24)));
        assert_eq!(mail.word(slot).load(Relaxed), 5);
        assert_eq!(mail.word(slot + 8).load(Relaxed), 4096 | 24 << 32);
        mail.publish_buffer(5 + i64::from(TABLE_SLOTS), None);
        assert_eq!(mail.word(slot).load(Relaxed), 5);
        mail.publish_buffer(5, None);
        assert_eq!(mail.word(slot).load(Relaxed), 0);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn submission_and_timeout_have_one_winner() {
        let Some(page) = Mailbox::new() else { return };
        page.offer_close(42);
        assert!(!page.take_close());
        page.offer_close(43);
        assert_eq!(
            page.cells()[12].compare_exchange(43, 0, AcqRel, Relaxed),
            Ok(43)
        );
        assert!(page.take_close());
        page.arm();
        assert_eq!(page.receive(), None);
        let c = page.cells();
        assert!(c[0].compare_exchange(1, 2, AcqRel, Relaxed).is_err());
        page.arm();
        c[2].store(679, Relaxed);
        c[0].compare_exchange(1, 2, AcqRel, Relaxed).unwrap();
        assert_eq!(page.receive(), Some([679, 0, 0, 0, 0]));
        assert!(page.reply(&[1; 40]));
        assert!(c[1].compare_exchange(0, 2, AcqRel, Relaxed).is_err());
        c[1].store(2, Release);
        assert!(!page.reply(&[1; 40]));
    }
}

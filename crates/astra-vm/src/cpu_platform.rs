//! Narrow safe wrapper around the host's documented affinity APIs.
//! All FFI pointers here refer to initialized stack storage; callers never
//! supply raw pointers, OS handles or arbitrary process IDs.
use std::io;

#[derive(Debug)]
pub(crate) enum AffinityError {
    Unsupported,
    Invalid,
    Os(io::Error),
}

pub(crate) type Result<T> = std::result::Result<T, AffinityError>;

#[cfg(target_os = "linux")]
mod platform {
    use super::{AffinityError, Result};
    use std::{io, mem};

    // A cpu_set_t is a C bitset of integer words. A zero representation is
    // a valid empty mask; CPU_* only operate on a bounded set.
    fn empty_mask() -> libc::cpu_set_t {
        // SAFETY: cpu_set_t contains only integer storage and accepts zero.
        unsafe { mem::zeroed() }
    }

    fn get(pid: libc::pid_t) -> Result<Vec<usize>> {
        let mut set = empty_mask();
        // SAFETY: set is initialized, writable for exactly its advertised
        // size. pid is only 0 (this thread) or our own main-thread PID.
        let status =
            unsafe { libc::sched_getaffinity(pid, mem::size_of::<libc::cpu_set_t>(), &mut set) };
        if status != 0 {
            return Err(AffinityError::Os(io::Error::last_os_error()));
        }
        let result: Vec<_> = (0..libc::CPU_SETSIZE as usize)
            // SAFETY: index lies within CPU_SETSIZE and set is initialized.
            .filter(|&id| unsafe { libc::CPU_ISSET(id, &set) })
            .collect();
        if result.is_empty() {
            return Err(AffinityError::Unsupported);
        }
        Ok(result)
    }

    pub(super) fn thread_affinity() -> Result<Vec<usize>> {
        get(0)
    }

    // Linux affinity is per thread, not a process-wide mask.
    pub(super) fn process_affinity() -> Result<Vec<usize>> {
        let pid = libc::pid_t::try_from(std::process::id()).map_err(|_| AffinityError::Invalid)?;
        get(pid)
    }

    pub(super) fn set_thread_affinity(ids: &[usize]) -> Result<()> {
        if ids.is_empty() || ids.iter().any(|&id| id >= libc::CPU_SETSIZE as usize) {
            return Err(AffinityError::Invalid);
        }
        let mut set = empty_mask();
        for &id in ids {
            // SAFETY: bounds checked above, mask initialized and writable.
            unsafe { libc::CPU_SET(id, &mut set) };
        }
        // SAFETY: the kernel only reads this initialized, correctly sized
        // mask; 0 always targets the calling thread, never another process.
        let status = unsafe { libc::sched_setaffinity(0, mem::size_of::<libc::cpu_set_t>(), &set) };
        if status != 0 {
            return Err(AffinityError::Os(io::Error::last_os_error()));
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{AffinityError, Result};
    use std::io;
    use windows_sys::Win32::System::{
        SystemInformation::GROUP_AFFINITY,
        Threading::{
            GetActiveProcessorGroupCount, GetCurrentProcess, GetCurrentThread,
            GetProcessAffinityMask, GetThreadGroupAffinity, SetThreadGroupAffinity,
        },
    };

    // Windows 11 can span multiple processor groups by default. A single
    // GROUP_AFFINITY cannot faithfully restore that state, so fail closed.
    fn single_group() -> Result<()> {
        // SAFETY: documented no-argument Win32 query.
        if unsafe { GetActiveProcessorGroupCount() } != 1 {
            return Err(AffinityError::Unsupported);
        }
        Ok(())
    }

    fn ids(mask: usize) -> Result<Vec<usize>> {
        if mask == 0 {
            return Err(AffinityError::Unsupported);
        }
        Ok((0..usize::BITS as usize)
            .filter(|&id| mask & (1usize << id) != 0)
            .collect())
    }

    pub(super) fn thread_affinity() -> Result<Vec<usize>> {
        single_group()?;
        let mut affinity = GROUP_AFFINITY::default();
        // SAFETY: current-thread pseudo-handle is valid for this call;
        // affinity points to initialized writable GROUP_AFFINITY storage.
        let status = unsafe { GetThreadGroupAffinity(GetCurrentThread(), &mut affinity) };
        if status == 0 {
            return Err(AffinityError::Os(io::Error::last_os_error()));
        }
        if affinity.Group != 0 {
            return Err(AffinityError::Unsupported);
        }
        ids(affinity.Mask)
    }

    pub(super) fn process_affinity() -> Result<Vec<usize>> {
        single_group()?;
        let mut process_mask = 0usize;
        let mut system_mask = 0usize;
        // SAFETY: current-process pseudo-handle and both initialized
        // writable mask pointers are valid for the duration of the call.
        let status = unsafe {
            GetProcessAffinityMask(GetCurrentProcess(), &mut process_mask, &mut system_mask)
        };
        if status == 0 {
            return Err(AffinityError::Os(io::Error::last_os_error()));
        }
        ids(process_mask)
    }

    pub(super) fn set_thread_affinity(ids: &[usize]) -> Result<()> {
        single_group()?;
        if ids.is_empty() || ids.iter().any(|&id| id >= usize::BITS as usize) {
            return Err(AffinityError::Invalid);
        }
        let mut affinity = GROUP_AFFINITY::default();
        for &id in ids {
            affinity.Mask |= 1usize << id;
        }
        // SAFETY: current-thread pseudo-handle; reserved fields remain zero,
        // group is 0 after single-group check, mask is nonempty, all shifts
        // are bounded. Passing null for the optional previous mask is legal.
        let status =
            unsafe { SetThreadGroupAffinity(GetCurrentThread(), &affinity, std::ptr::null_mut()) };
        if status == 0 {
            return Err(AffinityError::Os(io::Error::last_os_error()));
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use super::{AffinityError, Result};
    pub(super) fn thread_affinity() -> Result<Vec<usize>> {
        Err(AffinityError::Unsupported)
    }
    pub(super) fn process_affinity() -> Result<Vec<usize>> {
        Err(AffinityError::Unsupported)
    }
    pub(super) fn set_thread_affinity(_: &[usize]) -> Result<()> {
        Err(AffinityError::Unsupported)
    }
}

pub(crate) fn thread_affinity() -> Result<Vec<usize>> {
    platform::thread_affinity()
}
pub(crate) fn process_affinity() -> Result<Vec<usize>> {
    platform::process_affinity()
}
pub(crate) fn set_thread_affinity(ids: &[usize]) -> Result<()> {
    platform::set_thread_affinity(ids)
}

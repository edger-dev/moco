//! Liveness for a process the daemon no longer owns.
//!
//! A re-adopted job is not our child, so `try_wait` cannot reap it and there is
//! no exit code to collect. All we can ask is whether *the same* process is
//! still there — and "same" is the whole problem, because pids are reused. The
//! guard is the pid's **start time**: recorded when the job is first spawned and
//! compared on every probe, so a recycled pid running something else is never
//! mistaken for the original job.
//!
//! implements: registry-is-node-state-on-disk

/// What a probe can say about a pid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    /// The pid exists and its start time matches the one recorded: same process.
    Alive,
    /// The pid is gone, or it exists but started at a different time — which
    /// means the original process ended and this pid was reused.
    Dead,
    /// This platform has no supported probe, so nothing can be asserted either
    /// way. Callers must not treat it as alive.
    Unsupported,
}

/// macOS probing through `libproc` and `mach`.
///
/// This is the one module in `moco-job` that reaches for FFI: `libc` gives no
/// safe wrapper for `proc_pidinfo`, and `/proc` does not exist on macOS. Every
/// `unsafe` block is local to this module, and the crate-wide `unsafe_code`
/// deny is relaxed only here.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "macOS libproc/mach FFI for process probing")]
mod macos {
    use std::ffi::CStr;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use super::{TICKS_PER_SECOND, Usage};

    /// `pbi_status` value for a process that has exited but not yet been reaped.
    /// Not named by `libc` (the header calls it `SZOMB`).
    const SZOMB: u32 = 5;

    /// Convert a `proc_pidinfo` return value into `Some` only when the whole
    /// structure was filled in.
    ///
    /// `proc_pidinfo` answers with the number of bytes written: a short read
    /// (a race with process exit, or a kernel that changed its mind) must not
    /// leave us reading uninitialised memory as fields.
    fn filled<T>(ret: libc::c_int) -> Option<()> {
        let expected = std::mem::size_of::<T>();
        let expected = libc::c_int::try_from(expected).ok()?;
        (ret == expected).then_some(())
    }

    fn task_all_info(pid: u32) -> Option<libc::proc_taskallinfo> {
        let pid = libc::c_int::try_from(pid).ok()?;
        let mut info: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
        let ret = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTASKALLINFO,
                0,
                (&raw mut info).cast::<libc::c_void>(),
                libc::c_int::try_from(std::mem::size_of::<libc::proc_taskallinfo>()).ok()?,
            )
        };
        filled::<libc::proc_taskallinfo>(ret)?;
        Some(info)
    }

    pub(super) fn stat_fields(pid: u32) -> Option<(char, u64)> {
        let info = task_all_info(pid)?;
        let state = if info.pbsd.pbi_status == SZOMB {
            'Z'
        } else {
            'R'
        };
        // Microseconds since the epoch on macOS; the field exists only to
        // identify *the same* process across a pid reuse, never to be compared
        // against another platform's clock.
        let start = info
            .pbsd
            .pbi_start_tvsec
            .saturating_mul(1_000_000)
            .saturating_add(info.pbsd.pbi_start_tvusec)
            .max(1);
        Some((state, start))
    }

    /// `mach_absolute_time` ticks are in `timebase.numer / timebase.denom`
    /// nanoseconds; cache the conversion factor, since it never changes for
    /// the life of the process.
    ///
    /// `libc` deprecates the `mach*` bindings in favour of the `mach2` crate;
    /// pulling in that crate for one call would be more dependency than the
    /// probe is worth, so the deprecation is acknowledged here instead.
    #[allow(
        deprecated,
        reason = "libc's mach bindings are deprecated in favour of the mach2 crate; not worth a new dependency"
    )]
    fn mach_timebase() -> Option<(u64, u64)> {
        static TIMEBASE: OnceLock<Option<(u64, u64)>> = OnceLock::new();
        *TIMEBASE.get_or_init(|| {
            let mut info: libc::mach_timebase_info = unsafe { std::mem::zeroed() };
            let ret = unsafe { libc::mach_timebase_info(&raw mut info) };
            (ret == 0 && info.denom != 0).then_some((u64::from(info.numer), u64::from(info.denom)))
        })
    }

    pub(super) fn usage(pid: u32) -> Option<Usage> {
        let info = task_all_info(pid)?;
        let (numer, denom) = mach_timebase()?;
        let total = info
            .ptinfo
            .pti_total_user
            .saturating_add(info.ptinfo.pti_total_system);
        let nanos = total.saturating_mul(numer) / denom;
        Some(Usage {
            cpu_ticks: nanos * TICKS_PER_SECOND / 1_000_000_000,
            rss_bytes: info.ptinfo.pti_resident_size,
        })
    }

    pub(super) fn cwd(pid: u32) -> Option<PathBuf> {
        let pid = libc::c_int::try_from(pid).ok()?;
        let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
        let ret = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                (&raw mut info).cast::<libc::c_void>(),
                libc::c_int::try_from(std::mem::size_of::<libc::proc_vnodepathinfo>()).ok()?,
            )
        };
        filled::<libc::proc_vnodepathinfo>(ret)?;
        let path =
            unsafe { CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast::<libc::c_char>()) };
        let text = path.to_str().ok()?;
        (!text.is_empty()).then(|| PathBuf::from(text))
    }
}

/// The process state character and start time from `/proc/<pid>/stat`.
///
/// Both fields are positional, and the process name (field 2) may itself contain
/// spaces and parentheses — so the scan starts after the **last** `')'` rather
/// than splitting the whole line. From there, field 3 (state) is index 0 and
/// field 22 (starttime) is index 19.
#[cfg(target_os = "linux")]
fn stat_fields(pid: u32) -> Option<(char, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.get(stat.rfind(')').map(|i| i + 1)?..)?;
    let mut fields = after_comm.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let start = fields.nth(18)?.parse().ok()?;
    Some((state, start))
}

#[cfg(target_os = "macos")]
fn stat_fields(pid: u32) -> Option<(char, u64)> {
    macos::stat_fields(pid)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn stat_fields(_pid: u32) -> Option<(char, u64)> {
    None
}

/// The kernel's start time for `pid`, in clock ticks since boot.
pub fn start_time(pid: u32) -> Option<u64> {
    stat_fields(pid).map(|(_, start)| start)
}

/// Assumed page size, for turning the kernel's RSS-in-pages into bytes.
///
/// 4 KiB on every platform this runs on. Hard-coded rather than reached for
/// through another dependency because this is a **sample, not an invoice**:
/// resource reporting here is advisory by contract, and being wrong by a page
/// size factor on an exotic kernel would be visible and harmless.
#[cfg(target_os = "linux")]
const PAGE_SIZE: u64 = 4096;

/// A point-in-time reading of what a process is consuming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// CPU time consumed since the process started, in clock ticks. A *rate*
    /// needs two of these; one on its own says nothing about load.
    pub cpu_ticks: u64,
    pub rss_bytes: u64,
}

/// What `pid` is consuming right now.
///
/// Read from `/proc/<pid>/stat`: fields 14 and 15 (user and system time) and
/// field 24 (resident set size, in pages). Positional like everything else in
/// that file, so the scan starts after the last `')'` — a process name may
/// contain spaces and parentheses.
#[cfg(target_os = "linux")]
pub fn usage(pid: u32) -> Option<Usage> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.get(stat.rfind(')').map(|i| i + 1)?..)?;
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    // Fields from 3 onward, so field N is at index N-3.
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    let rss_pages: u64 = fields.get(21)?.parse().ok()?;
    Some(Usage {
        cpu_ticks: utime + stime,
        rss_bytes: rss_pages * PAGE_SIZE,
    })
}

#[cfg(target_os = "macos")]
pub fn usage(pid: u32) -> Option<Usage> {
    macos::usage(pid)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn usage(_pid: u32) -> Option<Usage> {
    None
}

/// The working directory of `pid`, if it can be read.
///
/// `/proc/<pid>/cwd` is a symlink the kernel maintains, so this is the process's
/// *current* directory rather than the one it was started in — which is the
/// honest answer to "where does this run", and the only one available for a
/// process we did not start. Unreadable when the process belongs to another
/// user, which is a real answer too: not knowing beats inventing.
#[cfg(target_os = "linux")]
pub fn cwd(pid: u32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(target_os = "macos")]
pub fn cwd(pid: u32) -> Option<std::path::PathBuf> {
    macos::cwd(pid)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn cwd(_pid: u32) -> Option<std::path::PathBuf> {
    None
}

/// Clock ticks per second, for turning a tick delta into a percentage.
///
/// 100 on Linux effectively everywhere; same reasoning as `PAGE_SIZE`.
pub const TICKS_PER_SECOND: u64 = 100;

/// Whether the process recorded as `(pid, recorded_start)` is still running.
///
/// On a platform with no probe this is `Unsupported`, never `Alive`: a job whose
/// liveness cannot be established settles as `OutcomeUnknown` rather than being
/// reported as running forever.
pub fn liveness(pid: u32, recorded_start: u64) -> Liveness {
    if !PROBE_SUPPORTED {
        return Liveness::Unsupported;
    }
    match stat_fields(pid) {
        // A **zombie** has exited; its entry lingers only until someone reaps
        // it, and `/proc/<pid>/stat` is still perfectly readable meanwhile. It
        // is dead, and reporting it alive would leave a `wait` polling forever.
        Some(('Z', _)) => Liveness::Dead,
        Some((_, now)) if now == recorded_start => Liveness::Alive,
        // Either the pid is gone, or it is a different process wearing it.
        _ => Liveness::Dead,
    }
}

/// Whether this platform can answer [`liveness`] at all.
pub const PROBE_SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_pid_is_alive_against_its_recorded_start() {
        if !PROBE_SUPPORTED {
            return;
        }
        let pid = std::process::id();
        let start = start_time(pid).expect("own start time is readable");
        assert_eq!(liveness(pid, start), Liveness::Alive);
    }

    #[test]
    fn a_mismatched_start_time_is_dead_not_alive() {
        if !PROBE_SUPPORTED {
            return;
        }
        let pid = std::process::id();
        let start = start_time(pid).expect("own start time is readable");
        // Same pid, different start: exactly the pid-reuse case.
        assert_eq!(liveness(pid, start.wrapping_add(1)), Liveness::Dead);
    }
}

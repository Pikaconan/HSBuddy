//! CPU seconds (kernel + user) and working set of the current process.
use windows::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

pub fn metrics() -> (f64, usize) {
    let (mut created, mut end, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let mut mem = PROCESS_MEMORY_COUNTERS::default();
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    unsafe {
        let process = GetCurrentProcess();
        GetProcessTimes(process, &mut created, &mut end, &mut kernel, &mut user).unwrap();
        K32GetProcessMemoryInfo(process, &mut mem, std::mem::size_of_val(&mem) as u32)
            .ok()
            .unwrap();
    }
    (
        (ticks(kernel) + ticks(user)) as f64 / 10_000_000.0,
        mem.WorkingSetSize,
    )
}

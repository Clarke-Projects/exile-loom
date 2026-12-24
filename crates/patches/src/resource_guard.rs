//! Keep long-running local patch work from making the desktop unresponsive.
//! Linux PSI measures actual stalled workload, unlike swap occupancy alone.
//! A full cache or inactive swapped pages are not by themselves a reason to
//! reject an update. Unknown platform metrics do not masquerade as zero.
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
struct Pressure {
    available_kib: Option<u64>,
    swap_free_kib: Option<u64>,
    swap_total_kib: Option<u64>,
    memory_full: Option<f64>,
    io_full: Option<f64>,
}
impl Pressure {
    fn parse(mem: &str, memory: &str, io: &str) -> Self {
        let read = |key| {
            mem.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name != key {
                    return None;
                }
                let mut fields = value.split_whitespace();
                let n = fields.next()?.parse().ok()?;
                (fields.next()? == "kB").then_some(n)
            })
        };
        let full = |input: &str| {
            let line = input.lines().find(|line| line.starts_with("full "))?;
            let value = line
                .split_whitespace()
                .find_map(|field| field.strip_prefix("avg10="))?
                .parse::<f64>()
                .ok()?;
            (value.is_finite() && (0.0..=100.0).contains(&value)).then_some(value)
        };
        Self {
            available_kib: read("MemAvailable"),
            swap_free_kib: read("SwapFree"),
            swap_total_kib: read("SwapTotal"),
            memory_full: full(memory),
            io_full: full(io),
        }
    }
    fn observe() -> Self {
        Self::parse(
            &std::fs::read_to_string("/proc/meminfo").unwrap_or_default(),
            &std::fs::read_to_string("/proc/pressure/memory").unwrap_or_default(),
            &std::fs::read_to_string("/proc/pressure/io").unwrap_or_default(),
        )
    }
    fn hazardous(self) -> bool {
        let low_ram = self.available_kib.is_some_and(|n| n < 768 * 1024);
        let low_swap = self.swap_total_kib.is_some_and(|n| n > 0)
            && self.swap_free_kib.is_some_and(|n| n < 768 * 1024);
        let stalled = self.memory_full.is_some_and(|n| n >= 10.0);
        let io_stalled = self.io_full.is_some_and(|n| n >= 50.0);
        // High I/O contention alone can arise from another application, so
        // require actual memory pressure too. Fully occupied idle swap alone
        // is not a failure. Very low MemAvailable is independently unsafe.
        low_ram
            || (stalled && low_swap)
            || (io_stalled && self.memory_full.is_some_and(|n| n >= 5.0) && low_swap)
    }
    fn reason(self) -> String {
        let mib = |n: Option<u64>| n.map_or("unknown".to_owned(), |v| (v / 1024).to_string());
        let percent = |n: Option<f64>| n.map_or("unknown".to_owned(), |v| format!("{v:.1}%"));
        format!(
            "Patch work paused because the system is under memory/I/O pressure (available memory {} MiB, free swap {} MiB, memory stalls {}, I/O stalls {}). Wait for the system to recover and retry Pull. Verified acquired archives and the active catalog are unchanged.",
            mib(self.available_kib),
            mib(self.swap_free_kib),
            percent(self.memory_full),
            percent(self.io_full)
        )
    }
}

/// A boundary check before starting a heavy phase. Idle occupied swap alone
/// does not block the user. Sustained pressure during a child is handled by
/// the guard below so that only that child's private work is interrupted.
pub fn before_heavy_phase() -> Result<(), String> {
    let p = Pressure::observe();
    if p.hazardous() {
        Err(p.reason())
    } else {
        Ok(())
    }
}

pub(crate) struct ExportPressure {
    last: Option<Instant>,
    bad_samples: u8,
}
impl ExportPressure {
    pub(crate) fn new() -> Self {
        Self {
            last: None,
            bad_samples: 0,
        }
    }
    fn sample(&mut self, now: Instant, p: Pressure) -> Result<(), String> {
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
        {
            return Ok(());
        }
        self.last = Some(now);
        self.bad_samples = if p.hazardous() {
            self.bad_samples.saturating_add(1)
        } else {
            0
        };
        if self.bad_samples >= 3 {
            Err(p.reason())
        } else {
            Ok(())
        }
    }
    pub(crate) fn check(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
        {
            return Ok(());
        }
        self.sample(now, Pressure::observe())
    }
}

/// Linux nice is per-thread; keep the GTK main thread at its regular
/// scheduling priority. This is best-effort, not a system-wide setting.
pub fn lower_worker_priority() {
    #[cfg(target_os = "linux")]
    unsafe {
        // Both calls are local, non-allocating syscalls. Failure is benign
        // (e.g. restricted container); never change other processes.
        libc::nice(10);
        let _ = libc::syscall(libc::SYS_ioprio_set, 1, 0, (2 << 13) | 7);
    }
}
pub(crate) fn background_export(command: &mut Command) {
    // Upstream v1.17.5 uses Rayon. Limit its default worker pool instead of
    // using every logical CPU; outputs remain independently verified.
    command.env("RAYON_NUM_THREADS", "2");
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: pre_exec only performs nice/ioprio local syscalls, without
        // locking/allocating/Rust runtime work in the between-fork-and-exec child.
        unsafe {
            command.pre_exec(|| {
                lower_worker_priority();
                Ok(())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_swap_is_not_pressure_and_observed_stall_is() {
        let mem = "MemAvailable: 7900000 kB\nSwapFree: 264000 kB\nSwapTotal: 16300000 kB\n";
        let idle = Pressure::parse(
            mem,
            "full avg10=0.00 avg60=0.00",
            "full avg10=0.47 avg60=4.70",
        );
        assert!(!idle.hazardous());
        let bad = Pressure::parse(
            mem,
            "full avg10=28.98 avg60=15.37",
            "full avg10=81.50 avg60=55.55",
        );
        assert!(bad.hazardous());
        assert!(!Pressure::parse("", "full avg10=NaN", "full avg10=30").hazardous());
        assert!(Pressure::parse("MemAvailable: 500000 kB", "", "").hazardous());
    }
    #[test]
    fn sustained_pressure_requires_separate_samples_and_recovers() {
        let bad = Pressure {
            available_kib: Some(500_000),
            ..Default::default()
        };
        let mut guard = ExportPressure::new();
        let now = Instant::now();
        assert!(guard.sample(now, bad).is_ok());
        assert!(guard.sample(now + Duration::from_millis(100), bad).is_ok());
        assert!(guard.sample(now + Duration::from_secs(1), bad).is_ok());
        assert!(
            guard
                .sample(now + Duration::from_secs(2), Pressure::default())
                .is_ok()
        );
        assert!(guard.sample(now + Duration::from_secs(3), bad).is_ok());
        assert!(guard.sample(now + Duration::from_secs(4), bad).is_ok());
        assert!(guard.sample(now + Duration::from_secs(5), bad).is_err());
    }
}

//! Process metrics collection.

use std::time::Instant;

/// Process metrics
#[derive(Debug, Clone, Default)]
pub struct ProcessMetrics {
    /// Timestamp
    pub timestamp: Option<Instant>,

    /// Process ID
    pub pid: u32,

    /// Memory RSS (bytes)
    pub memory_rss_bytes: u64,

    /// Memory VMS (bytes)
    pub memory_vms_bytes: u64,

    /// Memory percentage
    pub memory_pct: f32,

    /// CPU percentage
    pub cpu_pct: f32,

    /// User CPU time (ms)
    pub cpu_user_time_ms: u64,

    /// System CPU time (ms)
    pub cpu_system_time_ms: u64,

    /// Number of threads
    pub num_threads: u32,

    /// Number of file descriptors
    pub num_fds: u32,
}

/// Process monitor for tracking gateway process metrics
pub struct ProcessMonitor {
    pid: Option<u32>,
    last_cpu_time: Option<(u64, u64)>, // (user, system)
    last_check: Option<Instant>,
}

impl ProcessMonitor {
    /// Create a new process monitor
    pub fn new() -> Self {
        Self {
            pid: None,
            last_cpu_time: None,
            last_check: None,
        }
    }

    /// Set the PID to monitor
    pub fn set_pid(&mut self, pid: u32) {
        self.pid = Some(pid);
        self.last_cpu_time = None;
        self.last_check = None;
    }

    /// Get the monitored PID
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Collect current metrics
    pub fn collect(&mut self) -> Option<ProcessMetrics> {
        let pid = self.pid?;

        #[cfg(target_os = "linux")]
        {
            self.collect_linux(pid)
        }

        #[cfg(not(target_os = "linux"))]
        {
            // Return stub metrics on non-Linux
            Some(ProcessMetrics {
                timestamp: Some(Instant::now()),
                pid,
                ..Default::default()
            })
        }
    }

    #[cfg(target_os = "linux")]
    fn collect_linux(&mut self, pid: u32) -> Option<ProcessMetrics> {
        use procfs::prelude::*;
        use procfs::process::Process;

        let process = Process::new(pid as i32).ok()?;
        let stat = process.stat().ok()?;
        let statm = process.statm().ok()?;

        // Get page size for memory calculations
        let page_size = procfs::page_size();

        // Memory metrics
        let memory_rss_bytes = statm.resident as u64 * page_size;
        let memory_vms_bytes = statm.size as u64 * page_size;

        // Calculate memory percentage
        let meminfo = procfs::Meminfo::current().ok()?;
        let total_memory = meminfo.mem_total;
        let memory_pct = (memory_rss_bytes as f32 / total_memory as f32) * 100.0;

        // CPU metrics
        let user_time_ms = (stat.utime * 1000) / procfs::ticks_per_second();
        let system_time_ms = (stat.stime * 1000) / procfs::ticks_per_second();

        // Calculate CPU percentage
        let cpu_pct = if let (Some((last_user, last_sys)), Some(last_check)) =
            (self.last_cpu_time, self.last_check)
        {
            let elapsed_ms = last_check.elapsed().as_millis() as u64;
            if elapsed_ms > 0 {
                let user_delta = user_time_ms.saturating_sub(last_user);
                let sys_delta = system_time_ms.saturating_sub(last_sys);
                let total_delta = user_delta + sys_delta;
                (total_delta as f32 / elapsed_ms as f32) * 100.0
            } else {
                0.0
            }
        } else {
            0.0
        };

        // Update last values
        self.last_cpu_time = Some((user_time_ms, system_time_ms));
        self.last_check = Some(Instant::now());

        // Thread count
        let num_threads = stat.num_threads as u32;

        // File descriptor count
        let num_fds = process.fd_count().unwrap_or(0) as u32;

        Some(ProcessMetrics {
            timestamp: Some(Instant::now()),
            pid,
            memory_rss_bytes,
            memory_vms_bytes,
            memory_pct,
            cpu_pct,
            cpu_user_time_ms: user_time_ms,
            cpu_system_time_ms: system_time_ms,
            num_threads,
            num_fds,
        })
    }
}

impl Default for ProcessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

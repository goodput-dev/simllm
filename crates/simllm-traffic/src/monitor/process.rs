//! Process metrics collection.

use std::collections::HashMap;
use std::time::Instant;

/// Process metrics (aggregated across master + workers)
#[derive(Debug, Clone, Default)]
pub struct ProcessMetrics {
    /// Timestamp
    pub timestamp: Option<Instant>,

    /// Master process ID
    pub pid: u32,

    /// Number of worker processes
    pub num_workers: u32,

    /// Memory RSS (bytes) - aggregated across all processes
    pub memory_rss_bytes: u64,

    /// Memory VMS (bytes) - aggregated
    pub memory_vms_bytes: u64,

    /// Memory percentage - aggregated
    pub memory_pct: f32,

    /// CPU percentage - aggregated across all processes
    pub cpu_pct: f32,

    /// User CPU time (ms) - aggregated
    pub cpu_user_time_ms: u64,

    /// System CPU time (ms) - aggregated
    pub cpu_system_time_ms: u64,

    /// Number of threads - aggregated
    pub num_threads: u32,

    /// Number of file descriptors - aggregated
    pub num_fds: u32,
}

/// Process monitor for tracking gateway process metrics (master + workers)
pub struct ProcessMonitor {
    master_pid: Option<u32>,
    /// CPU times per PID for delta calculation
    last_cpu_times: HashMap<u32, (u64, u64)>,
    last_check: Option<Instant>,
}

impl ProcessMonitor {
    /// Create a new process monitor
    pub fn new() -> Self {
        Self {
            master_pid: None,
            last_cpu_times: HashMap::new(),
            last_check: None,
        }
    }

    /// Set the master PID to monitor (will also discover child workers)
    pub fn set_pid(&mut self, pid: u32) {
        self.master_pid = Some(pid);
        self.last_cpu_times.clear();
        self.last_check = None;
    }

    /// Get the monitored master PID
    pub fn pid(&self) -> Option<u32> {
        self.master_pid
    }

    /// Collect current metrics (aggregated across master + workers)
    pub fn collect(&mut self) -> Option<ProcessMetrics> {
        let master_pid = self.master_pid?;

        #[cfg(target_os = "linux")]
        {
            self.collect_linux(master_pid)
        }

        #[cfg(not(target_os = "linux"))]
        {
            // Return stub metrics on non-Linux
            Some(ProcessMetrics {
                timestamp: Some(Instant::now()),
                pid: master_pid,
                ..Default::default()
            })
        }
    }

    #[cfg(target_os = "linux")]
    fn discover_children(&self, parent_pid: u32) -> Vec<u32> {
        use procfs::process::all_processes;

        all_processes()
            .ok()
            .map(|procs| {
                procs
                    .filter_map(|p| p.ok())
                    .filter(|p| {
                        p.stat()
                            .ok()
                            .map(|s| s.ppid as u32 == parent_pid)
                            .unwrap_or(false)
                    })
                    .map(|p| p.pid() as u32)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(target_os = "linux")]
    fn collect_single(
        &mut self,
        pid: u32,
        total_memory: u64,
        page_size: u64,
    ) -> Option<SingleProcessMetrics> {
        use procfs::process::Process;

        let process = Process::new(pid as i32).ok()?;
        let stat = process.stat().ok()?;
        let statm = process.statm().ok()?;

        // Memory metrics
        let memory_rss_bytes = statm.resident as u64 * page_size;
        let memory_vms_bytes = statm.size as u64 * page_size;
        let memory_pct = (memory_rss_bytes as f32 / total_memory as f32) * 100.0;

        // CPU metrics
        let user_time_ms = (stat.utime * 1000) / procfs::ticks_per_second();
        let system_time_ms = (stat.stime * 1000) / procfs::ticks_per_second();

        // Calculate CPU percentage based on delta from last check
        let cpu_pct = if let (Some(&(last_user, last_sys)), Some(last_check)) =
            (self.last_cpu_times.get(&pid), self.last_check)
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

        // Update CPU time tracking for this PID
        self.last_cpu_times
            .insert(pid, (user_time_ms, system_time_ms));

        // Thread count
        let num_threads = stat.num_threads as u32;

        // File descriptor count
        let num_fds = process.fd_count().unwrap_or(0) as u32;

        Some(SingleProcessMetrics {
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

    #[cfg(target_os = "linux")]
    fn collect_linux(&mut self, master_pid: u32) -> Option<ProcessMetrics> {
        use procfs::{Current, Meminfo};

        // Get system info
        let meminfo = Meminfo::current().ok()?;
        let total_memory = meminfo.mem_total;
        let page_size = procfs::page_size();

        // Discover child worker processes
        let worker_pids = self.discover_children(master_pid);
        let num_workers = worker_pids.len() as u32;

        // Collect metrics from all processes (master + workers)
        let all_pids: Vec<u32> = std::iter::once(master_pid)
            .chain(worker_pids.into_iter())
            .collect();

        // Aggregate metrics
        let mut total_rss = 0u64;
        let mut total_vms = 0u64;
        let mut total_mem_pct = 0.0f32;
        let mut total_cpu = 0.0f32;
        let mut total_user_time = 0u64;
        let mut total_sys_time = 0u64;
        let mut total_threads = 0u32;
        let mut total_fds = 0u32;

        for pid in &all_pids {
            if let Some(metrics) = self.collect_single(*pid, total_memory, page_size) {
                total_rss += metrics.memory_rss_bytes;
                total_vms += metrics.memory_vms_bytes;
                total_mem_pct += metrics.memory_pct;
                total_cpu += metrics.cpu_pct;
                total_user_time += metrics.cpu_user_time_ms;
                total_sys_time += metrics.cpu_system_time_ms;
                total_threads += metrics.num_threads;
                total_fds += metrics.num_fds;
            }
        }

        // Update last check time
        self.last_check = Some(Instant::now());

        // Clean up stale PID entries
        let active_pids: std::collections::HashSet<u32> = all_pids.into_iter().collect();
        self.last_cpu_times
            .retain(|pid, _| active_pids.contains(pid));

        Some(ProcessMetrics {
            timestamp: Some(Instant::now()),
            pid: master_pid,
            num_workers,
            memory_rss_bytes: total_rss,
            memory_vms_bytes: total_vms,
            memory_pct: total_mem_pct,
            cpu_pct: total_cpu,
            cpu_user_time_ms: total_user_time,
            cpu_system_time_ms: total_sys_time,
            num_threads: total_threads,
            num_fds: total_fds,
        })
    }
}

/// Internal struct for single process metrics
#[cfg(target_os = "linux")]
struct SingleProcessMetrics {
    memory_rss_bytes: u64,
    memory_vms_bytes: u64,
    memory_pct: f32,
    cpu_pct: f32,
    cpu_user_time_ms: u64,
    cpu_system_time_ms: u64,
    num_threads: u32,
    num_fds: u32,
}

impl Default for ProcessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

//! Shared load control between the coordinator and the users.
//!
//! Two modes, switched by the scenario's load plan at run time:
//!
//! - **Closed loop** (no `target_rps`): the first `active_users` users each
//!   send a turn, wait their think time and repeat.
//! - **Paced** (`target_rps` set): the coordinator issues arrivals at the
//!   target rate. Each arrival is handed to a user that has finished its
//!   think time and is waiting (longest-waiting first). If no user is ready,
//!   the coordinator adds a user (up to `active_users`, then counts the
//!   arrival as dropped).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::sync::{watch, Semaphore};

/// Control state published to users.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlState {
    /// Users with an index below this may send.
    pub active_users: u32,
    /// Arrivals are paced by the coordinator.
    pub paced: bool,
    /// No new turns.
    pub paused: bool,
}

impl Default for ControlState {
    fn default() -> Self {
        Self {
            active_users: u32::MAX,
            paced: false,
            paused: false,
        }
    }
}

/// What happened to a paced arrival.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// A ready user takes it.
    Served,
    /// No user is ready: the caller adds one or drops the arrival.
    NoReadyUser,
}

/// Load control shared by the coordinator and all users.
pub struct LoadControl {
    state: watch::Sender<ControlState>,
    tickets: Semaphore,
    ready: AtomicUsize,
    /// Arrivals issued but not yet taken by a user.
    issued: AtomicUsize,
    manual_pause: AtomicBool,
}

impl Default for LoadControl {
    fn default() -> Self {
        Self::new()
    }
}

impl LoadControl {
    /// Closed loop, every user active.
    pub fn new() -> Self {
        let (state, _) = watch::channel(ControlState::default());
        Self {
            state,
            tickets: Semaphore::new(0),
            ready: AtomicUsize::new(0),
            issued: AtomicUsize::new(0),
            manual_pause: AtomicBool::new(false),
        }
    }

    /// Current state
    pub fn state(&self) -> ControlState {
        *self.state.borrow()
    }

    /// Publish a new state (no-op if unchanged). Leaving paced mode or
    /// pausing discards arrivals nobody has taken yet.
    pub fn set(&self, mut next: ControlState) {
        next.paused |= self.manual_pause.load(Ordering::Relaxed);
        if !next.paced || next.paused {
            self.clear_tickets();
        }
        self.state.send_if_modified(|cur| {
            if *cur == next {
                false
            } else {
                *cur = next;
                true
            }
        });
    }

    /// Toggle a manual pause (the TUI's `p` key). Returns the new value.
    pub fn toggle_manual_pause(&self) -> bool {
        let paused = !self.manual_pause.fetch_xor(true, Ordering::Relaxed);
        let mut s = self.state();
        s.paused = paused;
        self.set(s);
        paused
    }

    /// Whether the manual pause is on.
    pub fn manually_paused(&self) -> bool {
        self.manual_pause.load(Ordering::Relaxed)
    }

    fn clear_tickets(&self) {
        let n = self.tickets.available_permits();
        if n > 0 {
            let forgotten = self.tickets.forget_permits(n);
            sub_saturating(&self.issued, forgotten);
        }
    }

    /// Users waiting for a paced arrival.
    pub fn ready_users(&self) -> usize {
        self.ready.load(Ordering::Relaxed)
    }

    /// Issue one paced arrival.
    pub fn arrival(&self) -> Arrival {
        let ready = self.ready.load(Ordering::Acquire);
        if ready > self.issued.load(Ordering::Acquire) {
            self.issued.fetch_add(1, Ordering::AcqRel);
            self.tickets.add_permits(1);
            Arrival::Served
        } else {
            Arrival::NoReadyUser
        }
    }

    /// Wait until user `index` may start its next turn. Returns `false` on
    /// shutdown.
    pub async fn admit(&self, index: u32, shutdown: &mut watch::Receiver<bool>) -> bool {
        let mut rx = self.state.subscribe();
        loop {
            if *shutdown.borrow() {
                return false;
            }
            let st = *rx.borrow_and_update();
            if st.paused || index >= st.active_users {
                tokio::select! {
                    r = rx.changed() => if r.is_err() { return false },
                    _ = shutdown.changed() => {}
                }
                continue;
            }
            if !st.paced {
                return true;
            }

            self.ready.fetch_add(1, Ordering::AcqRel);
            let outcome = tokio::select! {
                permit = self.tickets.acquire() => match permit {
                    Ok(p) => {
                        p.forget();
                        sub_saturating(&self.issued, 1);
                        Some(true)
                    }
                    Err(_) => Some(false),
                },
                r = rx.changed() => if r.is_err() { Some(false) } else { None },
                _ = shutdown.changed() => None,
            };
            self.ready.fetch_sub(1, Ordering::AcqRel);
            if let Some(admitted) = outcome {
                return admitted;
            }
        }
    }
}

fn sub_saturating(a: &AtomicUsize, n: usize) {
    let mut cur = a.load(Ordering::Acquire);
    loop {
        match a.compare_exchange_weak(
            cur,
            cur.saturating_sub(n),
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return,
            Err(actual) => cur = actual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn closed_loop_admits_active_users_only() {
        let c = Arc::new(LoadControl::new());
        let (_tx, mut rx) = watch::channel(false);
        c.set(ControlState {
            active_users: 2,
            paced: false,
            paused: false,
        });
        assert!(c.admit(1, &mut rx).await);

        let c2 = c.clone();
        let mut rx2 = rx.clone();
        let waiting = tokio::spawn(async move { c2.admit(5, &mut rx2).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiting.is_finished(), "user 5 is inactive");
        c.set(ControlState {
            active_users: 10,
            paced: false,
            paused: false,
        });
        assert!(tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap());
    }

    #[tokio::test]
    async fn paced_arrivals_go_to_ready_users() {
        let c = Arc::new(LoadControl::new());
        let (_tx, rx) = watch::channel(false);
        c.set(ControlState {
            active_users: 10,
            paced: true,
            paused: false,
        });
        assert_eq!(c.arrival(), Arrival::NoReadyUser);

        let mut handles = Vec::new();
        for i in 0..3 {
            let c = c.clone();
            let mut rx = rx.clone();
            handles.push(tokio::spawn(async move { c.admit(i, &mut rx).await }));
        }
        while c.ready_users() < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(c.arrival(), Arrival::Served);
        assert_eq!(c.arrival(), Arrival::Served);
        tokio::time::sleep(Duration::from_millis(20)).await;
        let done = handles.iter().filter(|h| h.is_finished()).count();
        assert_eq!(done, 2);
        assert_eq!(c.arrival(), Arrival::Served);
        assert_eq!(c.arrival(), Arrival::NoReadyUser);
        for h in handles {
            assert!(h.await.unwrap());
        }
    }

    #[tokio::test]
    async fn pause_blocks_and_shutdown_releases() {
        let c = Arc::new(LoadControl::new());
        let (tx, rx) = watch::channel(false);
        assert!(c.toggle_manual_pause());
        let c2 = c.clone();
        let mut rx2 = rx.clone();
        let h = tokio::spawn(async move { c2.admit(0, &mut rx2).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!h.is_finished());
        tx.send(true).unwrap();
        assert!(!h.await.unwrap());
    }
}

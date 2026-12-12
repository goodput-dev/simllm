//! Traffic coordinator - manages users and applies the scenario's load plan.

use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::{Arrival, ControlState, LoadControl, RequestResult, TrafficWorker, WorkerContext};
use crate::config::TrafficConfig;
use crate::gateway::{build_gateway, Gateway};
use crate::monitor::{LoadStatus, MetricsCollector};
use crate::prompt::PromptRegistry;
use crate::scenario::{LoadPlan, ScenarioConfig};
use crate::user::PersonaConfig;

/// How often the coordinator re-evaluates the load plan.
const CONTROL_TICK: Duration = Duration::from_millis(50);

/// Creates users on demand; shared between the coordinator and its
/// dispatcher task.
struct UserPool {
    personas: Vec<PersonaConfig>,
    /// Persona index of each configured user, in order.
    base_assignment: Vec<usize>,
    base_seed: u64,
    ctx: WorkerContext,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl UserPool {
    fn len(&self) -> u32 {
        self.handles.lock().len() as u32
    }

    /// Seed and persona of user `index`. The configured users keep the
    /// seeds of earlier releases; users beyond them cycle through the
    /// configured users' personas, so the persona mix stays the same.
    fn spec(&self, index: u32) -> (u64, usize) {
        let base = self.base_assignment.len().max(1) as u32;
        if index < base {
            let persona = self.base_assignment[index as usize];
            let first_of_persona = self
                .base_assignment
                .iter()
                .position(|p| *p == persona)
                .unwrap_or(0) as u32;
            let i = index - first_of_persona;
            (
                self.base_seed.wrapping_add(index as u64 * 1000 + i as u64),
                persona,
            )
        } else {
            let persona = self.base_assignment[(index % base) as usize];
            (
                self.base_seed
                    .wrapping_add(0x9E37_79B9_7F4A_7C15)
                    .wrapping_add(index as u64 * 1000),
                persona,
            )
        }
    }

    fn spawn(&self, pre_admitted: bool) -> u32 {
        let mut handles = self.handles.lock();
        let index = handles.len() as u32;
        let (seed, persona) = self.spec(index);
        let mut worker = TrafficWorker::new(
            index,
            seed,
            self.personas[persona].clone(),
            self.ctx.clone(),
        );
        if pre_admitted {
            worker = worker.pre_admitted();
        }
        handles.push(tokio::spawn(worker.run()));
        index
    }

    fn ensure(&self, users: u32) {
        while self.len() < users {
            self.spawn(false);
        }
    }
}

/// Traffic coordinator that manages workers
pub struct TrafficCoordinator {
    config: TrafficConfig,
    gateway: Arc<dyn Gateway>,
    prompt_registry: Arc<PromptRegistry>,
    result_tx: mpsc::Sender<RequestResult>,
    result_rx: mpsc::Receiver<RequestResult>,
    shutdown_tx: watch::Sender<bool>,
    shutdown_rx: watch::Receiver<bool>,
    collector: Arc<MetricsCollector>,
    control: Arc<LoadControl>,
    pool: Option<Arc<UserPool>>,
    dispatcher: Option<JoinHandle<()>>,
}

impl TrafficCoordinator {
    /// Create a new traffic coordinator
    pub async fn new(
        config: TrafficConfig,
        collector: Arc<MetricsCollector>,
    ) -> anyhow::Result<Self> {
        let gateway = build_gateway(&config.gateway);
        Self::with_gateway(config, collector, gateway)
    }

    /// Create a coordinator that sends to `gateway` (for tests and embedding)
    pub fn with_gateway(
        config: TrafficConfig,
        collector: Arc<MetricsCollector>,
        gateway: Arc<dyn Gateway>,
    ) -> anyhow::Result<Self> {
        let prompt_registry = Arc::new(PromptRegistry::from_config(&config.prompts)?);
        let (result_tx, result_rx) = mpsc::channel(10000);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        Ok(Self {
            config,
            gateway,
            prompt_registry,
            result_tx,
            result_rx,
            shutdown_tx,
            shutdown_rx,
            collector,
            control: Arc::new(LoadControl::new()),
            pool: None,
            dispatcher: None,
        })
    }

    /// Get the result receiver for collecting metrics
    /// Note: Must be called before start() as workers clone the sender
    pub fn take_result_rx(&mut self) -> mpsc::Receiver<RequestResult> {
        let (_new_tx, new_rx) = mpsc::channel(1);
        std::mem::replace(&mut self.result_rx, new_rx)
    }

    /// Get the gateway
    pub fn gateway(&self) -> &Arc<dyn Gateway> {
        &self.gateway
    }

    /// Get the config
    pub fn config(&self) -> &TrafficConfig {
        &self.config
    }

    /// Shared load control (pause, current state)
    pub fn control(&self) -> &Arc<LoadControl> {
        &self.control
    }

    fn make_pool(&self) -> Arc<UserPool> {
        let mut base_assignment = Vec::new();
        for (i, p) in self.config.personas.iter().enumerate() {
            base_assignment.extend(std::iter::repeat_n(i, p.concurrent_users as usize));
        }
        Arc::new(UserPool {
            personas: self.config.personas.clone(),
            base_assignment,
            base_seed: self.config.seed.unwrap_or(42),
            ctx: WorkerContext {
                gateway: self.gateway.clone(),
                prompt_registry: self.prompt_registry.clone(),
                model_config: self.config.model_selection.clone(),
                result_tx: self.result_tx.clone(),
                shutdown_rx: self.shutdown_rx.clone(),
                collector: self.collector.clone(),
                control: self.control.clone(),
            },
            handles: Mutex::new(Vec::new()),
        })
    }

    /// Start every configured user in closed loop, with no load plan.
    pub async fn start(&mut self) -> anyhow::Result<()> {
        let pool = self.make_pool();
        let users = self.config.total_concurrent_users();
        self.control.set(ControlState {
            active_users: users,
            paced: false,
            paused: false,
        });
        pool.ensure(users);
        tracing::info!(workers = users, "Started traffic generation");
        self.pool = Some(pool);
        Ok(())
    }

    /// Start traffic shaped by `scenario` over `total`. Returns immediately;
    /// a background task applies the plan until `total` has passed or
    /// [`stop`](Self::stop) is called.
    pub async fn start_scenario(
        &mut self,
        scenario: &ScenarioConfig,
        total: Duration,
    ) -> anyhow::Result<()> {
        let base_users = self.config.total_concurrent_users();
        let plan = LoadPlan::new(scenario, total, base_users)?;
        for ev in plan.unsupported_events() {
            tracing::warn!(at = ?ev.at, "Scenario event not applied: {}", ev.description);
        }

        let pool = self.make_pool();
        // The configured users exist from the start (inactive until the
        // plan admits them).
        pool.ensure(base_users.min(plan.max_users()));

        let first = plan.at(Duration::ZERO);
        self.apply(&first);

        tracing::info!(
            scenario = %scenario.name,
            users = base_users,
            max_users = plan.max_users(),
            paced = plan.is_paced(),
            "Started traffic generation"
        );

        let task = Dispatcher {
            plan,
            pool: pool.clone(),
            control: self.control.clone(),
            collector: self.collector.clone(),
            shutdown: self.shutdown_rx.clone(),
        };
        self.dispatcher = Some(tokio::spawn(task.run()));
        self.pool = Some(pool);
        Ok(())
    }

    fn apply(&self, target: &crate::scenario::LoadTarget) {
        self.control.set(ControlState {
            active_users: target.active_users,
            paced: target.target_rps.is_some(),
            paused: target.paused,
        });
    }

    /// Stop traffic generation
    pub async fn stop(&mut self) {
        let _ = self.shutdown_tx.send(true);

        if let Some(d) = self.dispatcher.take() {
            let _ = d.await;
        }

        // Wait for workers to finish (with timeout)
        if let Some(pool) = self.pool.take() {
            // In-flight streams get 5 s in all to finish, then are dropped.
            let handles: Vec<_> = pool.handles.lock().drain(..).collect();
            let deadline = Instant::now() + Duration::from_secs(5);
            for handle in handles {
                let abort = handle.abort_handle();
                if tokio::time::timeout_at(deadline, handle).await.is_err() {
                    abort.abort();
                }
            }
        }

        tracing::info!("Stopped traffic generation");
    }

    /// Run a scenario to completion (its duration, or until shutdown)
    pub async fn run_scenario(&mut self, scenario: &ScenarioConfig) -> anyhow::Result<()> {
        let total = scenario.duration.to_duration()?;
        self.start_scenario(scenario, total).await?;
        let mut shutdown = self.shutdown_rx.clone();
        tokio::select! {
            _ = tokio::time::sleep(total) => {}
            _ = shutdown.changed() => {}
        }
        self.stop().await;
        Ok(())
    }

    /// Check gateway health
    pub async fn check_health(&self) -> anyhow::Result<()> {
        let status = self.gateway.health_check().await?;
        if !status.healthy {
            anyhow::bail!(
                "Gateway is not healthy: {}",
                status.details.unwrap_or_default()
            );
        }
        Ok(())
    }
}

/// Background task: samples the plan, publishes control state, issues paced
/// arrivals and adds users when needed.
struct Dispatcher {
    plan: LoadPlan,
    pool: Arc<UserPool>,
    control: Arc<LoadControl>,
    collector: Arc<MetricsCollector>,
    shutdown: watch::Receiver<bool>,
}

impl Dispatcher {
    async fn run(mut self) {
        let start = Instant::now();
        let total = self.plan.total();
        let mut last = start;
        let mut credit = 0.0_f64;

        loop {
            if *self.shutdown.borrow() {
                break;
            }
            let now = Instant::now();
            let elapsed = now - start;
            if elapsed >= total {
                // Run over: no new turns.
                self.control.set(ControlState {
                    active_users: 0,
                    paced: false,
                    paused: true,
                });
                break;
            }

            let target = self.plan.at(elapsed);
            let paced = target.target_rps.is_some();
            self.control.set(ControlState {
                active_users: target.active_users,
                paced,
                paused: target.paused,
            });
            let paused = self.control.state().paused;

            if !paced {
                self.pool.ensure(target.active_users);
            }

            let mut sleep_for = CONTROL_TICK;
            match target.target_rps {
                Some(rps) if !paused && rps > 0.0 => {
                    credit += rps * (now - last).as_secs_f64();
                    // Never burst more than one second of backlog.
                    credit = credit.min(rps.max(1.0));
                    while credit >= 1.0 {
                        credit -= 1.0;
                        self.arrival(target.active_users);
                    }
                    let until_next = Duration::from_secs_f64((1.0 - credit) / rps);
                    sleep_for = until_next.clamp(Duration::from_millis(1), CONTROL_TICK);
                }
                _ => credit = 0.0,
            }
            last = now;

            self.collector.set_load_status(LoadStatus {
                phase: target.phase,
                target_rps: target.target_rps,
                active_users: if paced {
                    self.pool.len().min(target.active_users)
                } else {
                    target.active_users.min(self.pool.len())
                },
                users_cap: target.active_users,
                paused,
            });

            tokio::select! {
                _ = tokio::time::sleep(sleep_for) => {}
                _ = self.shutdown.changed() => {}
            }
        }
    }

    fn arrival(&self, cap: u32) {
        match self.control.arrival() {
            Arrival::Served => {}
            Arrival::NoReadyUser => {
                if self.pool.len() < cap {
                    self.pool.spawn(true);
                } else {
                    self.collector.record_dropped_arrival();
                }
            }
        }
    }
}

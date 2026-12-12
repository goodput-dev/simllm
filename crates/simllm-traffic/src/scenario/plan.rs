//! Load plan: turns a scenario's warmup, phases, cooldown and events into a
//! load target at any point of the run.
//!
//! The plan is a pure function of elapsed time, so it is unit-tested without
//! a gateway. The engine (`TrafficCoordinator`) samples it every few
//! milliseconds and applies the result.
//!
//! Timeline: `warmup`, then the phases in order, then `cooldown`. The whole
//! timeline is stretched or compressed to the run's duration (the scenario's
//! `duration`, or `--duration`), so a 15-minute built-in run with
//! `--duration 1m` keeps its shape. A scenario without phases gets one
//! implicit phase that fills the time between warmup and cooldown.

use std::time::Duration;

use super::{EventType, PhaseConfig, RampType, ScenarioConfig};
use crate::config::ConfigError;

/// Default upper bound on simulated users.
pub const DEFAULT_MAX_USERS: u32 = 1000;

/// What the engine should do at a point in time.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadTarget {
    /// Name of the current segment (`warmup`, a phase name, `cooldown`).
    pub phase: String,
    /// Paced arrival rate (requests per second) or `None` for closed-loop
    /// load (users with think time).
    pub target_rps: Option<f64>,
    /// Users that may send requests. In closed-loop mode this many users are
    /// active; in paced mode it caps the users that serve the rate.
    pub active_users: u32,
    /// No new requests while paused.
    pub paused: bool,
}

#[derive(Debug, Clone, Copy)]
struct Ramp {
    from: f64,
    to: f64,
    secs: f64,
    kind: RampKind,
}

#[derive(Debug, Clone, Copy)]
enum RampKind {
    Linear,
    Exponential,
    Steps(u32),
}

impl Ramp {
    fn hold(v: f64) -> Self {
        Self {
            from: v,
            to: v,
            secs: 0.0,
            kind: RampKind::Linear,
        }
    }

    fn value(&self, local_secs: f64) -> f64 {
        if self.secs <= 0.0 || local_secs >= self.secs {
            return self.to;
        }
        let p = (local_secs / self.secs).clamp(0.0, 1.0);
        interpolate(self.from, self.to, p, self.kind)
    }
}

/// Interpolate between `a` and `b` at progress `p` (0..=1).
fn interpolate(a: f64, b: f64, p: f64, kind: RampKind) -> f64 {
    match kind {
        RampKind::Linear => a + (b - a) * p,
        RampKind::Steps(n) => {
            let n = n.max(1) as f64;
            a + (b - a) * ((p * n).floor() / n)
        }
        RampKind::Exponential => {
            if a > 0.0 && b > 0.0 {
                a * (b / a).powf(p)
            } else {
                // From or to zero: exponential ease (slow start, fast finish
                // when rising; mirrored when falling).
                let k = 10.0_f64;
                let e = ((k * p).exp2() - 1.0) / (k.exp2() - 1.0);
                if b >= a {
                    a + (b - a) * e
                } else {
                    b + (a - b) * (1.0 - e)
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct Segment {
    name: String,
    start: f64,
    end: f64,
    rps: Option<Ramp>,
    /// `None`: use the plan's `max_users` (paced phase without a user target).
    users: Option<Ramp>,
}

#[derive(Debug, Clone)]
struct Window {
    start: f64,
    end: f64,
    kind: WindowKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum WindowKind {
    Spike(f64),
    Pause,
}

/// A scheduled event the generator cannot apply on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct UnsupportedEvent {
    /// Scaled time from the start of the run.
    pub at: Duration,
    /// Human-readable description.
    pub description: String,
}

/// The resolved load plan of a scenario.
#[derive(Debug, Clone)]
pub struct LoadPlan {
    segments: Vec<Segment>,
    windows: Vec<Window>,
    unsupported: Vec<UnsupportedEvent>,
    total: f64,
    max_users: u32,
}

impl LoadPlan {
    /// Build the plan for `scenario` over `total` (the run's duration), for
    /// personas with `base_users` concurrent users in all.
    pub fn new(
        scenario: &ScenarioConfig,
        total: Duration,
        base_users: u32,
    ) -> Result<Self, ConfigError> {
        let total_s = total.as_secs_f64();
        let base = base_users as f64;
        let warmup = opt_secs(&scenario.warmup)?;
        let cooldown = opt_secs(&scenario.cooldown)?;

        let implicit;
        let phases: &[PhaseConfig] = if scenario.phases.is_empty() {
            implicit = [PhaseConfig {
                name: scenario.name.clone(),
                duration: crate::config::DurationSpec::Seconds(0),
                target_rps: None,
                target_concurrency: None,
                load_factor: None,
                ramp: None,
            }];
            &implicit
        } else {
            &scenario.phases
        };

        let mut phase_secs = Vec::with_capacity(phases.len());
        for p in phases {
            phase_secs.push(p.duration.to_duration()?.as_secs_f64());
        }
        if scenario.phases.is_empty() {
            phase_secs[0] = (total_s - warmup - cooldown).max(0.0);
        }

        let nominal = warmup + cooldown + phase_secs.iter().sum::<f64>();
        let scale = if nominal > 0.0 {
            total_s / nominal
        } else {
            1.0
        };

        let explicit_users = |p: &PhaseConfig| -> Option<f64> {
            p.target_concurrency
                .map(|c| c as f64)
                .or(p.load_factor.map(|f| f * base))
        };

        let largest_target = phases
            .iter()
            .filter_map(explicit_users)
            .fold(base, f64::max)
            .ceil() as u32;
        let max_users = scenario
            .max_users
            .unwrap_or_else(|| largest_target.max(DEFAULT_MAX_USERS))
            .max(1);

        // A phase's user target as the next ramp starts from it.
        let users_level = |p: &PhaseConfig| -> f64 { explicit_users(p).unwrap_or(base) };
        let resolved_users = |p: &PhaseConfig| -> Option<f64> {
            explicit_users(p).or(if p.target_rps.is_none() {
                Some(base)
            } else {
                None
            })
        };

        let mut segments = Vec::new();
        let mut t = 0.0;
        let mut prev_rps = 0.0;
        let mut prev_users = 0.0;

        let first = &phases[0];
        if warmup > 0.0 {
            let secs = warmup * scale;
            let rps = first.target_rps.map(|to| Ramp {
                from: 0.0,
                to,
                secs,
                kind: RampKind::Linear,
            });
            let users = if first.target_rps.is_some() {
                explicit_users(first).map(Ramp::hold)
            } else {
                Some(Ramp {
                    from: 0.0,
                    to: users_level(first),
                    secs,
                    kind: RampKind::Linear,
                })
            };
            segments.push(Segment {
                name: "warmup".to_string(),
                start: t,
                end: t + secs,
                rps,
                users,
            });
            t += secs;
            prev_rps = first.target_rps.unwrap_or(0.0);
            prev_users = users_level(first);
        }

        for (p, secs) in phases.iter().zip(&phase_secs) {
            let secs = secs * scale;
            let (ramp_secs, kind) = match &p.ramp {
                Some(r) => (
                    (r.duration.to_duration()?.as_secs_f64() * scale).min(secs),
                    match r.ramp_type {
                        RampType::Linear => RampKind::Linear,
                        RampType::Exponential => RampKind::Exponential,
                        RampType::StepFunction { steps } => RampKind::Steps(steps),
                    },
                ),
                None => (0.0, RampKind::Linear),
            };
            let rps = p.target_rps.map(|to| Ramp {
                from: prev_rps,
                to,
                secs: ramp_secs,
                kind,
            });
            let users = resolved_users(p).map(|to| Ramp {
                from: prev_users,
                to,
                secs: ramp_secs,
                kind,
            });
            segments.push(Segment {
                name: p.name.clone(),
                start: t,
                end: t + secs,
                rps,
                users,
            });
            t += secs;
            prev_rps = p.target_rps.unwrap_or(0.0);
            prev_users = users_level(p);
        }

        if cooldown > 0.0 {
            let secs = cooldown * scale;
            let last = &phases[phases.len() - 1];
            let rps = last.target_rps.map(|from| Ramp {
                from,
                to: 0.0,
                secs,
                kind: RampKind::Linear,
            });
            let users = if last.target_rps.is_some() {
                explicit_users(last).map(Ramp::hold)
            } else {
                Some(Ramp {
                    from: prev_users,
                    to: 0.0,
                    secs,
                    kind: RampKind::Linear,
                })
            };
            segments.push(Segment {
                name: "cooldown".to_string(),
                start: t,
                end: t + secs,
                rps,
                users,
            });
        }

        // Events, on the same (scaled) clock.
        let mut windows = Vec::new();
        let mut unsupported = Vec::new();
        let mut events: Vec<_> = scenario
            .events
            .iter()
            .map(|e| -> Result<_, ConfigError> {
                let at = e.at.to_duration()?.as_secs_f64() * scale;
                let dur = match &e.duration {
                    Some(d) => Some(d.to_duration()?.as_secs_f64() * scale),
                    None => None,
                };
                Ok((at, dur, e.event.clone()))
            })
            .collect::<Result<_, _>>()?;
        events.sort_by(|a, b| a.0.total_cmp(&b.0));

        for (i, (at, dur, ev)) in events.iter().enumerate() {
            match ev {
                EventType::Spike { multiplier } => windows.push(Window {
                    start: *at,
                    end: dur.map(|d| at + d).unwrap_or(f64::INFINITY),
                    kind: WindowKind::Spike(*multiplier),
                }),
                EventType::Pause => {
                    let end = match dur {
                        Some(d) => at + d,
                        None => events[i + 1..]
                            .iter()
                            .find(|(_, _, e)| matches!(e, EventType::Resume))
                            .map(|(t, _, _)| *t)
                            .unwrap_or(f64::INFINITY),
                    };
                    windows.push(Window {
                        start: *at,
                        end,
                        kind: WindowKind::Pause,
                    });
                }
                EventType::Resume => {}
                EventType::ModelFailure { model, error_rate } => {
                    unsupported.push(UnsupportedEvent {
                        at: Duration::from_secs_f64(*at),
                        description: format!(
                            "model_failure for '{model}' at error rate {error_rate} \
                             (not applied: the generator cannot make the server fail; \
                             use simllm fault profiles for this)"
                        ),
                    });
                }
            }
        }

        Ok(Self {
            segments,
            windows,
            unsupported,
            total: total_s,
            max_users,
        })
    }

    /// Upper bound on simulated users.
    pub fn max_users(&self) -> u32 {
        self.max_users
    }

    /// Total duration of the plan.
    pub fn total(&self) -> Duration {
        Duration::from_secs_f64(self.total)
    }

    /// Events in the scenario that the generator does not apply.
    pub fn unsupported_events(&self) -> &[UnsupportedEvent] {
        &self.unsupported
    }

    /// Whether any part of the plan paces arrivals.
    pub fn is_paced(&self) -> bool {
        self.segments.iter().any(|s| s.rps.is_some())
    }

    /// The load target at `elapsed` from the start of the run.
    pub fn at(&self, elapsed: Duration) -> LoadTarget {
        let t = elapsed.as_secs_f64().min(self.total);
        let seg = self
            .segments
            .iter()
            .find(|s| t < s.end)
            .or(self.segments.last())
            .expect("a plan always has at least one segment");
        let local = (t - seg.start).max(0.0);

        let mut rps = seg.rps.map(|r| r.value(local).max(0.0));
        let mut users = match seg.users {
            Some(r) => r.value(local).max(0.0),
            None => self.max_users as f64,
        };
        let mut paused = false;

        for w in &self.windows {
            if t >= w.start && t < w.end {
                match w.kind {
                    WindowKind::Pause => paused = true,
                    WindowKind::Spike(m) => match rps.as_mut() {
                        Some(r) => *r *= m,
                        None => users *= m,
                    },
                }
            }
        }

        // Guard against float noise (e.g. 30.000000000000004 users).
        let active_users = ((users - 1e-9).ceil().max(0.0) as u32).min(self.max_users);

        LoadTarget {
            phase: seg.name.clone(),
            target_rps: rps,
            active_users,
            paused,
        }
    }
}

fn opt_secs(d: &Option<crate::config::DurationSpec>) -> Result<f64, ConfigError> {
    Ok(match d {
        Some(d) => d.to_duration()?.as_secs_f64(),
        None => 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DurationSpec;
    use crate::scenario::{get_builtin_scenario, RampConfig, ScheduledEvent};

    fn secs(s: u64) -> DurationSpec {
        DurationSpec::Seconds(s)
    }

    fn phase(name: &str, d: u64) -> PhaseConfig {
        PhaseConfig {
            name: name.into(),
            duration: secs(d),
            target_rps: None,
            target_concurrency: None,
            load_factor: None,
            ramp: None,
        }
    }

    fn scenario(phases: Vec<PhaseConfig>) -> ScenarioConfig {
        ScenarioConfig {
            name: "t".into(),
            duration: secs(100),
            phases,
            events: vec![],
            warmup: None,
            cooldown: None,
            max_users: None,
        }
    }

    fn at(plan: &LoadPlan, s: f64) -> LoadTarget {
        plan.at(Duration::from_secs_f64(s))
    }

    #[test]
    fn no_phases_is_steady_persona_load() {
        let plan = LoadPlan::new(&scenario(vec![]), Duration::from_secs(60), 12).unwrap();
        for s in [0.0, 30.0, 59.9] {
            let t = at(&plan, s);
            assert_eq!(t.target_rps, None);
            assert_eq!(t.active_users, 12);
            assert!(!t.paused);
        }
        assert!(!plan.is_paced());
    }

    #[test]
    fn warmup_ramps_users_then_holds() {
        let mut sc = scenario(vec![]);
        sc.warmup = Some(secs(10));
        let plan = LoadPlan::new(&sc, Duration::from_secs(60), 10).unwrap();
        assert_eq!(at(&plan, 0.0).active_users, 0);
        assert_eq!(at(&plan, 0.0).phase, "warmup");
        assert_eq!(at(&plan, 5.0).active_users, 5);
        assert_eq!(at(&plan, 10.0).active_users, 10);
        assert_eq!(at(&plan, 30.0).phase, "t");
    }

    #[test]
    fn phases_set_rps_and_ramp_linearly() {
        let mut ramp = phase("ramp", 10);
        ramp.target_rps = Some(100.0);
        ramp.ramp = Some(RampConfig {
            ramp_type: RampType::Linear,
            duration: secs(10),
        });
        let mut hold = phase("hold", 10);
        hold.target_rps = Some(100.0);
        let plan = LoadPlan::new(&scenario(vec![ramp, hold]), Duration::from_secs(20), 5).unwrap();
        assert!(plan.is_paced());
        assert_eq!(at(&plan, 0.0).target_rps, Some(0.0));
        assert!((at(&plan, 5.0).target_rps.unwrap() - 50.0).abs() < 1e-9);
        assert_eq!(at(&plan, 12.0).target_rps, Some(100.0));
        assert_eq!(at(&plan, 12.0).phase, "hold");
        // paced phase without a user target: capped by max_users
        assert_eq!(at(&plan, 12.0).active_users, DEFAULT_MAX_USERS);
    }

    #[test]
    fn timeline_is_scaled_to_the_run_duration() {
        let mut a = phase("a", 300);
        a.target_rps = Some(10.0);
        let mut b = phase("b", 100);
        b.target_rps = Some(40.0);
        // 400 s nominal compressed to 40 s
        let plan = LoadPlan::new(&scenario(vec![a, b]), Duration::from_secs(40), 5).unwrap();
        assert_eq!(at(&plan, 29.0).phase, "a");
        assert_eq!(at(&plan, 31.0).phase, "b");
        assert_eq!(at(&plan, 31.0).target_rps, Some(40.0));
    }

    #[test]
    fn step_and_exponential_ramps() {
        let mut p = phase("p", 10);
        p.target_concurrency = Some(40);
        p.ramp = Some(RampConfig {
            ramp_type: RampType::StepFunction { steps: 4 },
            duration: secs(8),
        });
        let plan = LoadPlan::new(&scenario(vec![p.clone()]), Duration::from_secs(10), 5).unwrap();
        assert_eq!(at(&plan, 1.0).active_users, 0);
        assert_eq!(at(&plan, 2.5).active_users, 10);
        assert_eq!(at(&plan, 7.9).active_users, 30);
        assert_eq!(at(&plan, 8.0).active_users, 40);

        p.ramp = Some(RampConfig {
            ramp_type: RampType::Exponential,
            duration: secs(10),
        });
        let plan = LoadPlan::new(&scenario(vec![p]), Duration::from_secs(10), 5).unwrap();
        let mid = at(&plan, 5.0).active_users;
        assert!(
            mid > 0 && mid < 20,
            "exponential ramp is below linear at midpoint: {mid}"
        );
        assert_eq!(at(&plan, 10.0).active_users, 40);
    }

    #[test]
    fn load_factor_is_relative_to_personas() {
        let mut p = phase("spike", 10);
        p.load_factor = Some(3.0);
        let plan = LoadPlan::new(&scenario(vec![p]), Duration::from_secs(10), 7).unwrap();
        assert_eq!(at(&plan, 1.0).active_users, 21);
        assert_eq!(at(&plan, 1.0).target_rps, None);
    }

    #[test]
    fn cooldown_ramps_down() {
        let mut p = phase("p", 10);
        p.target_rps = Some(20.0);
        let mut sc = scenario(vec![p]);
        sc.cooldown = Some(secs(10));
        let plan = LoadPlan::new(&sc, Duration::from_secs(20), 5).unwrap();
        assert_eq!(at(&plan, 15.0).phase, "cooldown");
        assert!((at(&plan, 15.0).target_rps.unwrap() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn events_spike_pause_resume_and_model_failure() {
        let mut sc = scenario(vec![phase("p", 100)]);
        sc.events = vec![
            ScheduledEvent {
                at: secs(10),
                event: EventType::Spike { multiplier: 2.0 },
                duration: Some(secs(10)),
            },
            ScheduledEvent {
                at: secs(40),
                event: EventType::Pause,
                duration: None,
            },
            ScheduledEvent {
                at: secs(50),
                event: EventType::Resume,
                duration: None,
            },
            ScheduledEvent {
                at: secs(60),
                event: EventType::ModelFailure {
                    model: "gpt-4".into(),
                    error_rate: 0.5,
                },
                duration: Some(secs(5)),
            },
        ];
        let plan = LoadPlan::new(&sc, Duration::from_secs(100), 10).unwrap();
        assert_eq!(at(&plan, 5.0).active_users, 10);
        assert_eq!(at(&plan, 15.0).active_users, 20);
        assert_eq!(at(&plan, 25.0).active_users, 10);
        assert!(at(&plan, 45.0).paused);
        assert!(!at(&plan, 55.0).paused);
        assert_eq!(plan.unsupported_events().len(), 1);
        assert_eq!(plan.unsupported_events()[0].at, Duration::from_secs(60));
    }

    #[test]
    fn max_users_caps_targets() {
        let mut p = phase("p", 10);
        p.target_concurrency = Some(500);
        let mut sc = scenario(vec![p]);
        sc.max_users = Some(50);
        let plan = LoadPlan::new(&sc, Duration::from_secs(10), 5).unwrap();
        assert_eq!(at(&plan, 1.0).active_users, 50);
    }

    #[test]
    fn builtins_have_distinct_shapes() {
        let total = Duration::from_secs(150);
        let base = 10;
        let steady =
            LoadPlan::new(&get_builtin_scenario("steady-state").unwrap(), total, base).unwrap();
        assert_eq!(at(&steady, 75.0).active_users, base);

        let ramp = LoadPlan::new(&get_builtin_scenario("ramp-up").unwrap(), total, base).unwrap();
        assert!(at(&ramp, 10.0).active_users < at(&ramp, 80.0).active_users);
        assert_eq!(at(&ramp, 140.0).active_users, base);

        let spike =
            LoadPlan::new(&get_builtin_scenario("load-spike").unwrap(), total, base).unwrap();
        let users: Vec<u32> = (0..150)
            .map(|s| at(&spike, s as f64).active_users)
            .collect();
        assert_eq!(*users.iter().max().unwrap(), 3 * base);

        let stress = LoadPlan::new(
            &get_builtin_scenario("routing-stress").unwrap(),
            total,
            base,
        )
        .unwrap();
        assert_eq!(at(&stress, 75.0).target_rps, Some(15.0));
        assert_eq!(at(&stress, 75.0).active_users, DEFAULT_MAX_USERS);

        let fallback =
            LoadPlan::new(&get_builtin_scenario("fallback-test").unwrap(), total, base).unwrap();
        assert!(!fallback.unsupported_events().is_empty());
    }
}

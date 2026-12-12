//! Built-in scenario definitions.
//!
//! Built-ins are expressed relative to the personas (`load_factor`) where
//! possible, so they work with any traffic config: `load_factor: 1.0` is the
//! users configured in `personas`. Only `routing-stress` uses an absolute
//! target (15 RPS; users are added as needed to sustain it).

use super::{
    DurationSpec, EventType, PhaseConfig, RampConfig, RampType, ScenarioConfig, ScheduledEvent,
};

/// Names of the built-in scenarios.
pub const BUILTIN_SCENARIOS: &[&str] = &[
    "steady-state",
    "ramp-up",
    "load-spike",
    "fallback-test",
    "routing-stress",
];

/// Get a built-in scenario by name
pub fn get_builtin_scenario(name: &str) -> Option<ScenarioConfig> {
    match name {
        "steady-state" => Some(steady_state_scenario()),
        "ramp-up" => Some(ramp_up_scenario()),
        "load-spike" => Some(load_spike_scenario()),
        "fallback-test" => Some(fallback_test_scenario()),
        "routing-stress" => Some(routing_stress_scenario()),
        _ => None,
    }
}

fn d(s: &str) -> DurationSpec {
    DurationSpec::String(s.to_string())
}

fn phase(name: &str, duration: &str, load_factor: f64, ramp: Option<&str>) -> PhaseConfig {
    PhaseConfig {
        name: name.to_string(),
        duration: d(duration),
        target_rps: None,
        target_concurrency: None,
        load_factor: Some(load_factor),
        ramp: ramp.map(|r| RampConfig {
            ramp_type: RampType::Linear,
            duration: d(r),
        }),
    }
}

/// Steady state: the configured users for the whole run.
fn steady_state_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "steady-state".to_string(),
        duration: d("10m"),
        phases: vec![phase("steady", "10m", 1.0, None)],
        events: vec![],
        warmup: None,
        cooldown: None,
        max_users: None,
    }
}

/// Ramp up: from 10% of the configured users to 100% over two thirds of the
/// run, then hold.
fn ramp_up_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "ramp-up".to_string(),
        duration: d("15m"),
        phases: vec![
            phase("start", "1s", 0.1, None),
            phase("ramp", "10m", 1.0, Some("10m")),
            phase("sustain", "5m", 1.0, None),
        ],
        events: vec![],
        warmup: None,
        cooldown: None,
        max_users: None,
    }
}

/// Load spike: baseline, a ramp to three times the users, recovery.
fn load_spike_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "load-spike".to_string(),
        duration: d("15m"),
        phases: vec![
            phase("baseline", "5m", 1.0, None),
            phase("spike", "2m", 3.0, Some("30s")),
            phase("recovery", "8m", 1.0, Some("1m")),
        ],
        events: vec![],
        warmup: Some(d("1m")),
        cooldown: None,
        max_users: None,
    }
}

/// Fallback test: steady load with scheduled model failures. The generator
/// cannot make the server fail, so the failure events are logged, not
/// applied; pair this scenario with a simllm config whose fault profile makes
/// the model fail (see the docs).
fn fallback_test_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "fallback-test".to_string(),
        duration: d("10m"),
        phases: vec![phase("normal", "10m", 1.0, None)],
        events: vec![
            ScheduledEvent {
                at: d("3m"),
                event: EventType::ModelFailure {
                    model: "gpt-4".to_string(),
                    error_rate: 0.8,
                },
                duration: Some(d("2m")),
            },
            ScheduledEvent {
                at: d("7m"),
                event: EventType::ModelFailure {
                    model: "gpt-4".to_string(),
                    error_rate: 0.95,
                },
                duration: Some(d("1m")),
            },
        ],
        warmup: None,
        cooldown: None,
        max_users: None,
    }
}

/// Routing stress: 15 RPS, ramped in over 30 s and down to 5 RPS at the end.
/// Users are added when every user is busy, so the rate holds even against
/// slow upstreams (up to `max_users`).
fn routing_stress_scenario() -> ScenarioConfig {
    let paced = |name: &str, dur: &str, rps: f64, ramp: Option<&str>| PhaseConfig {
        name: name.to_string(),
        duration: d(dur),
        target_rps: Some(rps),
        target_concurrency: None,
        load_factor: None,
        ramp: ramp.map(|r| RampConfig {
            ramp_type: RampType::Linear,
            duration: d(r),
        }),
    };
    ScenarioConfig {
        name: "routing-stress".to_string(),
        duration: d("5m"),
        phases: vec![
            paced("ramp", "30s", 15.0, Some("30s")),
            paced("stress", "4m", 15.0, None),
            paced("cooldown", "30s", 5.0, Some("30s")),
        ],
        events: vec![],
        warmup: None,
        cooldown: None,
        max_users: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_validates() {
        for name in BUILTIN_SCENARIOS {
            let s = get_builtin_scenario(name).unwrap();
            assert_eq!(&s.name, name);
            s.validate().unwrap();
        }
        assert!(get_builtin_scenario("nope").is_none());
    }
}

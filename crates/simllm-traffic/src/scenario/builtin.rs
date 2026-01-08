//! Built-in scenario definitions.

use super::{DurationSpec, PhaseConfig, RampConfig, RampType, ScenarioConfig};

/// Get a built-in scenario by name
pub fn get_builtin_scenario(name: &str) -> Option<ScenarioConfig> {
    match name {
        "steady-state" => Some(steady_state_scenario()),
        "ramp-up" => Some(ramp_up_scenario()),
        "load-spike" => Some(load_spike_scenario()),
        "fallback-test" => Some(fallback_test_scenario()),
        _ => None,
    }
}

/// Steady state scenario - constant load
fn steady_state_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "steady-state".to_string(),
        duration: DurationSpec::String("10m".to_string()),
        phases: vec![PhaseConfig {
            name: "steady".to_string(),
            duration: DurationSpec::String("10m".to_string()),
            target_rps: Some(50.0),
            target_concurrency: None,
            ramp: None,
        }],
        events: vec![],
        warmup: Some(DurationSpec::String("30s".to_string())),
        cooldown: Some(DurationSpec::String("30s".to_string())),
    }
}

/// Ramp up scenario - gradual load increase
fn ramp_up_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "ramp-up".to_string(),
        duration: DurationSpec::String("15m".to_string()),
        phases: vec![
            PhaseConfig {
                name: "ramp".to_string(),
                duration: DurationSpec::String("10m".to_string()),
                target_rps: Some(100.0),
                target_concurrency: None,
                ramp: Some(RampConfig {
                    ramp_type: RampType::Linear,
                    duration: DurationSpec::String("10m".to_string()),
                }),
            },
            PhaseConfig {
                name: "sustain".to_string(),
                duration: DurationSpec::String("5m".to_string()),
                target_rps: Some(100.0),
                target_concurrency: None,
                ramp: None,
            },
        ],
        events: vec![],
        warmup: Some(DurationSpec::String("1m".to_string())),
        cooldown: Some(DurationSpec::String("30s".to_string())),
    }
}

/// Load spike scenario - sudden traffic burst
fn load_spike_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "load-spike".to_string(),
        duration: DurationSpec::String("15m".to_string()),
        phases: vec![
            PhaseConfig {
                name: "baseline".to_string(),
                duration: DurationSpec::String("5m".to_string()),
                target_rps: Some(30.0),
                target_concurrency: None,
                ramp: None,
            },
            PhaseConfig {
                name: "spike".to_string(),
                duration: DurationSpec::String("2m".to_string()),
                target_rps: Some(150.0),
                target_concurrency: None,
                ramp: Some(RampConfig {
                    ramp_type: RampType::Linear,
                    duration: DurationSpec::String("30s".to_string()),
                }),
            },
            PhaseConfig {
                name: "recovery".to_string(),
                duration: DurationSpec::String("8m".to_string()),
                target_rps: Some(30.0),
                target_concurrency: None,
                ramp: Some(RampConfig {
                    ramp_type: RampType::Linear,
                    duration: DurationSpec::String("1m".to_string()),
                }),
            },
        ],
        events: vec![],
        warmup: Some(DurationSpec::String("1m".to_string())),
        cooldown: Some(DurationSpec::String("30s".to_string())),
    }
}

/// Fallback test scenario - inject model failures
fn fallback_test_scenario() -> ScenarioConfig {
    use super::{EventType, ScheduledEvent};

    ScenarioConfig {
        name: "fallback-test".to_string(),
        duration: DurationSpec::String("10m".to_string()),
        phases: vec![PhaseConfig {
            name: "normal".to_string(),
            duration: DurationSpec::String("10m".to_string()),
            target_rps: Some(40.0),
            target_concurrency: None,
            ramp: None,
        }],
        events: vec![
            ScheduledEvent {
                at: DurationSpec::String("3m".to_string()),
                event: EventType::ModelFailure {
                    model: "gpt-4".to_string(),
                    error_rate: 0.8,
                },
                duration: Some(DurationSpec::String("2m".to_string())),
            },
            ScheduledEvent {
                at: DurationSpec::String("7m".to_string()),
                event: EventType::ModelFailure {
                    model: "gpt-4".to_string(),
                    error_rate: 0.95,
                },
                duration: Some(DurationSpec::String("1m".to_string())),
            },
        ],
        warmup: Some(DurationSpec::String("1m".to_string())),
        cooldown: Some(DurationSpec::String("30s".to_string())),
    }
}

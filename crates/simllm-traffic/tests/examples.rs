//! The traffic configs shipped in the repository load, and their scenarios
//! resolve to a load plan.

use std::path::Path;
use std::time::Duration;

use simllm_traffic::scenario::LoadPlan;
use simllm_traffic::TrafficConfig;

#[test]
fn shipped_traffic_configs_load() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for rel in [
        "examples/demo/traffic.yaml",
        "examples/demo/traffic-stress.yaml",
        "scripts/screenshots/traffic-direct.yaml",
    ] {
        let config =
            TrafficConfig::from_file(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
        let scenario = config.scenario.as_ref().expect("has a scenario");
        scenario.validate().unwrap();
        let total = scenario.duration.to_duration().unwrap();
        let plan = LoadPlan::new(scenario, total, config.total_concurrent_users()).unwrap();
        // after warmup, the configured users are active
        let late = plan.at(total - Duration::from_millis(1));
        assert_eq!(late.active_users, config.total_concurrent_users(), "{rel}");
    }
}

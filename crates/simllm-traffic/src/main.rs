//! SimLLM Traffic Generator CLI

fn main() {
    if let Err(e) = simllm_traffic::run_cli() {
        eprintln!("Error: {e:?}");
        std::process::exit(1);
    }
}

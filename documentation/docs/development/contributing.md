# Contributing

Guidelines for contributing to SimLLM.

## Getting Started

### Prerequisites

- Rust 1.75+
- Git
- Docker (optional, for testing)

### Fork and Clone

```bash
# Fork on GitHub, then clone your fork
git clone https://github.com/YOUR_USERNAME/simllm.git
cd simllm

# Add upstream remote
git remote add upstream https://github.com/goodput-dev/simllm.git
```

### Development Setup

```bash
# Install Rust (if needed)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Build the project
cargo build

# Run tests
cargo test

# Run the server with the example config
cargo run -p simllm-server -- serve --config simllm.example.yaml
```

## Development Workflow

### Creating a Branch

```bash
# Sync with upstream
git fetch upstream
git checkout main
git merge upstream/main

# Create feature branch
git checkout -b feature/my-feature
```

### Making Changes

1. Write code following the style guide
2. Add tests for new functionality
3. Update documentation if needed
4. Run tests and lints

```bash
# Format code
cargo fmt

# Run lints
cargo clippy

# Run tests
cargo test

# Check all targets
cargo check --all-targets
```

### Committing

```bash
# Stage changes
git add .

# Commit with descriptive message
git commit -m "feat: add new distribution type"
```

#### Commit Message Format

```
<type>: <description>

[optional body]

[optional footer]
```

**Types:**
- `feat`: New feature
- `fix`: Bug fix
- `docs`: Documentation
- `test`: Tests
- `refactor`: Code refactoring
- `perf`: Performance improvement
- `chore`: Maintenance

**Examples:**
```
feat: add gamma distribution support

Implements gamma distribution for latency modeling with
configurable shape and scale parameters.

Closes #123
```

```
fix: correct TTFT calculation for streaming requests

The TTFT was being calculated from request start instead of
first token generation.
```

### Creating a Pull Request

```bash
# Push to your fork
git push origin feature/my-feature
```

1. Open PR on GitHub
2. Fill out PR template
3. Link related issues
4. Wait for review

## Code Style

### Rust Style

- Follow `rustfmt` formatting
- Use `clippy` recommendations
- Prefer explicit error handling over `unwrap()`
- Document public APIs

```rust
// Good
/// Creates a new distribution with the given parameters.
///
/// # Arguments
///
/// * `p50` - Median value
/// * `p95` - 95th percentile value
///
/// # Returns
///
/// A new `LogNormal` distribution.
pub fn new(p50: f64, p95: f64) -> Self {
    // Implementation
}

// Bad
pub fn new(p50: f64, p95: f64) -> Self {
    // No documentation
}
```

### Error Handling

```rust
// Good: Explicit error handling
fn load_config(path: &str) -> Result<Config, ConfigError> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| ConfigError::ReadError(e))?;
    serde_yaml::from_str(&content)
        .map_err(|e| ConfigError::ParseError(e))
}

// Bad: Panic on error
fn load_config(path: &str) -> Config {
    let content = std::fs::read_to_string(path).unwrap();
    serde_yaml::from_str(&content).unwrap()
}
```

### Testing

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lognormal_distribution() {
        let dist = LogNormal::from_percentiles(200.0, 500.0);
        let mut rng = rand::thread_rng();

        // Sample many values
        let samples: Vec<f64> = (0..10000)
            .map(|_| dist.sample(&mut rng))
            .collect();

        // Verify percentiles are approximately correct
        let p50 = percentile(&samples, 0.50);
        let p95 = percentile(&samples, 0.95);

        assert!((p50 - 200.0).abs() < 20.0);
        assert!((p95 - 500.0).abs() < 50.0);
    }
}
```

## Project Structure

```
simllm/
├── crates/
│   ├── simllm-core/       # Core types, config, distributions
│   │   └── src/
│   │       ├── config/        # Configuration parsing (profiles, bots, server, …)
│   │       └── distribution/  # Statistical distributions
│   ├── simllm-store/      # Persistence layer
│   ├── simllm-generator/  # Response generation engine
│   ├── simllm-ipc/        # Inter-process communication
│   ├── simllm-telemetry/  # Observability
│   │   └── src/
│   │       ├── otel.rs
│   │       └── prometheus.rs
│   ├── simllm-server/     # HTTP server + CLI (bin: simllm)
│   │   └── src/
│   │       ├── main.rs    # CLI entry point (serve/bench/fit/proxy)
│   │       └── routes/    # API endpoints
│   ├── simllm-bench/      # Built-in load-testing benchmark
│   ├── simllm-fitter/     # Profile fitting from traces
│   ├── simllm-proxy/      # Capture proxy
│   └── simllm-traffic/    # Traffic generator + TUI (bin: simllm-traffic)
│
├── docker/                # Dockerfile + compose templates + configs
├── scripts/               # setup-demo.sh, run-demo.sh, analyze_traces.py
├── examples/              # Example configs (examples/demo/)
└── documentation/         # MkDocs documentation
```

## Adding Features

### Adding a Distribution

1. Add type to `simllm-core/src/distribution/`:

```rust
// simllm-core/src/distribution/my_dist.rs
pub struct MyDistribution {
    param: f64,
}

impl MyDistribution {
    pub fn new(param: f64) -> Self {
        Self { param }
    }
}

impl Distribution for MyDistribution {
    fn sample(&self, rng: &mut impl Rng) -> f64 {
        // Implementation
    }
}
```

2. Add config parsing:

```rust
// In simllm-core/src/distribution/mod.rs — the enum is tagged by `dist`
#[derive(Deserialize)]
#[serde(tag = "dist", rename_all = "snake_case")]
enum Distribution {
    // ... existing variants: Lognormal, Gamma, NormalPos, NegBin
    MyDist { param: f64 },
}
```

3. Add tests:

```rust
#[test]
fn test_my_distribution() {
    let dist = MyDistribution::new(5.0);
    // Test sampling
}
```

4. Update documentation in `docs/configuration/distributions.md`

### Adding an Endpoint

1. Add route handler in `simllm-server/src/routes/`:

```rust
// simllm-server/src/routes/my_endpoint.rs
pub async fn my_handler(
    State(state): State<AppState>,
) -> impl IntoResponse {
    Json(json!({"status": "ok"}))
}
```

2. Register in router:

```rust
// simllm-server/src/routes/mod.rs
Router::new()
    .route("/my-endpoint", get(my_endpoint::my_handler))
```

3. Add tests in `tests/`

4. Update API documentation

## Testing

### Running Tests

```bash
# All tests
cargo test

# Specific test
cargo test test_lognormal

# With output
cargo test -- --nocapture

# Integration tests only
cargo test --test integration
```

### Writing Tests

```rust
// Unit test
#[test]
fn test_feature() {
    // Arrange
    let input = "test";

    // Act
    let result = my_function(input);

    // Assert
    assert_eq!(result, expected);
}

// Async test
#[tokio::test]
async fn test_async_feature() {
    let result = my_async_function().await;
    assert!(result.is_ok());
}

// Property-based test
#[test]
fn test_property() {
    proptest!(|(value in 0.0..1000.0)| {
        let result = my_function(value);
        prop_assert!(result >= 0.0);
    });
}
```

## Documentation

### Code Documentation

```rust
/// Short description of the function.
///
/// Longer description if needed, explaining behavior,
/// edge cases, and usage patterns.
///
/// # Arguments
///
/// * `param1` - Description of first parameter
/// * `param2` - Description of second parameter
///
/// # Returns
///
/// Description of return value.
///
/// # Errors
///
/// Description of when errors occur.
///
/// # Examples
///
/// ```
/// let result = my_function(1, 2);
/// assert_eq!(result, 3);
/// ```
pub fn my_function(param1: i32, param2: i32) -> i32 {
    param1 + param2
}
```

### User Documentation

Update MkDocs documentation in `documentation/docs/`:

```bash
cd documentation
pip install -r requirements.txt
mkdocs serve  # Preview at http://localhost:8000
```

## Code Review

### Checklist

- [ ] Code follows style guidelines
- [ ] Tests added/updated
- [ ] Documentation updated
- [ ] No compiler warnings
- [ ] Clippy passes
- [ ] All tests pass

### Review Process

1. Automated CI checks run
2. Maintainer reviews code
3. Address feedback
4. Merge when approved

## Getting Help

- **Issues**: Open an issue for bugs or features
- **Discussions**: Use GitHub Discussions for questions
- **Discord**: Join our Discord server (link in README)

## License

By contributing, you agree that your contributions will be licensed under the
project's [MIT License](https://github.com/goodput-dev/simllm/blob/main/LICENSE).

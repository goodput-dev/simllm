#!/bin/bash
#
# SimLLM Demo Setup Script
# Creates Python venv, installs LiteLLM, and builds SimLLM
#

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
VENV_DIR="${PROJECT_ROOT}/.venv-demo"
EXAMPLES_DIR="${PROJECT_ROOT}/examples/demo"

# Default options
FAST_LITELLM=false

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

info() {
    echo -e "${GREEN}[INFO]${NC} $1"
}

warn() {
    echo -e "${YELLOW}[WARN]${NC} $1"
}

error() {
    echo -e "${RED}[ERROR]${NC} $1"
    exit 1
}

# Check for required tools
check_requirements() {
    info "Checking requirements..."

    if ! command -v cargo &> /dev/null; then
        error "cargo is not installed. Please install Rust: https://rustup.rs/"
    fi

    if ! command -v python3 &> /dev/null; then
        error "python3 is not installed. Please install Python 3.8+"
    fi

    PYTHON_VERSION=$(python3 -c 'import sys; print(f"{sys.version_info.major}.{sys.version_info.minor}")')
    info "Found Python $PYTHON_VERSION"

    if ! command -v pip3 &> /dev/null && ! command -v pip &> /dev/null; then
        error "pip is not installed. Please install pip for Python 3"
    fi
}

# Create Python virtual environment
setup_venv() {
    info "Setting up Python virtual environment at ${VENV_DIR}..."

    if [ -d "$VENV_DIR" ]; then
        warn "Virtual environment already exists. Skipping creation."
    else
        python3 -m venv "$VENV_DIR"
        info "Virtual environment created."
    fi

    # Activate venv
    source "${VENV_DIR}/bin/activate"

    # Upgrade pip
    info "Upgrading pip..."
    pip install --upgrade pip -q

    # Install LiteLLM
    info "Installing LiteLLM..."
    pip install litellm[proxy] -q

    info "LiteLLM installed successfully."

    # Install fast-litellm if requested
    if [ "$FAST_LITELLM" = true ]; then
        info "Installing fast-litellm and gunicorn..."
        pip install fast-litellm gunicorn uvicorn -q
        FAST_LITELLM_VERSION=$(python -c "from importlib.metadata import version; print(version('fast-litellm'))")
        info "fast-litellm version: ${FAST_LITELLM_VERSION}"
    fi

    # Verify installation
    LITELLM_VERSION=$(python -c "from importlib.metadata import version; print(version('litellm'))")
    info "LiteLLM version: ${LITELLM_VERSION}"

    deactivate
}

# Build SimLLM
build_simllm() {
    info "Building SimLLM..."
    cd "$PROJECT_ROOT"

    # Build server (binary is 'simllm' from simllm-server package)
    cargo build --release -p simllm-server
    cargo build --release -p simllm-traffic

    info "SimLLM built successfully."
}

# Create example configs if they don't exist
create_example_configs() {
    info "Checking example configurations..."

    if [ ! -f "${EXAMPLES_DIR}/simllm.yaml" ]; then
        warn "Example configs not found in ${EXAMPLES_DIR}. Please ensure they exist."
    else
        info "Example configurations found."
    fi
}

# Print summary
print_summary() {
    echo ""
    echo "=========================================="
    echo -e "${GREEN}Demo Setup Complete!${NC}"
    echo "=========================================="
    echo ""
    echo "Virtual environment: ${VENV_DIR}"
    echo "Example configs: ${EXAMPLES_DIR}"
    echo ""
    echo "To run the demo:"
    echo "  ./scripts/run-demo.sh"
    echo ""
    echo "To run with a specific scenario:"
    echo "  ./scripts/run-demo.sh --scenario load-spike"
    echo ""
    echo "To run with TUI dashboard:"
    echo "  ./scripts/run-demo.sh --tui"
    echo ""
}

# Parse arguments
parse_args() {
    while [[ $# -gt 0 ]]; do
        case $1 in
            --fast-litellm)
                FAST_LITELLM=true
                shift
                ;;
            -h|--help)
                echo "Usage: $0 [OPTIONS]"
                echo ""
                echo "Options:"
                echo "  --fast-litellm    Install fast-litellm for improved performance"
                echo "  -h, --help        Show this help message"
                exit 0
                ;;
            *)
                error "Unknown option: $1"
                ;;
        esac
    done
}

# Main
main() {
    parse_args "$@"

    echo ""
    echo "=========================================="
    echo "SimLLM Demo Setup"
    echo "=========================================="
    echo ""

    check_requirements
    setup_venv
    build_simllm
    create_example_configs
    print_summary
}

main "$@"

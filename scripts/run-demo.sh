#!/bin/bash
#
# SimLLM Demo Runner Script
# Starts SimLLM server, LiteLLM gateway, and traffic generator
#

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
VENV_DIR="${PROJECT_ROOT}/.venv-demo"
EXAMPLES_DIR="${PROJECT_ROOT}/examples/demo"
LOG_DIR="${PROJECT_ROOT}/logs/demo"

# Default values
SIMLLM_PORT=8080
LITELLM_PORT=4000
SCENARIO="steady-state"
DURATION="5m"
TUI_ENABLED=false
PROMETHEUS_PORT=9091
TRAFFIC_CONFIG=""
WORKERS=4
GATEWAY_VARIANT="litellm"  # Options: litellm, fast-litellm

# PIDs for cleanup
SIMLLM_PID=""
LITELLM_PID=""
TRAFFIC_PID=""

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

info() {
    echo -e "${GREEN}[INFO]${NC} $1"
}

warn() {
    echo -e "${YELLOW}[WARN]${NC} $1"
}

error() {
    echo -e "${RED}[ERROR]${NC} $1"
}

# Parse command line arguments
parse_args() {
    while [[ $# -gt 0 ]]; do
        case $1 in
            --scenario)
                SCENARIO="$2"
                shift 2
                ;;
            --duration)
                DURATION="$2"
                shift 2
                ;;
            --tui)
                TUI_ENABLED=true
                shift
                ;;
            --simllm-port)
                SIMLLM_PORT="$2"
                shift 2
                ;;
            --litellm-port)
                LITELLM_PORT="$2"
                shift 2
                ;;
            --prometheus-port)
                PROMETHEUS_PORT="$2"
                shift 2
                ;;
            --traffic-config)
                TRAFFIC_CONFIG="$2"
                shift 2
                ;;
            --workers)
                WORKERS="$2"
                shift 2
                ;;
            --gateway)
                GATEWAY_VARIANT="$2"
                shift 2
                ;;
            -h|--help)
                print_help
                exit 0
                ;;
            *)
                error "Unknown option: $1"
                print_help
                exit 1
                ;;
        esac
    done
}

print_help() {
    echo "Usage: $0 [OPTIONS]"
    echo ""
    echo "Options:"
    echo "  --scenario NAME       Scenario to run (default: steady-state)"
    echo "                        Available: steady-state, ramp-up, load-spike, fallback-test, routing-stress"
    echo "  --duration TIME       Duration of the test (default: 5m)"
    echo "  --tui                 Enable TUI dashboard"
    echo "  --workers N           Number of LiteLLM gunicorn workers (default: 4)"
    echo "  --gateway VARIANT     Gateway variant: litellm (default) or fast-litellm"
    echo "  --simllm-port PORT    SimLLM server port (default: 8080)"
    echo "  --litellm-port PORT   LiteLLM gateway port (default: 4000)"
    echo "  --prometheus-port     Prometheus metrics port (default: 9091)"
    echo "  --traffic-config FILE Traffic generator config file (default: traffic.yaml)"
    echo "  -h, --help            Show this help message"
    echo ""
    echo "Examples:"
    echo "  $0                                    # Run with defaults"
    echo "  $0 --scenario load-spike              # Run load spike scenario"
    echo "  $0 --tui --duration 10m               # Run with TUI for 10 minutes"
    echo "  $0 --scenario routing-stress --tui --workers 4 \\  # Routing stress test"
    echo "     --traffic-config examples/demo/traffic-stress.yaml"
}

# Cleanup function
cleanup() {
    echo ""
    info "Shutting down demo..."

    if [ -n "$TRAFFIC_PID" ] && kill -0 "$TRAFFIC_PID" 2>/dev/null; then
        info "Stopping traffic generator (PID: $TRAFFIC_PID)..."
        kill "$TRAFFIC_PID" 2>/dev/null || true
        wait "$TRAFFIC_PID" 2>/dev/null || true
    fi

    if [ -n "$LITELLM_PID" ] && kill -0 "$LITELLM_PID" 2>/dev/null; then
        info "Stopping LiteLLM gateway (PID: $LITELLM_PID)..."
        kill "$LITELLM_PID" 2>/dev/null || true
        wait "$LITELLM_PID" 2>/dev/null || true
    fi

    if [ -n "$SIMLLM_PID" ] && kill -0 "$SIMLLM_PID" 2>/dev/null; then
        info "Stopping SimLLM server (PID: $SIMLLM_PID)..."
        kill "$SIMLLM_PID" 2>/dev/null || true
        wait "$SIMLLM_PID" 2>/dev/null || true
    fi

    info "Demo stopped."
    exit 0
}

# Set up trap for cleanup
trap cleanup SIGINT SIGTERM EXIT

# Check prerequisites
check_prerequisites() {
    info "Checking prerequisites..."

    if [ ! -d "$VENV_DIR" ]; then
        error "Virtual environment not found at ${VENV_DIR}"
        error "Please run ./scripts/setup-demo.sh first"
        exit 1
    fi

    if [ ! -f "${PROJECT_ROOT}/target/release/simllm" ]; then
        error "SimLLM server not built. Please run ./scripts/setup-demo.sh first"
        exit 1
    fi

    if [ ! -f "${EXAMPLES_DIR}/simllm.yaml" ]; then
        error "SimLLM config not found at ${EXAMPLES_DIR}/simllm.yaml"
        exit 1
    fi

    if [ ! -f "${EXAMPLES_DIR}/litellm_config.yaml" ]; then
        error "LiteLLM config not found at ${EXAMPLES_DIR}/litellm_config.yaml"
        exit 1
    fi
}

# Create log directory and clear old logs
setup_logs() {
    mkdir -p "$LOG_DIR"
    # Clear previous demo logs for a fresh run
    rm -f "${LOG_DIR}/simllm.log" "${LOG_DIR}/litellm.log" "${LOG_DIR}/traffic.log"
    info "Logs will be written to ${LOG_DIR}"
}

# Start SimLLM server
start_simllm() {
    info "Starting SimLLM server on port ${SIMLLM_PORT}..."

    "${PROJECT_ROOT}/target/release/simllm" serve \
        --config "${EXAMPLES_DIR}/simllm.yaml" \
        --listen "0.0.0.0:${SIMLLM_PORT}" \
        > "${LOG_DIR}/simllm.log" 2>&1 &

    SIMLLM_PID=$!
    info "SimLLM started (PID: $SIMLLM_PID)"

    # Wait for server to be ready
    info "Waiting for SimLLM to be ready..."
    for i in {1..30}; do
        if curl -s "http://localhost:${SIMLLM_PORT}/health" > /dev/null 2>&1; then
            info "SimLLM is ready!"
            return 0
        fi
        sleep 1
    done

    error "SimLLM failed to start. Check ${LOG_DIR}/simllm.log"
    exit 1
}

# Start LiteLLM gateway with multiple workers
start_litellm() {
    info "Starting LiteLLM gateway on port ${LITELLM_PORT} with ${WORKERS} workers..."
    info "  Gateway variant: ${GATEWAY_VARIANT}"

    source "${VENV_DIR}/bin/activate"

    case "$GATEWAY_VARIANT" in
        litellm)
            # Standard LiteLLM CLI
            litellm \
                --config "${EXAMPLES_DIR}/litellm_config.yaml" \
                --port "${LITELLM_PORT}" \
                --num_workers "$WORKERS" \
                > "${LOG_DIR}/litellm.log" 2>&1 &
            ;;
        fast-litellm)
            # Fast-LiteLLM via gunicorn
            export LITELLM_CONFIG_FILE_PATH="${EXAMPLES_DIR}/litellm_config.yaml"
            gunicorn \
                "fast_litellm_app:app" \
                --chdir "${EXAMPLES_DIR}" \
                --preload \
                -w "$WORKERS" \
                -k uvicorn.workers.UvicornWorker \
                -b "0.0.0.0:${LITELLM_PORT}" \
                > "${LOG_DIR}/litellm.log" 2>&1 &
            ;;
        *)
            error "Unknown gateway variant: ${GATEWAY_VARIANT}"
            error "Supported variants: litellm, fast-litellm"
            exit 1
            ;;
    esac

    LITELLM_PID=$!
    info "LiteLLM started (master PID: $LITELLM_PID, workers: $WORKERS)"

    deactivate

    # Wait for gateway to be ready
    info "Waiting for LiteLLM to be ready..."
    for i in {1..30}; do
        if curl -s "http://localhost:${LITELLM_PORT}/health/liveliness" > /dev/null 2>&1; then
            info "LiteLLM is ready!"
            return 0
        fi
        sleep 1
    done

    error "LiteLLM failed to start. Check ${LOG_DIR}/litellm.log"
    exit 1
}

# Start traffic generator
start_traffic() {
    info "Starting traffic generator..."
    info "  Scenario: ${SCENARIO}"
    info "  Duration: ${DURATION}"
    info "  TUI: ${TUI_ENABLED}"

    local TUI_FLAG=""
    if [ "$TUI_ENABLED" = true ]; then
        TUI_FLAG="--tui"
    fi

    # Use custom traffic config if provided, otherwise default
    local CONFIG_FILE="${EXAMPLES_DIR}/traffic.yaml"
    if [ -n "$TRAFFIC_CONFIG" ]; then
        CONFIG_FILE="${TRAFFIC_CONFIG}"
        info "  Config: ${CONFIG_FILE}"
    fi

    # Build traffic generator command
    local TRAFFIC_CMD="${PROJECT_ROOT}/target/release/simllm-traffic \
        --config ${CONFIG_FILE} \
        --gateway-url http://localhost:${LITELLM_PORT} \
        --scenario ${SCENARIO} \
        --duration ${DURATION} \
        --prometheus-port ${PROMETHEUS_PORT} \
        --gateway-pid ${LITELLM_PID} \
        ${TUI_FLAG}"

    if [ "$TUI_ENABLED" = true ]; then
        # Run in foreground for TUI
        eval "$TRAFFIC_CMD"
        TRAFFIC_PID=""
    else
        # Run in background
        eval "$TRAFFIC_CMD" > "${LOG_DIR}/traffic.log" 2>&1 &
        TRAFFIC_PID=$!
        info "Traffic generator started (PID: $TRAFFIC_PID)"

        # Wait for completion
        wait "$TRAFFIC_PID"
        TRAFFIC_PID=""
    fi
}

# Print status
print_status() {
    echo ""
    echo "=========================================="
    echo -e "${BLUE}SimLLM Demo Running${NC}"
    echo "=========================================="
    echo ""
    echo "Services:"
    echo "  SimLLM:    http://localhost:${SIMLLM_PORT}"
    echo "  Gateway:   http://localhost:${LITELLM_PORT} (${GATEWAY_VARIANT})"
    echo "  Metrics:   http://localhost:${PROMETHEUS_PORT}/metrics"
    echo ""
    echo "Logs:"
    echo "  SimLLM:    ${LOG_DIR}/simllm.log"
    echo "  LiteLLM:   ${LOG_DIR}/litellm.log"
    echo "  Traffic:   ${LOG_DIR}/traffic.log"
    echo ""
    echo "Press Ctrl+C to stop the demo"
    echo ""
}

# Main
main() {
    parse_args "$@"

    echo ""
    echo "=========================================="
    echo "SimLLM End-to-End Demo"
    echo "=========================================="
    echo ""

    check_prerequisites
    setup_logs
    start_simllm
    start_litellm
    print_status
    start_traffic

    # If we get here without TUI, wait indefinitely
    if [ "$TUI_ENABLED" = false ]; then
        info "Demo complete!"
    fi
}

main "$@"

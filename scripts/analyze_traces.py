#!/usr/bin/env python3
"""
Analyze LLM traces and generate SimLLM profile configuration.

This script takes production LLM traces in JSONL format and generates
a SimLLM profile YAML that accurately simulates the observed behavior.

Usage:
    python analyze_traces.py traces.jsonl --model gpt-4o -o profile.yaml

Trace Format (JSONL, one per line):
    {"model":"gpt-4o","ttft_ms":523,"itl_mean_ms":28,"completion_tokens":156,"status":200}
    {"model":"gpt-4o","ttft_ms":487,"itl_mean_ms":31,"completion_tokens":203,"status":200}

Requirements:
    pip install numpy scipy
"""

import json
import argparse
import sys
from typing import Dict, List, Optional, Any

try:
    import numpy as np
except ImportError:
    print("Error: numpy is required. Install with: pip install numpy")
    sys.exit(1)


def load_traces(filepath: str, model: Optional[str] = None) -> List[Dict[str, Any]]:
    """Load traces from JSONL file."""
    traces = []
    with open(filepath) as f:
        for line_num, line in enumerate(f, 1):
            line = line.strip()
            if not line:
                continue
            try:
                trace = json.loads(line)
                if model is None or trace.get("model") == model:
                    traces.append(trace)
            except json.JSONDecodeError as e:
                print(f"Warning: Skipping invalid JSON on line {line_num}: {e}")
    return traces


def analyze_latency(values: List[Optional[float]], name: str) -> Optional[Dict[str, float]]:
    """Analyze latency distribution and find best-fit parameters."""
    arr = np.array([v for v in values if v is not None and v > 0])

    if len(arr) < 10:
        print(f"  Warning: Only {len(arr)} samples for {name}")
        return None

    # Calculate percentiles
    p50 = np.percentile(arr, 50)
    p95 = np.percentile(arr, 95)
    p99 = np.percentile(arr, 99)

    # For TTFT, log-normal is typically best fit
    log_arr = np.log(arr)
    mu = np.mean(log_arr)
    sigma = np.std(log_arr)

    print(f"\n  {name}:")
    print(f"    Samples: {len(arr)}")
    print(f"    p50: {p50:.0f}ms")
    print(f"    p95: {p95:.0f}ms")
    print(f"    p99: {p99:.0f}ms")
    print(f"    Mean: {np.mean(arr):.0f}ms")
    print(f"    Std: {np.std(arr):.0f}ms")
    print(f"    Log-normal params: μ={mu:.3f}, σ={sigma:.3f}")

    return {
        "p50": round(p50),
        "p95": round(p95),
        "p99": round(p99),
        "mean": round(np.mean(arr)),
        "std": round(np.std(arr)),
    }


def analyze_tokens(values: List[Optional[int]], name: str) -> Optional[Dict[str, float]]:
    """Analyze token count distribution."""
    arr = np.array([v for v in values if v is not None and v > 0])

    if len(arr) < 10:
        print(f"  Warning: Only {len(arr)} samples for {name}")
        return None

    mean = np.mean(arr)
    variance = np.var(arr)

    # Negative binomial dispersion parameter
    # variance = mean + mean^2 / r, so r = mean^2 / (variance - mean)
    if variance > mean:
        dispersion = mean ** 2 / (variance - mean)
    else:
        dispersion = 10  # Low variance, use high dispersion

    print(f"\n  {name}:")
    print(f"    Samples: {len(arr)}")
    print(f"    Mean: {mean:.0f}")
    print(f"    Std: {np.std(arr):.0f}")
    print(f"    Min: {np.min(arr)}, Max: {np.max(arr)}")
    print(f"    Neg-binomial dispersion: {dispersion:.2f}")

    return {
        "mean": round(mean),
        "dispersion": round(min(dispersion, 10), 2),  # Cap at 10
    }


def analyze_errors(traces: List[Dict[str, Any]]) -> Dict[int, float]:
    """Analyze error rates by status code."""
    total = len(traces)
    errors: Dict[int, int] = {}

    for trace in traces:
        status = trace.get("status", 200)
        if status != 200:
            errors[status] = errors.get(status, 0) + 1

    print("\n  Error rates:")
    error_config: Dict[int, float] = {}

    if not errors:
        print("    No errors detected")
    else:
        for status, count in sorted(errors.items()):
            rate = count / total
            print(f"    HTTP {status}: {count}/{total} ({rate*100:.2f}%)")
            error_config[status] = round(rate, 4)

    return error_config


def generate_profile(
    model: str,
    ttft: Optional[Dict[str, float]],
    itl: Optional[Dict[str, float]],
    tokens: Optional[Dict[str, float]],
    errors: Dict[int, float]
) -> str:
    """Generate SimLLM profile YAML."""

    # Use defaults if analysis didn't have enough data
    ttft = ttft or {"p50": 500, "p95": 2500}
    itl = itl or {"mean": 25, "std": 8}
    tokens = tokens or {"mean": 150, "dispersion": 0.4}

    jitter_pct = round(itl["std"] / itl["mean"] * 100) if itl["mean"] > 0 else 30

    profile = f"""# SimLLM Profile generated from production traces
# Model: {model}

profiles:
  - name: {model}
    protocol: openai

    latency:
      ttft_ms:
        dist: lognormal
        p50: {ttft['p50']}
        p95: {ttft['p95']}
      itl_ms:
        dist: normal_pos
        mean: {itl['mean']}
        jitter_pct: {jitter_pct}

    tokens:
      output_len_tokens:
        dist: negbin
        mean: {tokens['mean']}
        dispersion: {tokens['dispersion']}

    errors:
      http:"""

    if errors:
        for status, rate in sorted(errors.items()):
            profile += f"""
        {status}:
          base_prob: {rate}"""
    else:
        profile += """
        429:
          base_prob: 0.001
        500:
          base_prob: 0.0005"""

    profile += """

    # Optional: Add drift based on observed load patterns
    # latency:
    #   ttft_ms:
    #     drift:
    #       signal: rps
    #       points:
    #         - { at: 0, add_ms: 0 }
    #         - { at: 100, add_ms: 200 }
    #         - { at: 300, add_ms: 500 }
"""

    return profile


def main():
    parser = argparse.ArgumentParser(
        description="Analyze LLM traces and generate SimLLM profile",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="""
Trace Format (JSONL):
  Each line should be a JSON object with these fields:
  - model: Model name (e.g., "gpt-4o")
  - ttft_ms: Time to first token in milliseconds
  - itl_mean_ms: Mean inter-token latency in milliseconds (optional)
  - completion_tokens: Number of output tokens
  - status: HTTP status code (200, 429, 500, etc.)

Example:
  {"model":"gpt-4o","ttft_ms":523,"itl_mean_ms":28,"completion_tokens":156,"status":200}
"""
    )
    parser.add_argument("traces", help="Path to traces JSONL file")
    parser.add_argument("--model", "-m", help="Filter by model name")
    parser.add_argument("--output", "-o", help="Output YAML file")
    parser.add_argument("--quiet", "-q", action="store_true", help="Suppress analysis output")
    args = parser.parse_args()

    if not args.quiet:
        print(f"Loading traces from {args.traces}...")

    try:
        traces = load_traces(args.traces, args.model)
    except FileNotFoundError:
        print(f"Error: File not found: {args.traces}")
        sys.exit(1)

    if not traces:
        print("No traces found!" + (f" (filtered by model={args.model})" if args.model else ""))
        sys.exit(1)

    if not args.quiet:
        print(f"Loaded {len(traces)} traces" + (f" for model {args.model}" if args.model else ""))
        print("\n" + "=" * 60)
        print("ANALYSIS RESULTS")
        print("=" * 60)

    # Analyze
    ttft = analyze_latency([t.get("ttft_ms") for t in traces], "TTFT")
    itl = analyze_latency([t.get("itl_mean_ms") for t in traces], "ITL (mean)")
    tokens = analyze_tokens([t.get("completion_tokens") for t in traces], "Output Tokens")
    errors = analyze_errors(traces)

    # Generate profile
    model = args.model or traces[0].get("model", "custom-model")
    profile = generate_profile(model, ttft, itl, tokens, errors)

    if not args.quiet:
        print("\n" + "=" * 60)
        print("GENERATED SIMLLM PROFILE")
        print("=" * 60)
        print(profile)

    if args.output:
        with open(args.output, "w") as f:
            f.write(profile)
        print(f"\nProfile saved to {args.output}")
    elif args.quiet:
        # In quiet mode without output file, print profile to stdout
        print(profile)


if __name__ == "__main__":
    main()

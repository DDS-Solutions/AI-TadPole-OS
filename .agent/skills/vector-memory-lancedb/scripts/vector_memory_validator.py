#!/usr/bin/env python3
"""
@docs ARCHITECTURE:Documentation

### AI Context Alignment
- **Subsystem**: Agent Skills / vector-memory-lancedb / vector_memory_validator
- **Primary Entrypoints**: `main`

### ⚠️ Invariants & Non-Negotiables
- `[Structural]` Deterministic execution without side effects outside declared scope.

### 🔍 Debugging & Observability
- **Local Errors**: none
- **Telemetry Targets**: none declared
"""

import sys
import math
import argparse

if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8')


def l2_distance(v1: list[float], v2: list[float]) -> float:
    if len(v1) != len(v2):
        raise ValueError(f"Dimension mismatch: {len(v1)} vs {len(v2)}")
    return math.sqrt(sum((a - b) ** 2 for a, b in zip(v1, v2)))


def cosine_similarity(v1: list[float], v2: list[float]) -> float:
    if len(v1) != len(v2):
        raise ValueError(f"Dimension mismatch: {len(v1)} vs {len(v2)}")

    dot = sum(a * b for a, b in zip(v1, v2))
    norm1 = math.sqrt(sum(a * a for a in v1))
    norm2 = math.sqrt(sum(b * b for b in v2))

    if norm1 == 0.0 or norm2 == 0.0:
        return 0.0
    return dot / (norm1 * norm2)


def cosine_distance(v1: list[float], v2: list[float]) -> float:
    """Normalized cosine distance (1 - cosine_similarity), matching Rust runner/analysis.rs."""
    return 1.0 - cosine_similarity(v1, v2)


def check_deduplication_l2(v1: list[float], v2: list[float], threshold: float = 0.2) -> tuple[bool, float]:
    """Matches live Rust LANCEDB_DEDUPE_THRESHOLD (L2 distance < threshold, default 0.2)."""
    dist = l2_distance(v1, v2)
    return dist < threshold, dist


def check_behavioral_drift(v1: list[float], v2: list[float], threshold: float = 0.85) -> tuple[bool, float]:
    """Matches live Rust LANCEDB_DRIFT_THRESHOLD (cosine distance > threshold, default 0.85)."""
    dist = cosine_distance(v1, v2)
    return dist > threshold, dist


def check_deduplication(v1: list[float], v2: list[float], threshold: float = 0.92) -> tuple[bool, float]:
    """Legacy cosine-similarity helper retained for offline analysis."""
    sim = cosine_similarity(v1, v2)
    return sim >= threshold, sim


def run_self_tests():
    # Live Rust L2 dedupe threshold (default 0.2)
    v1 = [1.0, 0.0, 0.0]
    v2 = [1.0, 0.0, 0.0]
    is_dupe_l2, dist_l2 = check_deduplication_l2(v1, v2, threshold=0.2)
    assert is_dupe_l2 is True and math.isclose(dist_l2, 0.0)

    # Distinct unit vectors have L2 distance sqrt(2) ~= 1.414 -> NOT duplicate at 0.2
    v3 = [0.0, 1.0, 0.0]
    is_dupe_l2_far, dist_l2_far = check_deduplication_l2(v1, v3, threshold=0.2)
    assert is_dupe_l2_far is False and dist_l2_far > 1.0

    # Live Rust SEC-06 behavioral drift (cosine distance > 0.85)
    drifted, cdist = check_behavioral_drift(v1, v3, threshold=0.85)
    assert drifted is True and math.isclose(cdist, 1.0)
    aligned, cdist_ok = check_behavioral_drift(v1, [1.0, 0.05, 0.0], threshold=0.85)
    assert aligned is False and cdist_ok < 0.01

    # Legacy cosine similarity helper still works
    is_dupe, sim = check_deduplication(v1, [1.0, 0.05, 0.0], threshold=0.92)
    assert is_dupe is True and sim > 0.95

    print("[PASS] vector_memory_validator self-tests passed successfully.")
    return 0


def main():
    parser = argparse.ArgumentParser(description="Vector Memory & Similarity Validator")
    parser.add_argument("--test", action="store_true", help="Run self-tests")

    args = parser.parse_args()
    if args.test:
        sys.exit(run_self_tests())

    print("[vector_memory_validator] Ready. Use --test to verify similarity logic.")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""
@docs ARCHITECTURE:Documentation

### AI Context Alignment
- **Subsystem**: Agent Skills / a2a-protocol / capability_key_validator
- **Primary Entrypoints**: `main`

### ⚠️ Invariants & Non-Negotiables
- `[Structural]` Deterministic execution without side effects outside declared scope.

### 🔍 Debugging & Observability
- **Local Errors**: none
- **Telemetry Targets**: none declared
"""

import sys
import re
import argparse

if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8')


# Mode A (implemented): metering defaults are $0.50/agent, $5.00/mission, 10 USDC unconfigured A2A daily cap.
# Mode B (planned A2E-02): on-chain Web3 settlement oversight gate threshold ($50.00).
MODE_A_DEFAULT_AGENT_BUDGET_USD = 0.50
MODE_A_DEFAULT_MISSION_BUDGET_USD = 5.00
DEFAULT_MAX_BUDGET = 50.0  # Planned Mode B (A2E-02) on-chain settlement threshold
HEX_KEY_64_RE = re.compile(r"^[0-9a-fA-F]{64}$")


def validate_agent_budget(budget: float, has_oversight_sig: bool) -> tuple[bool, str]:
    if budget <= 0:
        return False, "Budget must be greater than zero."
    if budget > DEFAULT_MAX_BUDGET and not has_oversight_sig:
        return False, f"Budget of ${budget:.2f} exceeds Mode B threshold (${DEFAULT_MAX_BUDGET:.2f}) without oversight signature."
    return True, "Valid"


def validate_key_format(key: str) -> bool:
    """Matches live server-rs crypto.rs: 32 decoded bytes encoded as 64 hex characters."""
    return isinstance(key, str) and bool(HEX_KEY_64_RE.match(key.strip()))


def run_self_tests():
    # 1. Budget under threshold without sig: Valid
    valid, msg = validate_agent_budget(25.0, False)
    assert valid is True

    # 2. Budget over threshold without sig: Invalid
    valid2, msg2 = validate_agent_budget(75.0, False)
    assert valid2 is False
    assert "exceeds" in msg2

    # 3. Budget over threshold with sig: Valid
    valid3, msg3 = validate_agent_budget(75.0, True)
    assert valid3 is True

    # 4. Key format (strict 64 hex chars = 32 bytes matching server-rs/src/agent/runner/tools/capability/crypto.rs)
    assert validate_key_format("0123456789abcdef" * 4) is True
    assert validate_key_format("abcdef0123456789abcdef0123456789") is False  # only 16 bytes
    assert validate_key_format("z" * 64) is False  # non-hex
    assert validate_key_format("short") is False

    print("[PASS] capability_key_validator self-tests passed successfully.")
    return 0


def main():
    parser = argparse.ArgumentParser(description="A2A Capability Key & Budget Validator")
    parser.add_argument("--budget", type=float, help="Requested budget in USD")
    parser.add_argument("--has-sig", action="store_true", help="Oversight signature present")
    parser.add_argument("--test", action="store_true", help="Run self-tests")

    args = parser.parse_args()
    if args.test:
        sys.exit(run_self_tests())

    if args.budget is not None:
        valid, msg = validate_agent_budget(args.budget, args.has_sig)
        if valid:
            print(f"[OK] Budget ${args.budget:.2f} approved.")
        else:
            print(f"[FAIL] Budget denied: {msg}")
            sys.exit(1)


if __name__ == "__main__":
    main()

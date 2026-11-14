#!/usr/bin/env bash
set -eo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==========================================================="
echo "  CINEVERSE v2 — PRE-FLIGHT DEPLOYMENT GATE VERIFICATION  "
echo "==========================================================="

# --- Gate 1: Contracts & Route Inventory ---
echo ""
echo "[Gate 1] Checking Contracts, Schemas & Route Inventory..."
node scripts/inspect-contract-source.cjs --check
python3 -m unittest tests.contracts.test_contracts.Contracts.test_current_route_and_model_inventory
echo ">>> Gate 1: PASS"

# --- Gate 2: Node.js Unit & Security Suite ---
echo ""
echo "[Gate 2] Running Node.js Test Suite (46 Tests)..."
npm test
echo ">>> Gate 2: PASS"

# --- Gate 3: Rust Workspace & Invariant Tests ---
echo ""
echo "[Gate 3] Checking & Testing Rust Backend Workspace..."
cargo check --workspace --manifest-path backend/Cargo.toml
cargo test --workspace --manifest-path backend/Cargo.toml
echo ">>> Gate 3: PASS"

# --- Gate 4: DevSecOps Hardening & Vulnerability Audit ---
echo ""
echo "[Gate 4] Checking DevSecOps, Container Hardening & Dependency Audit..."
npm audit --omit=dev --audit-level=high
python3 -c "import yaml; c = yaml.safe_load(open('deploy/docker-compose.yml')); assert len(c['services']) >= 8, 'Incomplete services in compose'"
echo ">>> Gate 4: PASS"

echo ""
echo "==========================================================="
echo "  ALL GATES PASSED! READY FOR COMMIT, PUSH & DEPLOYMENT.  "
echo "==========================================================="

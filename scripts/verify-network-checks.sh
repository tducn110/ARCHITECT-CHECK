#!/usr/bin/env bash
# ==============================================================================
# CINEVERSE v2 — NETWORK & SECURITY ISOLATION VERIFICATION SUITE
# Validates SEC-TC-06 Network Isolation Invariants for Payment & Identity Services
# ==============================================================================
set -euo pipefail

RED='\033[0;31m'
GREEN='\033[0;32m'
BLUE='\033[0;34m'
YELLOW='\033[1;33m'
NC='\033[0m'

echo -e "${BLUE}===========================================================${NC}"
echo -e "${BLUE}  CINEVERSE v2 — NETWORK ISOLATION & SECURITY AUDIT       ${NC}"
echo -e "${BLUE}===========================================================${NC}"

# 1. Health Probe Checks
echo -e "\n${YELLOW}[Test 1] Verifying Service Health Probes...${NC}"

echo -n "  Checking Payment Service (/healthz)... "
PAYMENT_HEALTH=$(docker exec cineverse-payment-service curl -sf http://127.0.0.1:5005/healthz < /dev/null || echo "FAILED")
case "$PAYMENT_HEALTH" in
    *healthy*) echo -e "${GREEN}PASS${NC} (Status: healthy)" ;;
    *) echo -e "${RED}FAIL${NC} ($PAYMENT_HEALTH)"; exit 1 ;;
esac

echo -n "  Checking Identity Service (/healthz)... "
IDENTITY_HEALTH=$(docker exec cineverse-identity-service curl -sf http://127.0.0.1:5001/healthz < /dev/null || echo "FAILED")
case "$IDENTITY_HEALTH" in
    *OK*) echo -e "${GREEN}PASS${NC} (Status: OK)" ;;
    *) echo -e "${RED}FAIL${NC} ($IDENTITY_HEALTH)"; exit 1 ;;
esac

# 2. Network Isolation Test: Payment Service Ingress Protection
echo -e "\n${YELLOW}[Test 2] Verifying Payment Service Ingress Isolation (SEC-TC-06)...${NC}"

echo -n "  Testing catalog-service -> payment-service (Must be BLOCKED)... "
if docker exec cineverse-catalog-service curl -s --connect-timeout 2 http://payment-service:5005/healthz < /dev/null > /dev/null 2>&1; then
    echo -e "${RED}LEAK DETECTED${NC}: catalog-service can reach payment-service!"
    exit 1
else
    echo -e "${GREEN}ISOLATED${NC} (Connection refused/timeout as required)"
fi

echo -n "  Testing user-activity-service -> payment-service (Must be BLOCKED)... "
if docker exec cineverse-user-activity-service curl -s --connect-timeout 2 http://payment-service:5005/healthz < /dev/null > /dev/null 2>&1; then
    echo -e "${RED}LEAK DETECTED${NC}: user-activity-service can reach payment-service!"
    exit 1
else
    echo -e "${GREEN}ISOLATED${NC} (Connection refused/timeout as required)"
fi

echo -n "  Testing playback-service -> payment-service (Must be ALLOWED for INT-03)... "
PLAYBACK_TO_PAYMENT=$(docker exec cineverse-playback-service curl -sf --connect-timeout 2 http://payment-service:5005/healthz < /dev/null || echo "FAILED")
case "$PLAYBACK_TO_PAYMENT" in
    *healthy*) echo -e "${GREEN}AUTHORIZED${NC} (INT-03 entitlement channel active)" ;;
    *) echo -e "${RED}FAIL${NC} ($PLAYBACK_TO_PAYMENT)"; exit 1 ;;
esac

# 3. Network Isolation Test: Payment Service Egress Containment
echo -e "\n${YELLOW}[Test 3] Verifying Payment Service Egress Containment...${NC}"

echo -n "  Testing payment-service -> identity-service (Must be BLOCKED)... "
if docker exec cineverse-payment-service curl -s --connect-timeout 2 http://identity-service:5001/healthz < /dev/null > /dev/null 2>&1; then
    echo -e "${RED}LEAK DETECTED${NC}: payment-service can reach identity-service!"
    exit 1
else
    echo -e "${GREEN}CONTAINED${NC} (No cross-subnet leakage)"
fi

echo -n "  Testing payment-service -> catalog-service (Must be BLOCKED)... "
if docker exec cineverse-payment-service curl -s --connect-timeout 2 http://catalog-service:8081/healthz < /dev/null > /dev/null 2>&1; then
    echo -e "${RED}LEAK DETECTED${NC}: payment-service can reach catalog-service!"
    exit 1
else
    echo -e "${GREEN}CONTAINED${NC} (No cross-subnet leakage)"
fi

# 4. Gateway Ingress Routing Verification
echo -e "\n${YELLOW}[Test 4] Verifying Gateway Reverse Proxy Routing...${NC}"

echo -n "  Testing api-gateway -> payment plans (/api/payment/plans)... "
GW_PAYMENT=$(curl -sf http://127.0.0.1:8090/api/payment/plans || echo "FAILED")
case "$GW_PAYMENT" in
    *plans*) echo -e "${GREEN}PASS${NC} (200 OK)" ;;
    *) echo -e "${RED}FAIL${NC} ($GW_PAYMENT)"; exit 1 ;;
esac

echo -n "  Testing api-gateway -> playback entitlement (/api/playback/entitlement)... "
GW_PLAYBACK=$(curl -sf http://127.0.0.1:8090/api/playback/entitlement || echo "FAILED")
case "$GW_PLAYBACK" in
    *success*) echo -e "${GREEN}PASS${NC} (200 OK)" ;;
    *) echo -e "${RED}FAIL${NC} ($GW_PLAYBACK)"; exit 1 ;;
esac

echo -e "\n${GREEN}===========================================================${NC}"
echo -e "${GREEN}  ALL NETWORK ISOLATION & HEALTH CHECKS PASSED (100%)      ${NC}"
echo -e "${GREEN}===========================================================${NC}"

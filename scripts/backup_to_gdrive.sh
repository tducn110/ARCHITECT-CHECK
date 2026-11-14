#!/usr/bin/env bash
set -eo pipefail

# ==============================================================================
# CINEVERSE v2 — Automated Encrypted Database Backup to Google Drive
#
# Features:
# - Microservice-level pg_dump (individual recovery) + Cluster-level pg_dumpall
# - Gzip compression + GPG AES-256 Symmetric Encryption
# - Direct sync to Google Drive via rclone
# - Zero-Retention Local Security: Staging files wiped immediately on exit
# - Automated 14-day Retention Lifecycle Management on Google Drive
# ==============================================================================

# Configuration
CONFIG_ENV="${CONFIG_ENV:-/etc/cineverse/.env.production}"
if [[ -f "$CONFIG_ENV" ]]; then
  # shellcheck source=/dev/null
  source "$CONFIG_ENV"
fi

DB_CONTAINER="${DB_CONTAINER:-cineverse-payment-db}"
DB_USER="${POSTGRES_USER:-payment_admin}"
REMOTE_DEST="${RCLONE_REMOTE_DEST:-gdrive:Backups/CineVerse}"
RETENTION_DAYS="${BACKUP_RETENTION_DAYS:-14}"
GPG_PASSPHRASE="${BACKUP_GPG_PASSPHRASE:-cineverse_master_secure_backup_key_2026}"

TIMESTAMP=$(date +"%Y%m%d_%H%M%S")
TEMP_DIR=$(mktemp -d -t cineverse-backup-"${TIMESTAMP}"-XXXXXX)
chmod 700 "$TEMP_DIR"

# Ensure cleanup on ANY exit (success, error, or interrupt)
cleanup() {
  local exit_code=$?
  if [[ -d "$TEMP_DIR" ]]; then
    # Secure wipe: zero out then remove
    find "$TEMP_DIR" -type f -exec shred -u -z {} + 2>/dev/null || rm -rf "$TEMP_DIR"
  fi
  exit "$exit_code"
}
trap cleanup EXIT INT TERM

echo "================================================================="
echo "  CINEVERSE v2 — ENCRYPTED BACKUP DISPATCH: ${TIMESTAMP}  "
echo "================================================================="

# Check container health
if ! docker inspect -f '{{.State.Running}}' "$DB_CONTAINER" 2>/dev/null | grep -q 'true'; then
  echo "[-] ERROR: Database container ${DB_CONTAINER} is not running!" >&2
  exit 1
fi

DATABASES=(
  "cineverse_catalog"
  "cineverse_identity"
  "cineverse_activity"
  "cineverse_payment"
  "cineverse_playback"
)

# 1. Individual Microservice Database Dumps
for db in "${DATABASES[@]}"; do
  echo "[+] Dumping microservice database: ${db}..."
  DUMP_FILE="${TEMP_DIR}/${db}_${TIMESTAMP}.sql.gz"
  docker exec "$DB_CONTAINER" pg_dump -U "$DB_USER" -d "$db" --clean --if-exists | gzip > "$DUMP_FILE"
  
  # Symmetric AES-256 Encryption
  echo "    Encrypting ${db} with GPG AES-256..."
  echo "$GPG_PASSPHRASE" | gpg --batch --yes --symmetric --cipher-algo AES256 --passphrase-fd 0 -o "${DUMP_FILE}.gpg" "$DUMP_FILE"
  rm -f "$DUMP_FILE"
done

# 2. Full Cluster Dump (all DBs + roles + schemas)
echo "[+] Dumping full PostgreSQL cluster: cluster_full_${TIMESTAMP}..."
CLUSTER_FILE="${TEMP_DIR}/cluster_full_${TIMESTAMP}.sql.gz"
docker exec "$DB_CONTAINER" pg_dumpall -U "$DB_USER" --clean | gzip > "$CLUSTER_FILE"
echo "    Encrypting cluster dump with GPG AES-256..."
echo "$GPG_PASSPHRASE" | gpg --batch --yes --symmetric --cipher-algo AES256 --passphrase-fd 0 -o "${CLUSTER_FILE}.gpg" "$CLUSTER_FILE"
rm -f "$CLUSTER_FILE"

# 3. Generate Checksums
echo "[+] Generating SHA256 checksums..."
(cd "$TEMP_DIR" && sha256sum ./*.gpg > "SHA256SUMS_${TIMESTAMP}.txt")

# 4. Upload to Google Drive via rclone
echo "[+] Syncing encrypted artifacts to Google Drive: ${REMOTE_DEST}/${TIMESTAMP}/..."
rclone copy "$TEMP_DIR" "${REMOTE_DEST}/${TIMESTAMP}/" \
  --transfers 4 \
  --checkers 8 \
  --fast-list

# 5. Apply Retention Policy on Google Drive
echo "[+] Enforcing ${RETENTION_DAYS}-day retention cleanup on ${REMOTE_DEST}..."
rclone delete "${REMOTE_DEST}" --min-age "${RETENTION_DAYS}d" 2>/dev/null || true
rclone rmdirs "${REMOTE_DEST}" --leave-root 2>/dev/null || true

echo ""
echo "================================================================="
echo "  [SUCCESS] Backup completed, encrypted, and synced to GDrive!   "
echo "  Remote Destination: ${REMOTE_DEST}/${TIMESTAMP}/               "
echo "  Local temporary files shredded successfully.                   "
echo "================================================================="

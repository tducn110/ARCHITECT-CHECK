#!/usr/bin/env bash
set -eo pipefail

# ==============================================================================
# CINEVERSE v2 — Encrypted Database Restore Runbook from Google Drive
#
# Usage:
#   ./scripts/restore_from_gdrive.sh --list
#   ./scripts/restore_from_gdrive.sh --db cineverse_catalog --timestamp <YYYYMMDD_HHMMSS>
#   ./scripts/restore_from_gdrive.sh --cluster --timestamp <YYYYMMDD_HHMMSS>
# ==============================================================================

CONFIG_ENV="${CONFIG_ENV:-/etc/cineverse/.env.production}"
if [[ -f "$CONFIG_ENV" ]]; then
  # shellcheck source=/dev/null
  source "$CONFIG_ENV"
fi

DB_CONTAINER="${DB_CONTAINER:-cineverse-payment-db}"
DB_USER="${POSTGRES_USER:-payment_admin}"
REMOTE_DEST="${RCLONE_REMOTE_DEST:-gdrive:Backups/CineVerse}"
GPG_PASSPHRASE="${BACKUP_GPG_PASSPHRASE:-cineverse_master_secure_backup_key_2026}"

usage() {
  echo "Usage:"
  echo "  $0 --list"
  echo "  $0 --db <dbname> --timestamp <YYYYMMDD_HHMMSS> [--yes]"
  echo "  $0 --cluster --timestamp <YYYYMMDD_HHMMSS> [--yes]"
  exit 1
}

MODE=""
TARGET_DB=""
TARGET_TS=""
AUTO_CONFIRM=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --list)
      MODE="list"
      shift
      ;;
    --db)
      MODE="db"
      TARGET_DB="$2"
      shift 2
      ;;
    --cluster)
      MODE="cluster"
      shift
      ;;
    --timestamp)
      TARGET_TS="$2"
      shift 2
      ;;
    --yes)
      AUTO_CONFIRM=true
      shift
      ;;
    *)
      usage
      ;;
  esac
done

if [[ "$MODE" == "list" ]]; then
  echo ">>> Available CineVerse backups in Google Drive (${REMOTE_DEST}):"
  rclone lsf "${REMOTE_DEST}/" | sort -r
  exit 0
fi

if [[ -z "$MODE" || -z "$TARGET_TS" ]]; then
  usage
fi

TEMP_DIR=$(mktemp -d -t cineverse-restore-"${TARGET_TS}"-XXXXXX)
chmod 700 "$TEMP_DIR"
cleanup() {
  rm -rf "$TEMP_DIR"
}
trap cleanup EXIT INT TERM

if [[ "$MODE" == "db" ]]; then
  if [[ -z "$TARGET_DB" ]]; then
    echo "[-] ERROR: --db requires database name (e.g., cineverse_catalog)" >&2
    exit 1
  fi

  ARCHIVE_NAME="${TARGET_DB}_${TARGET_TS}.sql.gz.gpg"
  REMOTE_FILE="${REMOTE_DEST}/${TARGET_TS}/${ARCHIVE_NAME}"

  echo "[+] Fetching ${ARCHIVE_NAME} from Google Drive..."
  rclone copy "${REMOTE_FILE}" "$TEMP_DIR/"

  if [[ ! -f "$TEMP_DIR/$ARCHIVE_NAME" ]]; then
    echo "[-] ERROR: Archive not found in Google Drive: ${REMOTE_FILE}" >&2
    exit 1
  fi

  echo "[+] Decrypting with GPG AES-256..."
  echo "$GPG_PASSPHRASE" | gpg --batch --yes --decrypt --passphrase-fd 0 -o "$TEMP_DIR/${TARGET_DB}.sql.gz" "$TEMP_DIR/$ARCHIVE_NAME"

  if ! $AUTO_CONFIRM; then
    read -r -p "[!] WARNING: This will overwrite data in database '${TARGET_DB}'. Proceed? (y/N) " confirm
    if [[ "$confirm" != [yY] && "$confirm" != [yY][eE][sS] ]]; then
      echo "Aborted."
      exit 0
    fi
  fi

  echo "[+] Restoring to PostgreSQL database '${TARGET_DB}'..."
  gunzip -c "$TEMP_DIR/${TARGET_DB}.sql.gz" | docker exec -i "$DB_CONTAINER" psql -U "$DB_USER" -d "$TARGET_DB"
  echo ">>> [SUCCESS] Database '${TARGET_DB}' restored from backup ${TARGET_TS}!"

elif [[ "$MODE" == "cluster" ]]; then
  ARCHIVE_NAME="cluster_full_${TARGET_TS}.sql.gz.gpg"
  REMOTE_FILE="${REMOTE_DEST}/${TARGET_TS}/${ARCHIVE_NAME}"

  echo "[+] Fetching full cluster archive ${ARCHIVE_NAME} from Google Drive..."
  rclone copy "${REMOTE_FILE}" "$TEMP_DIR/"

  if [[ ! -f "$TEMP_DIR/$ARCHIVE_NAME" ]]; then
    echo "[-] ERROR: Archive not found in Google Drive: ${REMOTE_FILE}" >&2
    exit 1
  fi

  echo "[+] Decrypting cluster dump..."
  echo "$GPG_PASSPHRASE" | gpg --batch --yes --decrypt --passphrase-fd 0 -o "$TEMP_DIR/cluster.sql.gz" "$TEMP_DIR/$ARCHIVE_NAME"

  if ! $AUTO_CONFIRM; then
    read -r -p "[!] CAUTION: This will overwrite ALL CineVerse databases and schemas. Proceed? (y/N) " confirm
    if [[ "$confirm" != [yY] && "$confirm" != [yY][eE][sS] ]]; then
      echo "Aborted."
      exit 0
    fi
  fi

  echo "[+] Restoring full PostgreSQL cluster..."
  gunzip -c "$TEMP_DIR/cluster.sql.gz" | docker exec -i "$DB_CONTAINER" psql -U "$DB_USER" -d postgres
  echo ">>> [SUCCESS] Full cluster restored from backup ${TARGET_TS}!"
fi

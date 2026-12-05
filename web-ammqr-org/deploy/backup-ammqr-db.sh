#!/usr/bin/env bash
# Daily automated encrypted SQLite WAL snapshot backup for ammqr.org (Item #21)
# Isolated strictly to /opt/ammqr-web/storage (NEVER touches /play or /msgame).
set -euo pipefail

DB="/opt/ammqr-web/storage/ammqr.sqlite"
BACKUP_DIR="/opt/ammqr-web/storage/backups"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RAW_SNAP="${BACKUP_DIR}/ammqr-${STAMP}.sqlite"
ENC_SNAP="${RAW_SNAP}.gz.enc"
KEY_FILE="/opt/ammqr-web/storage/.backup-key"

mkdir -p "${BACKUP_DIR}"
chmod 700 "${BACKUP_DIR}"

if [ ! -f "${KEY_FILE}" ]; then
  openssl rand -hex 32 > "${KEY_FILE}"
  chmod 600 "${KEY_FILE}"
fi

# Online WAL-safe SQLite backup via Node.js built-in sqlite VACUUM INTO
/usr/bin/node -e "
  const { DatabaseSync } = require('node:sqlite');
  const db = new DatabaseSync(process.argv[1], { readOnly: true });
  db.exec('PRAGMA busy_timeout = 5000;');
  db.exec(\"VACUUM INTO '\" + process.argv[2] + \"'\");
  db.close();
" "${DB}" "${RAW_SNAP}"

gzip -c "${RAW_SNAP}" | openssl enc -aes-256-cbc -pbkdf2 -iter 100000 -salt -pass "file:${KEY_FILE}" -out "${ENC_SNAP}"
rm -f "${RAW_SNAP}"
chmod 600 "${ENC_SNAP}"

# Retain last 14 daily encrypted backups
ls -1t "${BACKUP_DIR}"/ammqr-*.sqlite.gz.enc 2>/dev/null | tail -n +15 | xargs -r rm -f
echo "[ammqr-backup] OK ${ENC_SNAP} ($(stat -c%s "${ENC_SNAP}") B)"

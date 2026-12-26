#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd -- "$project_root"
for tool in rustup rustc cargo cc pkg-config docker psql curl tmux git; do
  command -v "$tool" >/dev/null || { printf 'Missing command: %s\n' "$tool" >&2; exit 1; }
done
rustc --version
cargo --version
cargo fmt --version
cargo clippy --version
pkg-config --modversion openssl
docker compose version
docker info --format 'Docker server: {{.ServerVersion}}'
git rev-parse --show-toplevel

for url in https://index.crates.io/config.json https://static.rust-lang.org/dist/channel-rust-stable.toml; do
  "$project_root/scripts/with-dev-env.sh" curl --head --fail --silent --show-error \
    --connect-timeout 5 --max-time 20 --output /dev/null "$url"
  printf 'Network OK: %s\n' "$url"
done

# PGPASSWORD keeps credentials out of command-line arguments and tool output.
"$project_root/scripts/with-dev-env.sh" bash -euo pipefail -c '
  export PGPASSWORD="$POSTGRES_PASSWORD" PGCONNECT_TIMEOUT=5
  for database in "$POSTGRES_DB" center_ai_test; do
    psql -X --no-password -h 127.0.0.1 -p "$POSTGRES_PORT" -U "$POSTGRES_USER" \
      -d "$database" -v ON_ERROR_STOP=1 -Atc "SELECT current_database(), 1 + 1;"
  done
'
printf '%s\n' 'Development environment checks passed.'


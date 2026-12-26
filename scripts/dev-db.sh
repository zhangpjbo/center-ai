#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -f "$project_root/.env.local" ]]; then
  printf '%s\n' 'Missing .env.local; see docs/development.md.' >&2
  exit 1
fi
if [[ $# -eq 0 ]]; then
  set -- up -d --wait --wait-timeout 60
fi
exec docker compose --project-directory "$project_root" \
  --env-file "$project_root/.env.local" -f "$project_root/compose.dev.yaml" "$@"


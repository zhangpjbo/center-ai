#!/usr/bin/env bash
set -euo pipefail
project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd -- "$project_root"
if [[ -z "${TEST_DATABASE_URL:-}" ]]; then
  if [[ "${CENTER_AI_TEST_ENV_LOADED:-0}" == 1 ]]; then
    printf '%s\n' 'TEST_DATABASE_URL is required in .env.local.' >&2
    exit 2
  fi
  exec ./scripts/with-dev-env.sh env CENTER_AI_TEST_ENV_LOADED=1 "$0" "$@"
fi
if [[ ! -d node_modules/@playwright/test ]]; then
  printf '%s\n' 'Install browser test dependencies with npm ci and npx playwright install chromium.' >&2
  exit 2
fi
export CARGO_BUILD_JOBS=1
cargo build --locked
exec python3 tests/runner.py e2e "$@"

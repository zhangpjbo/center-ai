#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd -- "$project_root"

mode="${1:---full}"
if [[ $# -gt 1 ]]; then
  printf '%s\n' 'Usage: scripts/verify.sh [--core|--full]' >&2
  exit 2
fi
case "$mode" in
  --core|--full) ;;
  --help|-h) printf '%s\n' 'Usage: scripts/verify.sh [--core|--full]'; exit 0 ;;
  *) printf 'Unknown verification mode: %s\n' "$mode" >&2; exit 2 ;;
esac

if [[ ! -f Cargo.toml ]]; then
  printf '%s\n' 'Backend not implemented: create the root Cargo.toml during M1. Product verification has not passed.' >&2
  exit 2
fi
if [[ ! -f Cargo.lock ]]; then
  printf '%s\n' 'Cargo.lock is required for reproducible application verification.' >&2
  exit 2
fi

if [[ "$mode" == --full ]]; then
  for required_file in README.md docs/architecture.md docs/openapi.yaml; do
    if [[ ! -s "$required_file" ]]; then
      printf 'Missing delivery file: %s\n' "$required_file" >&2
      exit 2
    fi
  done
  for required_script in scripts/test-integration.sh scripts/test-e2e.sh; do
    if [[ ! -x "$required_script" ]]; then
      printf 'Missing executable acceptance script: %s\n' "$required_script" >&2
      exit 2
    fi
  done
fi

# In CI, supply TEST_DATABASE_URL explicitly. On this host use the trusted,
# ignored local file through the shared wrapper. Do not log database URLs.
if [[ -f .env.local && "${CENTER_AI_VERIFY_ENV_LOADED:-0}" != 1 ]]; then
  exec "$project_root/scripts/with-dev-env.sh" env CENTER_AI_VERIFY_ENV_LOADED=1 \
    "$project_root/scripts/verify.sh" "$mode"
fi

python3 - <<'PY'
import os
from urllib.parse import unquote, urlsplit

try:
    url = urlsplit(os.environ.get('TEST_DATABASE_URL', ''))
    name = unquote(url.path.removeprefix('/'))
    host = url.hostname
except ValueError:
    raise SystemExit('Invalid TEST_DATABASE_URL; credentials are not printed.')

if url.scheme not in ('postgres', 'postgresql') or host not in ('127.0.0.1', 'localhost', '::1', 'postgres'):
    raise SystemExit('TEST_DATABASE_URL must target a local or CI PostgreSQL test service.')
if name != 'center_ai_test' and not name.startswith('center_ai_test_'):
    raise SystemExit('Use center_ai_test or a database prefixed center_ai_test_; development data must not be used.')
if url.query or url.fragment:
    raise SystemExit('Use a test database URL without query parameters or a fragment to avoid connection overrides.')
PY

export DATABASE_URL="$TEST_DATABASE_URL"
export CARGO_BUILD_JOBS=1
export RUST_TEST_THREADS=1

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node --check i18n.js
node --check app.js
node --check data.js
node --check api.js
node --check boot.js
node tests/frontend.cjs
python3 scripts/check-contract.py
python3 -I scripts/update-price-catalog.py --self-test

if [[ "$mode" == --core ]]; then
  printf '%s\n' 'Core checks passed. Full product acceptance still requires scripts/verify.sh.'
  exit 0
fi

./scripts/test-integration.sh
./scripts/test-e2e.sh
printf '%s\n' 'Automated acceptance passed. Check requirement coverage and external-validation status before declaring delivery complete.'

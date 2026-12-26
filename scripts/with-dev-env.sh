#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -f "$project_root/.env.local" ]]; then
  printf '%s\n' 'Missing .env.local; see docs/development.md.' >&2
  exit 1
fi
if [[ $# -eq 0 ]]; then
  printf '%s\n' 'Usage: scripts/with-dev-env.sh <command> [arguments...]' >&2
  exit 2
fi

set -a
# This is a trusted local file containing generated development credentials.
source "$project_root/.env.local"
set +a

# curl uses lowercase http_proxy; other tools may use uppercase variants.
export http_proxy="${HTTP_PROXY:-${http_proxy:-}}"
export https_proxy="${HTTPS_PROXY:-${https_proxy:-}}"
export no_proxy="${NO_PROXY:-${no_proxy:-localhost,127.0.0.1,::1}}"
cd -- "$project_root"
exec "$@"


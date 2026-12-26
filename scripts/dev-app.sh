#!/usr/bin/env bash
set -euo pipefail
project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd -- "$project_root"
app_session="center-ai-dev-app"
case "${1:-status}" in
  start)
    if tmux has-session -t "=$app_session" 2>/dev/null; then
      printf '%s\n' 'Development application session is already running.'
      exit 0
    fi
    if [[ ! -x target/debug/center-ai ]]; then
      printf '%s\n' 'Build first: ./scripts/with-dev-env.sh cargo build --locked' >&2
      exit 1
    fi
    mkdir -p artifacts
    tmux new-session -d -s "$app_session" -c "$project_root" \
      './scripts/with-dev-env.sh ./target/debug/center-ai >> artifacts/dev-server.log 2>&1'
    printf '%s\n' 'Development application started in tmux. Check artifacts/dev-server.log and /readyz.'
    ;;
  stop)
    if tmux has-session -t "=$app_session" 2>/dev/null; then
      tmux send-keys -t "$app_session:" C-c
      printf '%s\n' 'Graceful shutdown requested.'
    else
      printf '%s\n' 'Development application is not running in its tmux session.'
    fi
    ;;
  status)
    if tmux has-session -t "=$app_session" 2>/dev/null; then
      printf '%s\n' 'Development application tmux session is running.'
    else
      printf '%s\n' 'Development application tmux session is stopped.'
      exit 1
    fi
    ;;
  *) printf '%s\n' 'Usage: scripts/dev-app.sh [start|stop|status]' >&2; exit 2 ;;
esac

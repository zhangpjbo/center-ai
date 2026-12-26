#!/usr/bin/env python3
"""Fill missing/template application configuration without rotating real secrets."""
import os
from pathlib import Path
import secrets

root = Path(__file__).resolve().parent.parent
path = root / '.env.local'
if not path.is_file():
    raise SystemExit('Prepare database settings in .env.local first; see docs/development.md.')
lines = path.read_text().splitlines()
existing = {line.split('=', 1)[0] for line in lines if '=' in line and not line.lstrip().startswith('#')}
defaults = {
    'APP_BIND': '127.0.0.1:8080',
    'APP_PUBLIC_ORIGIN': 'http://127.0.0.1:8080',
    'APP_MASTER_KEY': secrets.token_hex(32),
    'APP_ADMIN_EMAIL': 'admin@center-ai.com',
    'APP_ADMIN_PASSWORD': secrets.token_urlsafe(30),
    'APP_ALLOW_PRIVATE_UPSTREAMS': 'false',
    'APP_BACKUP_CONTAINER': 'center-ai-dev-postgres-1',
}
os.chmod(path, 0o600)
for index, line in enumerate(lines):
    if '=' not in line or line.lstrip().startswith('#'):
        continue
    key, value = line.split('=', 1)
    if key in defaults and value.startswith('replace_with_'):
        lines[index] = f'{key}={defaults[key]}'
for key, value in defaults.items():
    if key not in existing:
        lines.append(f'{key}={value}')
path.write_text('\n'.join(lines) + '\n')
print('Local application configuration is ready in .env.local (mode 600). Secrets were not printed.')

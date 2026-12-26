#!/usr/bin/env python3
"""Validate the committed OpenAPI contract and match mounted Axum operations."""
from pathlib import Path
import re
import sys

local = Path(__file__).resolve().parent.parent / '.tools/python-checks'
if local.is_dir(): sys.path.insert(0,str(local))

try:
    import yaml
    from openapi_spec_validator import validate
except ImportError:
    raise SystemExit('Install contract validation dependencies: python3 -m pip install -r scripts/requirements-checks.txt')

ROOT = Path(__file__).resolve().parent.parent
spec = yaml.safe_load((ROOT / 'docs/openapi.yaml').read_text())
validate(spec)
registered = set()
for path in (ROOT / 'src').rglob('*.rs'):
    source = path.read_text()
    # Match balanced .route(path, handlers) calls, including fluent method routers.
    for match in re.finditer(r'\.route\(\s*"([^"\n]+)"\s*,', source):
        depth, cursor = 1, match.end()
        while cursor < len(source) and depth:
            depth += (source[cursor] == '(') - (source[cursor] == ')')
            cursor += 1
        if match[1] == '/' or match[1] in {'/i18n.js','/api.js','/app.js','/boot.js','/data.js','/style.css'}: continue
        methods = re.findall(r'\b(get|post|put|patch|delete|head|options)\(', source[match.end():cursor])
        registered.update((match[1], method) for method in methods)
contract = {(path, method) for path, operations in spec['paths'].items() for method in operations if method in {'get','post','put','patch','delete','head','options'}}
missing, extra = registered - contract, contract - registered
if missing or extra:
    if missing: print('Missing contract operations:', sorted(missing))
    if extra: print('Contract operations without routes:', sorted(extra))
    sys.exit(1)
print(f'OpenAPI validated; {len(contract)} registered operations match.')

#!/usr/bin/env python3
"""Run real-process integration/browser checks against an isolated database."""
from email.parser import BytesParser
from email.policy import default as email_policy
import contextlib
import base64
import struct
import zlib
import http.cookiejar
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import threading
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parent.parent


def free_port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]


class Mock(BaseHTTPRequestHandler):
    last_user_agent = ''
    last_image_request = None
    def log_message(self, *_args):
        pass

    def do_GET(self):
        if self.path == '/last-image-request':
            body = json.dumps(Mock.last_image_request).encode()
        elif self.path == '/last-user-agent':
            body = json.dumps({'user_agent': Mock.last_user_agent}).encode()
        elif self.path.startswith('/client-versions/'):
            client = self.path.rsplit('/', 1)[-1]
            body = json.dumps({'info': {'version': '9.8.7'}} if client == 'openai-sdk' else {'tag_name': 'curl-9_8_7'} if client == 'curl' else {'version': '9.8.7'}).encode()
        elif self.path.startswith('/geo/'):
            # Local geolocation fixture; browser acceptance never calls public providers.
            body = json.dumps({'status': 'success', 'country': '中国', 'regionName': '广东省', 'city': '深圳市'}).encode()
        else:
            Mock.last_user_agent = self.headers.get('User-Agent', '')
            body = json.dumps({'object': 'list', 'data': [{'id': 'fixture-chat', 'object': 'model'}]}).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        Mock.last_user_agent = self.headers.get('User-Agent', '')
        raw = self.rfile.read(int(self.headers.get('Content-Length', '0')))
        if self.path.endswith('/images/edits'):
            message = BytesParser(policy=email_policy).parsebytes(('Content-Type: ' + self.headers['Content-Type'] + '\r\nMIME-Version: 1.0\r\n\r\n').encode() + raw)
            request = {}
            for part in message.iter_parts():
                name = part.get_param('name', header='content-disposition')
                if name not in ('image[]', 'image', 'mask'):
                    request[name] = part.get_payload(decode=True).decode()
            request['n'] = int(request.get('n', 1))
        else:
            request = json.loads(raw)
        response_image = any(tool.get('type') == 'image_generation' for tool in request.get('tools', []))
        if response_image or self.path.endswith(('/images/generations', '/images/edits')) or ':generateContent' in self.path:
            Mock.last_image_request = {'path': self.path, 'body': request}
            # Valid deterministic PNG; no external image provider is contacted.
            def chunk(kind, value):
                return struct.pack('>I', len(value)) + kind + value + struct.pack('>I', zlib.crc32(kind + value) & 0xffffffff)
            side = 64 if response_image or self.path.endswith(('/images/generations', '/images/edits')) else 1024
            png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', side, side, 8, 2, 0, 0, 0))
            png += chunk(b'IDAT', zlib.compress((b'\0' + b'\x26\xa6\x69' * side) * side)) + chunk(b'IEND', b'')
            image = base64.b64encode(png).decode('ascii')
            if response_image:
                value = {'id': 'resp_image_' + uuid.uuid4().hex, 'status': 'completed', 'output': [{'type': 'image_generation_call', 'status': 'completed', 'result': image}], 'usage': {'input_tokens': 40, 'output_tokens': 1000}}
            elif self.path.endswith(('/images/generations', '/images/edits')):
                if request.get('model') == 'fixture-url-only-image':
                    value = {'created': int(time.time()), 'data': [{'url': 'https://cdn.example.invalid/out.png?token=mock-secret-url-token'}]}
                else:
                    value = {'created': int(time.time()), 'data': [{'b64_json': image} for _ in range(request.get('n', 1))], 'usage': {'input_tokens': 10, 'output_tokens': 1000}}
            else:
                value = {'candidates': [{'content': {'role': 'model', 'parts': [{'text': '本地生图验证成功。'}, {'inlineData': {'mimeType': 'image/png', 'data': image}, 'thoughtSignature': 'local-image-conversation-signature'}]}, 'finishReason': 'STOP'}], 'usageMetadata': {'promptTokenCount': 10, 'candidatesTokenCount': 1000}}
            body = json.dumps(value).encode()
            self.send_response(200)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        response_id = f'chatcmpl_{uuid.uuid4().hex}'
        model = request.get('model')
        usage = {'prompt_tokens': 10, 'completion_tokens': 5, 'total_tokens': 15}
        if not request.get('stream'):
            body = json.dumps({'id': response_id, 'object': 'chat.completion', 'model': model, 'created': int(time.time()), 'choices': [{'index': 0, 'message': {'role': 'assistant', 'content': '本地上游验证成功。'}, 'finish_reason': 'stop'}], 'usage': usage}).encode()
            self.send_response(200)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.send_header('Connection', 'close')
        self.end_headers()
        try:
            texts = ['可取消流开始'] + ['继续'] * 49 if model == 'fixture-slow' else ['本地', '上游', '验证成功。']
            for text in texts:
                event = {'id': response_id, 'object': 'chat.completion.chunk', 'model': model, 'choices': [{'index': 0, 'delta': {'content': text}, 'finish_reason': None}]}
                self.wfile.write(('data: ' + json.dumps(event, ensure_ascii=False) + '\n\n').encode())
                self.wfile.flush()
                time.sleep(0.2 if model == 'fixture-slow' else 0.08)
            final = {'id': response_id, 'object': 'chat.completion.chunk', 'model': model, 'choices': [{'index': 0, 'delta': {}, 'finish_reason': 'stop'}]}
            self.wfile.write(('data: ' + json.dumps(final) + '\n\n').encode())
            self.wfile.write(('data: ' + json.dumps({'id': response_id, 'object': 'chat.completion.chunk', 'choices': [], 'usage': usage}) + '\n\ndata: [DONE]\n\n').encode())
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            pass


class Client:
    def __init__(self, base):
        self.base = base
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
        self.csrf = None

    def call(self, method, path, body=None, expected=200, bearer=None):
        headers = {'Content-Type': 'application/json'}
        if self.csrf:
            headers['X-CSRF-Token'] = self.csrf
        if bearer:
            headers['Authorization'] = f'Bearer {bearer}'
        request = urllib.request.Request(self.base + path, data=json.dumps(body).encode() if body is not None else None, headers=headers, method=method)
        try:
            response = self.opener.open(request, timeout=15)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            content = response.read()
            assert response.status == expected, f'{method} {path}: status {response.status}, expected {expected}'
            return json.loads(content)


def main():
    mode = sys.argv[1]
    assert mode in ('integration', 'e2e', 'container')
    parsed = urllib.parse.urlsplit(os.environ['TEST_DATABASE_URL'])
    assert parsed.scheme in ('postgres', 'postgresql')
    assert parsed.hostname in ('localhost', '127.0.0.1', '::1', 'postgres')
    assert urllib.parse.unquote(parsed.path[1:]).startswith('center_ai_test')
    assert not parsed.query and not parsed.fragment
    if mode == 'e2e' and not sys.argv[2:]:
        # Release the application, database and browser between files on the
        # 2 GB host. Each file must pass with its own real application fixtures.
        files = sorted((ROOT / 'tests/e2e').glob('*.spec.js'))
        assert files, 'No browser acceptance files found.'
        failures = []
        for spec in files:
            name = spec.name.removesuffix('.spec.js')
            report_env = {**os.environ, 'PLAYWRIGHT_HTML_OUTPUT_DIR': str(ROOT / 'artifacts/playwright-report' / name)}
            command = [sys.executable, str(Path(__file__).resolve()), 'e2e', str(spec), '--output', str(ROOT / 'artifacts/browser-results' / name)]
            print(f'Browser acceptance file: {spec.name}', flush=True)
            result = subprocess.run(command, cwd=ROOT, env=report_env)
            if result.returncode:
                failures.append(spec.name)
        if failures:
            print('Failed browser files: ' + ', '.join(failures), file=sys.stderr)
            raise subprocess.CalledProcessError(1, [sys.executable, str(Path(__file__).resolve()), 'e2e'])
        print('All browser acceptance files passed with isolated applications and databases.')
        return
    database = f'center_ai_test_{mode}_{uuid.uuid4().hex[:16]}'
    pg_env = os.environ.copy()
    pg_env.update(PGHOST=parsed.hostname, PGPORT=str(parsed.port or 5432), PGUSER=urllib.parse.unquote(parsed.username or ''), PGPASSWORD=urllib.parse.unquote(parsed.password or ''), PGCONNECT_TIMEOUT='5')

    def sql(query, db=None):
        result = subprocess.run(['psql', '-X', '--no-password', '-v', 'ON_ERROR_STOP=1', '-d', db or parsed.path[1:], '-At'], input=query, env=pg_env, check=True, text=True, capture_output=True)
        return result.stdout.strip()

    sql(f'CREATE DATABASE {database}')
    port = free_port()
    base = f'http://127.0.0.1:{port}'
    backup_directory = tempfile.TemporaryDirectory(prefix='center-ai-backup-')
    password = secrets.token_urlsafe(24)
    env = os.environ.copy()
    env.update(DATABASE_URL=urllib.parse.urlunsplit(parsed._replace(path='/' + database)), APP_BIND=f'127.0.0.1:{port}', APP_PUBLIC_ORIGIN=base, APP_ADMIN_EMAIL='admin@example.test', APP_ADMIN_PASSWORD=password, APP_MASTER_KEY=secrets.token_hex(32), APP_ALLOW_PRIVATE_UPSTREAMS='true', APP_BACKUP_DIR=backup_directory.name, APP_SHUTDOWN_GRACE_SECONDS='2')
    if mode == 'integration':
        del env['APP_ADMIN_EMAIL']
    mock = ThreadingHTTPServer(('127.0.0.1', 0), Mock)
    thread = threading.Thread(target=mock.serve_forever, daemon=True)
    thread.start()
    mock_url = f'http://127.0.0.1:{mock.server_address[1]}'
    if mode != 'container':
        env['APP_IP_GEO_URL'] = mock_url + '/geo/{ip}'
        env['APP_CLIENT_VERSION_BASE_URL'] = mock_url + '/client-versions'
    (ROOT / 'artifacts').mkdir(exist_ok=True)
    log = (ROOT / 'artifacts' / f'{mode}-server.log').open('w')
    process = None
    container_name = f'center-ai-test-{uuid.uuid4().hex[:12]}'
    container_env_file = Path(backup_directory.name) / 'container.env'
    app_role = None

    def start():
        if mode == 'container':
            uid = int(subprocess.check_output(['docker','run','--rm','--entrypoint','id','center-ai:local','-u'], text=True).strip())
            assert uid != 0, 'Application container must run as a non-root user.'
            os.chown(backup_directory.name, uid, uid)
            values = {key:value for key,value in env.items() if key.startswith('APP_') or key == 'DATABASE_URL'}
            values.pop('APP_BACKUP_CONTAINER',None)
            values['APP_BACKUP_DIR']='/app/backups'
            container_env_file.touch(mode=0o600,exist_ok=True)
            container_env_file.write_text(''.join(f'{key}={value}\n' for key,value in values.items()))
            command=['docker','run','--rm','--network','host','--name',container_name,'--env-file',str(container_env_file),'--mount',f'type=bind,src={backup_directory.name},dst=/app/backups','--health-cmd',f'curl --fail --silent {base}/readyz','center-ai:local']
        else:
            command=[str(ROOT / 'target/debug/center-ai')]
        # Keep large temporary password/image buffers reclaimable on the 2 GB
        # host. This tunes the glibc allocator in the local fixture process only;
        # password parameters, application limits and browser settings stay intact.
        process_env = env if mode == 'container' else {
            **env, 'MALLOC_ARENA_MAX': '2', 'MALLOC_MMAP_THRESHOLD_': '131072',
        }
        process = subprocess.Popen(command, cwd=ROOT, env=process_env, stdout=log, stderr=log)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for _ in range(150):
            if process.poll() is not None:
                raise RuntimeError(f'application exited; see artifacts/{mode}-server.log')
            try:
                with opener.open(base + '/readyz', timeout=1) as response:
                    if response.status == 200:
                        return process
            except (OSError, urllib.error.URLError):
                time.sleep(0.1)
        process.terminate()
        raise RuntimeError('application startup timed out')

    def stop(process):
        if mode == 'container':
            subprocess.run(['docker','stop','--time','10',container_name], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
        if process and process.poll() is None:
            process.send_signal(signal.SIGTERM)
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)

    try:
        if mode == 'container':
            app_role = f'center_ai_test_role_{uuid.uuid4().hex[:12]}'
            app_password = secrets.token_hex(24)
            sql(f"CREATE ROLE {app_role} LOGIN PASSWORD '{app_password}' NOSUPERUSER NOCREATEDB NOCREATEROLE")
            sql(f'GRANT CONNECT ON DATABASE {database} TO {app_role}; ALTER SCHEMA public OWNER TO {app_role}', database)
            authority = f'{app_role}:{app_password}@{parsed.netloc.rsplit("@", 1)[-1]}'
            env['DATABASE_URL'] = urllib.parse.urlunsplit(parsed._replace(netloc=authority, path='/' + database))
            assert sql(f"SELECT rolsuper OR rolcreatedb OR rolcreaterole FROM pg_roles WHERE rolname='{app_role}'") == 'f'
        process = start()
        if mode == 'e2e':
            browser_env = env.copy()
            browser_env.update(APP_TEST_URL=base, APP_TEST_ADMIN_EMAIL='admin@example.test', APP_TEST_ADMIN_PASSWORD=password, MOCK_UPSTREAM_URL=mock_url)
            command = ['node', str(ROOT / 'node_modules/@playwright/test/cli.js'), 'test']
            subprocess.run([*command, *sys.argv[2:]], cwd=ROOT, env=browser_env, check=True)
            print('Browser acceptance passed against an isolated real application.')
            return
        client = Client(base)
        client.call('GET', '/api/auth/me', expected=401)
        login = client.call('POST', '/api/auth/login', {'email': env.get('APP_ADMIN_EMAIL', 'admin@center-ai.com'), 'password': password})
        client.csrf = login['csrf_token']
        admin = login['user']['id']
        assert client.call('GET', '/api/settings')['site']['name'] == 'CenterAI'
        adjustment = {'user_id': admin, 'operation_id': str(uuid.uuid4()), 'amount_micros': 1_000_000, 'note': 'Integration fixture'}
        client.call('POST', '/api/wallet/adjust', adjustment)
        channel = client.call('POST', '/api/channels', {'name': 'Fixture upstream', 'protocol': 'openai', 'base_url': mock_url, 'keys': ['fixture-upstream-token-only'], 'config': {'available_models': ['fixture-chat']}})['item']
        client.call('POST', '/api/models', {'name': 'public-chat', 'prices': {'input': 1_000_000, 'output': 2_000_000, 'cache_read': 0, 'cache_write': 0}, 'capabilities': ['stream'], 'routes': [[{'channel_id': channel['id'], 'weight': 100, 'upstream_model': 'fixture-chat'}]]})
        created_key = client.call('POST', '/api/keys', {'name': 'Integration client'})
        token = created_key['token']
        result = client.call('POST', '/v1/chat/completions', {'model': 'public-chat', 'messages': [{'role': 'user', 'content': 'hello'}], 'max_tokens': 32}, bearer=token)
        assert result['model'] == 'public-chat'
        assert result['choices'][0]['message']['content'] == '本地上游验证成功。'
        wallet = client.call('GET', '/api/wallet')
        assert wallet['wallet']['balance_micros'] == 999_980
        assert wallet['wallet']['reserved_micros'] == 0
        stats = client.call('GET', '/api/stats')
        assert stats['summary']['requests'] == 1
        run = client.call('POST', '/api/jobs/daily_stats/run', {})
        assert run['item']['status'] == 'succeeded'
        backup = client.call('POST', '/api/jobs/backup/run', {})
        assert backup['item']['status'] == 'succeeded', 'Backup job failed; check matching pg_dump or APP_BACKUP_CONTAINER.'
        dumps = list(Path(backup_directory.name).glob('*.dump'))
        assert len(dumps) == 1 and dumps[0].stat().st_size > 0
        assert dumps[0].stat().st_mode & 0o777 == 0o600
        restored = f'center_ai_test_restore_{uuid.uuid4().hex[:16]}'
        sql(f'CREATE DATABASE {restored}')
        try:
            if env.get('APP_BACKUP_CONTAINER'):
                restore = ['docker', 'exec', '-i', env['APP_BACKUP_CONTAINER'], 'pg_restore', '--exit-on-error', '--no-owner', '-U', pg_env['PGUSER'], '-d', restored]
            else:
                restore = ['pg_restore', '--exit-on-error', '--no-owner', '--no-password', '-d', restored]
            with dumps[0].open('rb') as dump:
                subprocess.run(restore, stdin=dump, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=pg_env, check=True)
            assert sql('SELECT count(*) FROM ledger', restored) == '2'
            assert sql("SELECT balance_micros FROM users WHERE role='admin'", restored) == '999980'
        finally:
            sql(f'DROP DATABASE {restored} WITH (FORCE)')
        if mode == 'container':
            with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(base + '/') as response:
                assert b'boot.js' in response.read()
        # Simulate an admitted request interrupted before any upstream send.
        pending = str(uuid.uuid4())
        sql(f"INSERT INTO requests(id,user_id,model,protocol,status,request_hash,reserved_micros,metadata) VALUES('{pending}','{admin}','public-chat','chat','reserved','crash-fixture',100,'{{\"sent_to_upstream\":false}}'); UPDATE users SET reserved_micros=100 WHERE id='{admin}'", database)
        if mode == 'integration':
            # A peer that stalls in the middle of its request headers must not
            # keep a stopped server alive: the drain is bounded by the grace period.
            with socket.create_connection(('127.0.0.1', port), timeout=5) as idle:
                idle.sendall(b'GET /readyz HTTP/1.1\r\nHost: stalled.test\r\n')
                time.sleep(0.3)
                process.send_signal(signal.SIGTERM)
                started = time.monotonic()
                try:
                    code = process.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    raise AssertionError('SIGTERM with a stalled open connection did not stop the server within the grace period')
                assert code == 0, f'graceful shutdown exited with {code}'
                assert time.monotonic() - started >= 1.5, 'the stalled connection did not hold the drain open until the grace period'
                idle.settimeout(2)
                assert idle.recv(1) == b'', 'the stalled connection must be closed by the server'
        stop(process)
        process = start()
        assert sql(f"SELECT status FROM requests WHERE id='{pending}'", database) == 'failed'
        assert sql(f"SELECT reserved_micros FROM users WHERE id='{admin}'", database) == '0'
        # PostgreSQL sessions and the original API key remain valid after restart.
        assert client.call('GET', '/api/wallet')['wallet']['balance_micros'] == 999_980
        assert client.call('GET', '/api/channels')['total'] == 1
        assert client.call('GET', '/v1/models', bearer=token)['data'][0]['id'] == 'public-chat'
        assert sql('SELECT count(*) FROM ledger', database) == '3'
        assert sql('SELECT count(*) FROM _sqlx_migrations WHERE success', database) == str(len(list((ROOT / 'migrations').glob('*.sql'))))
        print('Real process integration passed: empty DB migrations, admin/API configuration, relay, exact billing, daily aggregation, backup/restore, bounded shutdown with a stalled connection, crash reservation recovery and restart persistence.')
    finally:
        stop(process)
        mock.shutdown()
        mock.server_close()
        log.close()
        sql(f'DROP DATABASE {database} WITH (FORCE)')
        if app_role:
            sql(f'DROP ROLE {app_role}')
        backup_directory.cleanup()


if __name__ == '__main__':
    try:
        main()
    except subprocess.CalledProcessError as error:
        # Do not print subprocess environments or database connection strings.
        print(f'Validation command failed (exit {error.returncode}).', file=sys.stderr)
        sys.exit(error.returncode or 1)

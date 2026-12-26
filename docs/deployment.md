# 部署与备份恢复

CenterAI 为单实例设计（资金锁、会话黏性与启动恢复均基于单实例 + PostgreSQL）。

## Docker Compose 部署

`Dockerfile` 基于 Rust stable + Debian Bookworm 编译，运行阶段使用非 root `postgres` 用户并内置与 PostgreSQL 18 匹配的 `pg_dump` / `pg_restore`。生产编排（`compose.yaml`）中数据库不暴露宿主机端口，应用默认仅监听 `127.0.0.1:18080`。

1. 创建权限 `600` 的 `.env.production`（已由 `.gitignore` 忽略）：

```dotenv
POSTGRES_PASSWORD=replace_with_random_db_owner_password
APP_DB_PASSWORD=replace_with_random_app_db_password
APP_DATABASE_URL=postgresql://center_ai_app:replace_with_random_app_db_password@postgres:5432/center_ai
APP_MASTER_KEY=replace_with_64_random_hex_characters
APP_ADMIN_EMAIL=admin@center-ai.com
APP_ADMIN_PASSWORD=replace_with_at_least_12_random_characters
APP_PUBLIC_ORIGIN=https://your-relay.example.com
APP_PORT=18080
```

> 密码含特殊字符时在 URL 中需百分号编码；可运行 `python3 -c 'import secrets; print(secrets.token_hex(32))'` 生成 `APP_MASTER_KEY`。**主密钥必须与数据库备份分开安全保管，丢失后无法解密已有上游密钥。**

2. 启动服务并检查就绪状态：

```bash
chmod 600 .env.production
docker compose --env-file .env.production up -d --build
curl http://127.0.0.1:18080/readyz
```

初始化脚本（`infra/postgres/002-app-role.sh`）会自动创建非超级用户 `center_ai_app`（无 `SUPERUSER` / `CREATEDB` / `CREATEROLE`），应用首次启动自动执行数据库迁移并初始化管理员。

## 常用环境变量

| 变量 | 必填 | 默认值 / 说明 |
| --- | --- | --- |
| `DATABASE_URL`（Compose 中为 `APP_DATABASE_URL`） | 是 | PostgreSQL 连接串 |
| `APP_MASTER_KEY` | 是 | 64 位十六进制（32 字节）AES-256-GCM 主密钥 |
| `APP_ADMIN_EMAIL` / `APP_ADMIN_PASSWORD` | 首次启动 | 初始管理员账号（默认 `admin@center-ai.com`，密码至少 12 位） |
| `APP_PUBLIC_ORIGIN` | 生产推荐 | 对外 HTTPS 源地址，用于 CSRF、Origin 校验与 Secure Cookie |
| `APP_ALLOWED_ORIGINS` | 否 | 逗号分隔的额外受信任源地址（多域名或隧道场景） |
| `APP_BIND` / `APP_PORT` | 否 | 进程监听地址（默认 `127.0.0.1:8080`；Compose 宿主机端口默认 `18080`） |
| `APP_ALLOW_PRIVATE_UPSTREAMS` | 否 | 默认 `false`；仅在需要访问内网/本机自建上游时设为 `true` |
| `APP_SHUTDOWN_GRACE_SECONDS` | 否 | 优雅停机排空时长，默认 `30`（范围 `1–600`） |
| `APP_IP_GEO_URL` | 否 | 自定义 IP 归属地查询模板（需含 `{ip}`，默认使用公开源） |
| `APP_CLIENT_VERSION_BASE_URL` | 否 | 可信的上游客户端发布版本元数据镜像地址 |

## 反向代理与网络配置

前置 HTTPS 反向代理（Nginx / Caddy / Cloudflare Tunnel 等）终止 TLS，务必关闭 SSE 缓冲、放宽读超时，并透传 `Host`、`Origin` 与真实客户端 IP 头。Nginx 参考配置：

```nginx
location / {
    proxy_pass http://127.0.0.1:18080;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 600s;
    client_max_body_size 25m;
}
```

> 应用默认禁止访问私网/回环上游且不跟随重定向，请求不继承系统 `HTTP_PROXY`。

## 升级与优雅停机

```bash
# 先执行备份，再停止并重建应用容器（保留 postgres 数据卷）
docker compose --env-file .env.production stop app
docker compose --env-file .env.production up -d --build app
```

应用收到 `SIGINT` / `SIGTERM` 后停止接收新连接，最多等待 `APP_SHUTDOWN_GRACE_SECONDS` 秒排空在途请求后退出，未完成请求由下次启动自动恢复结算。切勿随意执行 `docker compose down --volumes`。

## 备份与恢复

- **备份**：在控制台「定时任务 → 数据库备份」运行，或调用 `POST /api/jobs/backup/run`；备份文件以 `pg_dump -Fc`（权限 `600`）写入 `APP_BACKUP_DIR`（容器卷 `app_backups`）。主密钥不会写入备份文件。
- **恢复（建议先恢复到新库校验）**：

```bash
docker compose --env-file .env.production exec -T postgres \
  createdb -U center_ai_owner -O center_ai_app center_ai_restore
cat /path/to/relay.dump | docker compose --env-file .env.production exec -T postgres \
  pg_restore --exit-on-error --no-owner --role=center_ai_app -U center_ai_owner -d center_ai_restore
```

本地容器验收可运行 `docker build -t center-ai:local . && ./scripts/test-container.sh`（使用独立临时容器与数据库，完成后自动清理）。

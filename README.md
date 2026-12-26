# CenterAI

轻量、单实例、高精度计费的 **Rust + Axum + PostgreSQL** 多协议大模型 API 网关与管理控制台。无 Redis/消息队列依赖，内置零构建原生前端，开箱即用。

## 核心特性

- **多协议统一接入**：支持 OpenAI（Chat Completions / Responses / Images 生成与编辑）、Anthropic Messages 与 Gemini 原生接口（`/v1beta/models*`），覆盖流式 SSE、工具调用、思考过程与多轮改图；跨协议能力按[兼容矩阵](docs/protocols.md)显式适配。
- **渠道治理与分层路由**：多上游密钥轮询（AES-256-GCM 加密）、独立 HTTP/SOCKS5 出站代理、时段调度、限额保护与上游客户端 UA 覆盖；支持多优先级分层路由、按权重/成本/延迟分流、SSE 定时保活、未送达自动故障切换、定时同步上游模型并自动剔除已下线路由，以及手动下线模型。
- **事务级定点计费**：采用美元微单位整数运算（`1 USD = 1,000,000 micros`），用户售价（标价 × 分组倍率）与渠道成本独立核算；内置参考价格表、额度预留/幂等结算、缺用量待核查队列、兑换码、批量充值与崩溃恢复。
- **零构建多端控制台与安全防护**：原生前端零构建，支持中/英双语切换、多主题外观及移动端侧滑抽屉适配；管理员日志支持「对话视图」（自动拼接 SSE，展示用户消息、思考过程、回复与工具调用）与「原始 JSON」切换，支持客户端标识、来源 IP 与归属地记录；提供提示词防护、错误文案改写与不可绕过的凭据脱敏，普通用户数据严格隔离。

## 快速开始

### Docker Compose 部署（推荐）

准备权限为 `600` 的 `.env.production`（已被 `.gitignore` 忽略）：

```dotenv
POSTGRES_PASSWORD=replace_with_random_db_owner_password
APP_DB_PASSWORD=replace_with_random_app_db_password
APP_DATABASE_URL=postgresql://center_ai_app:replace_with_random_app_db_password@postgres:5432/center_ai
APP_MASTER_KEY=replace_with_64_hex_chars
APP_ADMIN_EMAIL=admin@center-ai.com
APP_ADMIN_PASSWORD=replace_with_at_least_12_chars_password
APP_PUBLIC_ORIGIN=https://your-relay.example.com
APP_PORT=18080
```

> 可运行 `python3 -c 'import secrets; print(secrets.token_hex(32))'` 生成 `APP_MASTER_KEY`。请将主密钥与数据库备份分开安全保管，丢失后无法解密已有上游密钥。

启动并检查就绪状态：

```bash
chmod 600 .env.production
docker compose --env-file .env.production up -d --build
curl http://127.0.0.1:18080/readyz
```

生产环境请通过 HTTPS 反向代理转发至 `127.0.0.1:18080` 并关闭 SSE 响应缓冲，详见[部署与备份恢复](docs/deployment.md)。

### 本地源码运行

依赖：Rust stable（edition 2024）、Docker Compose（PostgreSQL 18）、Node.js 22+、Python 3.11+。

```bash
cp .env.example .env.local && chmod 600 .env.local
# 编辑 .env.local 替换数据库占位密码后执行：
python3 scripts/init-dev-env.py
./scripts/dev-db.sh
./scripts/with-dev-env.sh cargo run --locked
```

启动后访问 `http://127.0.0.1:8080`，使用 `.env.local` 中的管理员邮箱与密码登录。

## 公开 API 入口

| 接口 | 协议 / 用途 | 认证方式 |
| --- | --- | --- |
| `GET /v1/models` | OpenAI 模型列表 | `Authorization: Bearer <KEY>` |
| `POST /v1/chat/completions` | OpenAI Chat Completions（JSON / SSE） | `Authorization: Bearer <KEY>` |
| `POST /v1/responses` | OpenAI Responses（JSON / SSE / 生图工具） | `Authorization: Bearer <KEY>` |
| `POST /v1/images/generations` / `edits` | OpenAI 原生文生图 / 改图 | `Authorization: Bearer <KEY>` |
| `POST /v1/messages` | Anthropic Messages（JSON / SSE） | `x-api-key: <KEY>` 或 Bearer |
| `GET /v1beta/models` | Gemini 原生模型目录 | `x-goog-api-key: <KEY>` |
| `POST /v1beta/models/{model}:generateContent` | Gemini 生成（`:streamGenerateContent?alt=sse` 为流式） | `x-goog-api-key: <KEY>` |
| `GET /healthz` / `GET /readyz` | 存活与数据库就绪探测 | 免认证 |

## 目录结构

```text
├── src/               # Rust 后端（gateway、api、billing、auth、crypto、jobs、geo）
├── migrations/        # SQLx 版本化数据库迁移
├── index.html         # 零构建原生前端入口（含 i18n.js、app.js、boot.js、api.js、data.js、style.css）
├── infra/postgres/    # PostgreSQL 初始化脚本（非超级用户角色与测试库）
├── scripts/           # 开发环境、验收、契约校验与价格表更新脚本
├── tests/             # Rust 集成测试、前端 VM 测试与 Playwright E2E 测试
├── docs/              # 部署、接入、架构、协议矩阵、开发指南与 OpenAPI 契约
├── Dockerfile         # 多阶段构建镜像（内置匹配版本的 pg_dump / pg_restore）
└── compose.yaml       # 生产单实例 Docker Compose 编排（开发库见 compose.dev.yaml）
```

## 测试与校验

```bash
./scripts/verify.sh --core   # 格式、Clippy、Rust 单元/集成测试、前端测试、OpenAPI 契约
./scripts/verify.sh          # 额外包含真实进程集成与 Playwright 浏览器 E2E
```

## 文档

- [部署与备份恢复](docs/deployment.md) — Docker Compose、最小权限数据库角色、环境变量、反代与 `pg_dump` 备份恢复
- [客户端接入指南](docs/client-api.md) — OpenAI、Anthropic、Gemini、文生图/改图与客户端配置示例
- [架构与核心策略](docs/architecture.md) — 模块划分、数据模型、路由/重试、计费与安全边界
- [协议兼容矩阵](docs/protocols.md) — 原生透传、跨协议转换与流式/图片边界
- [本地开发与测试](docs/development.md) — 环境搭建、代理/日志配置与测试命令
- [OpenAPI 3.1 契约](docs/openapi.yaml) — 完整 HTTP 接口定义

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。

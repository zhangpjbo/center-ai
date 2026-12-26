# 本地开发与测试指南

## 环境准备

需要：Rust stable（edition 2024，含 `rustfmt`、`clippy`）、Docker Compose、Node.js 22+、Python 3.11+、PostgreSQL 客户端（`psql`）。

```bash
cp .env.example .env.local
chmod 600 .env.local
# 编辑 .env.local：替换 POSTGRES_PASSWORD 与 DATABASE_URL / TEST_DATABASE_URL 中的占位密码

python3 scripts/init-dev-env.py   # 自动生成缺失的应用密钥，保留已有值
./scripts/dev-db.sh               # 启动本地 PostgreSQL 18（监听 127.0.0.1:15432）
./scripts/check-env.sh            # 验证工具链与数据库连接
./scripts/with-dev-env.sh cargo run --locked
```

可选后台运行（tmux 会话，日志输出至 `artifacts/dev-server.log`）：

```bash
./scripts/dev-app.sh start    # 启动（需先 cargo build --locked）
./scripts/dev-app.sh status   # 查看状态
./scripts/dev-app.sh stop     # 优雅停止
```

## 常用测试与校验

测试会自动创建并清理 `center_ai_test_*` 隔离数据库与本地协议模拟上游，不会影响开发库或调用真实付费 API。

```bash
# 安装前端 / E2E / 契约校验依赖（首次）
npm ci
npx playwright install --with-deps chromium
python3 -m pip install --target .tools/python-checks -r scripts/requirements-checks.txt

# 核心校验（fmt、clippy、Rust 测试、JS 语法、前端 VM、OpenAPI 契约、价格表自测）
./scripts/verify.sh --core

# 完整验收（额外包含真实进程集成、备份恢复与全部 Playwright E2E）
./scripts/verify.sh

# 专项运行示例
./scripts/with-dev-env.sh env CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked --test resources
node tests/frontend.cjs
./scripts/test-e2e.sh tests/e2e/configuration.spec.js
python3 scripts/check-contract.py
```

> 低内存环境（约 2 GB RAM）建议保持 `CARGO_BUILD_JOBS=1`、`RUST_TEST_THREADS=1` 与单 Playwright worker，可参考 `.cargo/config.example.toml` 配置本地 `.cargo/config.toml`。

## 可选网络与维护配置

- **上游代理**：渠道流量按渠道自身绑定的「出站代理」发送，不自动继承 shell 的 `HTTP_PROXY`。工具链（Cargo / curl）如需代理，可在 `.env.local` 或 `.cargo/config.toml` 配置（均已被 `.gitignore` 忽略）。
- **上游客户端版本**：渠道/模型/调试台支持预设客户端与「获取并使用最新版」（读取官方发布源，支持通过 `APP_CLIENT_VERSION_BASE_URL` 配置镜像）；转发请求时不联网查询版本。
- **调用日志与 IP 归属地**：「设置 → 日志与隐私」可分别控制客户端记录、来源 IP、联网归属地查询（默认 `ip-api.com` / `ipwho.is`，可用 `APP_IP_GEO_URL` 覆盖，异步缓存不阻塞转发）与脱敏正文留存。
- **内置价格表更新**：参考 `scripts/update-price-catalog.py` 头部说明重新生成 `src/api/model_prices.json`。

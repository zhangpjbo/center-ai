# 架构与核心策略

## 模块划分

CenterAI 采用单实例模块化单体架构（Rust + Axum + Tokio + PostgreSQL/SQLx），无需 Redis 或外部队列：

- `src/auth.rs` / `src/crypto.rs`：Argon2id 密码哈希、PostgreSQL 会话（HttpOnly Cookie）、会话派生 CSRF 与 Origin 校验；AES-256-GCM 加密上游/代理/用户密钥，主密钥来自 `APP_MASTER_KEY`。
- `src/api/`：管理与用户 REST 接口（用户、API Key、渠道、模型、路由、定价分组、代理、钱包、兑换码、规则、待核查结算、日志、统计、导出与内置价格表）。
- `src/gateway/`：统一请求流水线（鉴权 → 权限与防护检查 → 额度预留 → 分层路由 → 协议适配与 SSE 转发 → 幂等结算与脱敏日志），以及文生图、参考图编辑与多轮图片对话支持。
- `src/billing.rs`：美元微单位（`1 USD = 1,000,000 micros`）`i128` 计费、预留、结算、退款与账本。
- `src/jobs.rs` / `src/geo.rs` / `src/upstream_clients.rs`：后台定时任务（探活、时间表、上游模型同步与自动剔除、每日汇总、日志清理、站内提醒、`pg_dump` 备份）、IP 归属地异步缓存查询，以及上游客户端版本与 UA 预设管理。
- 根目录静态文件（`index.html`、`i18n.js`、`app.js`、`boot.js`、`api.js`、`data.js`、`style.css`）：零构建原生前端控制台，内置中/英双语切换、多主题样式与移动端侧滑抽屉适配。

## 数据模型与计费规则

- **资金安全**：`users.balance_micros` 与 `reserved_micros`、`api_keys` 额度均在数据库事务中按固定锁顺序（用户行 → 密钥行）更新，防止并发超额或死锁；`ledger` 对 `request_id` 与 `operation_id` 施加唯一约束保证幂等。
- **价格与成本**：用户售价 = 公开模型标价 × 模型定价分组倍率；渠道成本 = 公开模型标价 × 渠道成本倍率。每次请求准入时保存价格快照，后续改价不影响在途及历史账单。
- **路由唯一数据源**：`models.routes` 按优先级分层记录 `{ channel_id, upstream_model, weight }`；渠道 `available_models` 为上游发现缓存，支持一键批量上线（`/onboard`）、手动下线（`/offboard`）及定时同步自动剔除（上游失败或返回空列表时自动跳过，无剩余路由的公开模型默认自动停用并保留配置）。

## 路由、重试与结算边界

- **分层路由与故障切换**：同层按权重/成本/延迟选路，权重为 `0` 跳过。默认 `failover=undelivered`：在尚未向客户端输出任何内容前，遇到连接失败、超时、5xx 或 401/403/429 可在 `max_attempts` 上限内切换密钥/渠道；`failover=safe` 仅在连接前失败与明确 401/403/429 拒绝时重试；图片请求始终仅走安全重试。一旦开始输出响应体或 SSE 事件，不再透明重试。
- **超时与流式保活**：首字超时（`ttfb_seconds`）与空闲超时（`idle_seconds`，由流式空闲保护 `stream_guard` 控制）仅作用于流式请求；总超时（`total_seconds`）作用于全部请求。渠道超时配置优先于全局设置。SSE 静默等待期间每 15 秒向客户端发送 `: keep-alive` 注释帧，降低反代与客户端误断连概率。
- **缺用量与崩溃恢复**：已发往上游但缺少最终 `usage` 时，默认 `missing_usage=delivered`（未向客户端送达内容则扣费 `0`，已部分送达按保守上界估算扣费；设为 `reservation` 则按预留全额估算），并统一标记为 `uncertain` 进入管理员待核查队列（`settlement_reviews`）；进程重启时自动恢复遗留的 `reserved` / `streaming` 请求。

## 权限与安全边界

| 资源 | 管理员 | 普通用户 | API Key |
| --- | --- | --- | --- |
| 用户、渠道/上游密钥、模型路由、代理、规则、任务、全局设置 | 读写 | 拒绝 | 拒绝 |
| 个人 API Key、钱包/账本、个人调用日志与统计 | 可管理 | 仅自己 | 拒绝 |
| `/v1/*` 与 `/v1beta/*` 模型目录与推理入口 | 调试台/Key | 调试台/Key | 有效 Key 且符合模型/IP/额度限制 |

- 浏览器 `/api/*` 永不接受 API Key 替代管理员身份；普通用户日志、统计与导出在服务端强制隔离，永不暴露渠道成本、尝试明细、上游原始错误与保存的正文。
- 上游地址默认禁止私网/回环与重定向，不继承进程 `HTTP_PROXY`；配置了出站代理的渠道在代理停用或故障时直接失败，不回退直连。
- 错误凭据脱敏独立于可配置错误文案，无法通过配置关闭。
- 日志来源 IP 与归属地查询仅在底层连接来自回环/内网反代时采信 `cf-connecting-ip` / `true-client-ip` / `x-real-ip` / `x-forwarded-for`，公网直连时忽略伪造头；API Key 的 IP 白名单（`allowed_ips`）始终校验真实 socket 对端地址。

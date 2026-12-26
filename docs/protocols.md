# 协议兼容矩阵与网关边界

本文说明 CenterAI 支持的客户端协议、同协议透传语义、跨协议转换边界、流式处理与图片请求约束。完整端点 Schema 见 [openapi.yaml](openapi.yaml)，客户端接入示例见 [client-api.md](client-api.md)。

## 公开入口与原生透传

| 入口 | 上游原生请求 | 原生透传保留语义 |
| --- | --- | --- |
| `POST /v1/chat/completions` | OpenAI 兼容 `POST /chat/completions`（渠道 Base URL 已含 `/v1` 时不重复拼接） | messages、多模态内容、函数工具、`tool_call_id`、`choices`/`finish_reason`、`usage` |
| `POST /v1/responses` | OpenAI `POST /responses` | 有类型的 `input`/`output` 项、`call_id`、自定义工具与推理项、response 状态、具名 SSE 事件 |
| `POST /v1/messages` | Anthropic `POST /v1/messages` | 顶层 `system`、content block、`tool_use`/`tool_result`、`stop_reason`、`thinking`/`signature`、三类输入用量 |
| `POST /v1beta/models/{model}:generateContent`（流式 `:streamGenerateContent?alt=sse`） | Gemini 同路径上游（替换为渠道映射模型名） | `contents`/`parts`、`functionCall`/`functionResponse`、`thoughtSignature`、`candidates` 与 `usageMetadata` |
| `POST /v1/images/generations`、`POST /v1/images/edits` | OpenAI 原生文生图 / multipart 改图 | Base64 图片输出、尺寸/质量/遮罩等原生参数 |
| `GET /v1/models`、`GET /v1beta/models`、`GET /v1beta/models/{model}` | 本站已启用且在当前 Key 模型范围内的公开模型目录 | 权限过滤、分页（Gemini）与本站配置上下文上限，不查询上游 |

- 控制台调试台（`POST /api/play`）支持 `chat`、`responses`、`messages`、`gemini`、`images`、`image_edits` 六类负载，执行与公开 API 相同的能力检查、路由、防护、预留与结算逻辑；管理字段在发往上游前移除。
- 网关根据目标渠道类型注入上游认证头（`Authorization`、`x-api-key` + `anthropic-version` 或 `x-goog-api-key`），绝不透传本站用户密钥或内部请求头。
- 发送前校验模型的 `stream`、`tools`、`vision`、`audio`、`reasoning`、`image_generation` 能力开关。同协议请求优先原样透传 JSON 与原生 SSE 事件，仅做模型名映射、鉴权、路由与用量旁路提取。

## 各协议关键语义

### OpenAI Chat Completions

- 非流式返回 `choices[].message`，流式输出 `chat.completion.chunk` 并以 `[DONE]` 结束；工具参数按 `tool_calls[].index` 增量累积，支持多工具交错输出。
- `finish_reason` 不等于流结束；开启 `stream_options.include_usage=true` 时，最终用量块位于 `[DONE]` 之前（`choices=[]`）。
- `prompt_tokens` 包含缓存读取 token，归一化四类非重叠计数时从中扣除缓存部分。

### OpenAI Responses

- 完整保留 `response.created` → `response.in_progress` → `output_item` / `content_part` / `output_text` / `function_call_arguments` → `response.completed`（或 `failed`/`incomplete`）生命周期与连续 `sequence_number`，严格区分输出项 `id` 与工具关联 `call_id`。
- 同协议透传自定义工具、opaque reasoning 项与 `include: ["reasoning.encrypted_content"]`，支持 `store=false` 无状态续接。
- `previous_response_id` 校验同用户、同 API Key、同公开模型所有权，并固定路由至原上游渠道与密钥；原密钥不可用时直接拒绝，不伪造跨密钥续接。
- 未实现的扩展能力明确拒绝：非空 `conversation`、`/v1/responses/compact`、后台异步响应（`background=true`）及查询/删除/取消端点、WebSocket 传输。

### Anthropic Messages

- 完整保留 `message_start` → `content_block_start/delta/stop` → `message_delta` → `message_stop` 具名 SSE 序列及穿插的 `ping`。
- `thinking_delta`、`signature_delta` 与 `redacted_thinking` 在同协议下原样透传；流中 `event: error` 即使发生在 HTTP 200 之后也会终止并记为失败。
- `message_delta.usage` 为累计值而非增量，需与 `message_start` 合并；`input_tokens` 不含缓存，总输入为 `input_tokens + cache_creation_input_tokens + cache_read_input_tokens`。

### Gemini

- 文本与工具调用位于 `candidates[].content.parts[]`，多轮推理所需的 `thoughtSignature` 与 `thought` 在同协议下原样保留。
- `promptTokenCount` 包含 `cachedContentTokenCount`；输出计费统计 `candidatesTokenCount + thoughtsTokenCount`，`toolUsePromptTokenCount` 计入额外非缓存输入。
- 允许 `finishReason` 之后再到达独立的最终 `usageMetadata` 帧，转换器会读取至正常 HTTP EOF 后再发送终止事件；`promptFeedback` 拦截或过滤失败不伪装为空文本。
- 流式仅支持 `alt=sse`；未实现的端点（如 `countTokens`、`embedContent`、文件/缓存资源管理、Live API、Vertex AI OAuth）返回 `501` 或显式错误。

## 跨协议转换边界

| 能力 | Chat ↔ Messages | Chat ↔ Gemini | Responses ↔ Chat |
| --- | --- | --- | --- |
| 文本与系统提示 | 互转顶层 `system` 与内容块 | 互转 `systemInstruction` 与 `contents.parts` | 分别映射 `input` 与 `output` message |
| 图片输入 | 兼容 URL / data URL ↔ `image` source | data URL ↔ `inlineData`（外部 URL 明确拒绝） | `input_image` ↔ `image_url`（不跨供应商转换文件 ID） |
| 函数工具 | `tool_calls` ↔ `tool_use`，保留调用 ID | `functionCall`/`functionResponse`，保留名称、ID 与 JSON 对象参数 | `function_call` ↔ `function_call_output`，区分 `id` 与 `call_id` |
| 流式输出 | 解析完每个增量立即转为目标 SSE | 每个文本增量立即输出 | 生成完整 Responses item/content 生命周期事件 |
| 工具参数分片 | 保留原始分片并在完成时校验 JSON | 仅在目标协议要求对象时缓存该工具参数，不缓存整条文本流 | 按工具索引/ID 追踪交错分片 |
| 思考签名、内置托管工具、状态续接 | 同协议原生透传；跨协议显式拒绝 | 同协议原生透传；跨协议显式拒绝 | 同协议原生透传；不可静默降级 |

不支持的跨协议能力在发往上游前返回 `unsupported_protocol_feature`；上游返回无法转换的结构时显式报错并终止，不静默丢弃工具调用、签名或用量。严格 JSON Schema、多 choices/candidates、音频/视频/文件与供应商专有托管工具需同协议透传。

## 流式转发、故障切换与结算边界

- **跨块解析与背压**：SSE/UTF-8/JSON 解析器处理任意分片边界、LF/CRLF、多行 `data` 与注释；生产任务通过有界队列推送给客户端，接受背压并受总超时约束。客户端断开会取消上游请求并立即回收所有并发许可。
- **超时与保活**：首字超时（默认 15s）与空闲超时（默认 60s，受 `stream_guard` 控制）仅对流式生效，总超时（默认 600s）覆盖全部请求；渠道级超时优先于全局配置。SSE 静默等待期间每 15 秒发送 `: keep-alive` 注释维持连接。
- **重试与模型降级**：默认 `failover=undelivered`，在尚未向客户端输出任何字节前，连接失败、超时、5xx 或 401/403/429 可在 `max_attempts` 范围内切换密钥/渠道；设为 `failover=safe` 则仅重试连接前失败与明确 401/403/429 拒绝。向客户端输出任意内容后禁止透明重试；一次模型降级仅发生在未发送或明确拒绝阶段（不适用于状态续接或强制渠道），并原子刷新实际模型价格快照。
- **用量与待核查结算**：请求按最终确认用量结算（Chat 取终块或带 `finish_reason` 的用量；Messages 取 `message_delta` 累计值；Responses 取 `completed`/`incomplete` 用量；Gemini 兼容尾部独立 `usageMetadata`）。已发往上游但缺少最终用量时，默认 `missing_usage=delivered`（未送达扣 `0`，部分送达按保守上界估算；`reservation` 模式按全额预留估算），统一标记为 `uncertain` 进入待核查队列。
- **错误脱敏与来源 IP**：HTTP 错误、HTTP 200 内错误对象与 SSE 错误事件统一经过错误改写与凭据脱敏，剥离上游密钥、认证头与 URL 凭据，且脱敏不可通过关闭文案改写绕过。日志 IP 在受信任的回环/内网反代场景采信标准转发头，公网直连忽略伪造头；API Key 白名单始终校验真实 socket 对端 IP。

## 图片生成、编辑与多轮对话

- **支持入口**：OpenAI 原生 `POST /v1/images/generations`、`POST /v1/images/edits`（multipart 或内嵌 data URL JSON）、`POST /v1/responses`（单个 `image_generation` 工具，非并行）；Gemini 原生 `generateContent`（`responseModalities` 含 `IMAGE`）。不支持仅返回 URL、流式图片事件、Interactions API 或跨供应商图片转换。
- **配置模式**：
  - **简单模式（`mode: "passthrough"`，默认）**：统一按张定价（可选独立 `edit_price_micros`，省略则与生成同价），允许调用方透传原生 `size`/`quality`/`imageConfig` 等扩展参数，默认支持参考图编辑与最多 4 轮改图。
  - **高级模式**：按显式规格表（尺寸/质量或分辨率/宽高比）定价，需单独开启 `editing` / `responses.tool_model` / `conversation.max_turns`（2–4）。
- **多轮与续接约束**：Responses 续改要求 `previous_response_id` 属于本平台同用户、同 API Key、同公开模型的成功图片响应，并固定原渠道/密钥及工具型号；Gemini 多轮须完整回传 `user`/`model` 历史及 `thoughtSignature`、`thought`、`inlineData`，不静默裁剪。
- **配额、体积与计费**：全局并发上限为 2 个图片解码名额（由后台解码持有至结束）；单请求体上限 24 MiB（上传限时 30s），最多 4 张参考图加 1 张 OpenAI 透明 PNG 遮罩（单图 ≤ 5 MiB、输入总计 ≤ 16 MiB）；响应上限 32 MiB、单输出图 ≤ 16 MiB、边长 ≤ 16384、像素 ≤ 20,971,520、解码内存上限 96 MiB，仅接受完整解码通过的 PNG/JPEG/WebP。按实际完整图片数 × 每张标价 × 分组倍率计费（伴随文本包含在图片价内），仅执行安全重试，图片内容不写入服务器日志或持久化图片库。

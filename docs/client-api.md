# 客户端接入与公开 API 指南

下文以 `https://your-relay.example.com` 作为站点根地址占位符，请替换为实际部署地址。所有推理接口使用在控制台「密钥」页面创建的本站用户 API Key（`sk-relay-…`）。模型名使用本站配置的公开名，模型目录会按当前密钥的模型范围过滤。

## 常见客户端配置（OpenAI / Anthropic / Gemini / CC Switch）

| 客户端协议 | Base URL | 认证方式 | 模型目录格式 |
| --- | --- | --- | --- |
| OpenAI 兼容 | `https://your-relay.example.com/v1` | `Authorization: Bearer <KEY>` | `/v1/models`（`data[]`） |
| Anthropic Messages | `https://your-relay.example.com` | `x-api-key: <KEY>` 或 Bearer | `/v1/models`（`data[]`） |
| Gemini / Google Generative AI | `https://your-relay.example.com` | `x-goog-api-key: <KEY>` | `/v1beta/models`（`models[]`） |

> 配置 Gemini 客户端（如 CC Switch 的 `google-generative-ai` 或会自动追加 API 版本的 Google SDK）时，Base URL 填写站点根地址即可，不要把 `/v1beta/models` 拼入 Base URL；显式要求带版本前缀的客户端填写 `https://your-relay.example.com/v1beta`。

## 公开接口一览

目录与推理接口共用同一套用户/Key 校验与模型权限；读取目录不触发推理或扣费。

| 方法与路径 | 说明 |
| --- | --- |
| `GET /v1/models` | OpenAI 格式模型目录（`{"object":"list","data":[…]}`） |
| `POST /v1/chat/completions` | OpenAI Chat Completions（JSON 或 `stream: true` SSE，以 `[DONE]` 结束） |
| `POST /v1/responses` | OpenAI Responses（JSON、具名 SSE 或单次 `image_generation` 工具） |
| `POST /v1/images/generations` | OpenAI 原生文生图（非流式 Base64 图片） |
| `POST /v1/images/edits` | OpenAI 原生参考图/遮罩改图（multipart 或内嵌 data URL JSON） |
| `POST /v1/messages` | Anthropic Messages（JSON 或具名 SSE） |
| `GET /v1beta/models` | Gemini 格式模型目录（支持 `pageSize` 1–1000、`pageToken`） |
| `GET /v1beta/models/{model}` | Gemini 单个公开模型信息与配置的 token 上限 |
| `POST /v1beta/models/{model}:generateContent` | Gemini 非流式生成（支持文本、多模态、工具与原生生图/改图） |
| `POST /v1beta/models/{model}:streamGenerateContent?alt=sse` | Gemini 流式 SSE 生成（HTTP EOF 结束） |
| `GET /healthz` / `GET /readyz` | 免认证存活与数据库就绪探测 |

- Gemini 入口同时兼容 `x-goog-api-key`、`Authorization: Bearer`、`x-api-key` 及查询参数 `key`（推荐使用请求头；同时提供多处凭据时值必须一致）。
- 同协议请求原样保留工具调用、思考过程与签名字段（如 `thoughtSignature`）；跨协议支持范围见[协议兼容矩阵](protocols.md)。
- 推理响应返回 `x-request-id`，可用于对照日志与账单。完整接口定义见 [openapi.yaml](openapi.yaml)（`/api/*` 为控制台会话接口，不作为第三方客户端入口）。

## 文本与流式请求示例

将 `RELAY_BASE`、`RELAY_API_KEY`、`RELAY_MODEL` 替换为实际部署地址、密钥与公开模型名：

```bash
# OpenAI Chat Completions
curl "$RELAY_BASE/v1/chat/completions" \
  -H "Authorization: Bearer $RELAY_API_KEY" \
  -H 'Content-Type: application/json' \
  -d "{\"model\":\"$RELAY_MODEL\",\"messages\":[{\"role\":\"user\",\"content\":\"你好\"}]}"

# Anthropic Messages
curl "$RELAY_BASE/v1/messages" \
  -H "x-api-key: $RELAY_API_KEY" \
  -H 'anthropic-version: 2023-06-01' \
  -H 'Content-Type: application/json' \
  -d "{\"model\":\"$RELAY_MODEL\",\"max_tokens\":1024,\"messages\":[{\"role\":\"user\",\"content\":\"你好\"}]}"

# Gemini 模型列表、非流式与流式生成
curl "$RELAY_BASE/v1beta/models?pageSize=1000" \
  -H "x-goog-api-key: $RELAY_API_KEY"

curl "$RELAY_BASE/v1beta/models/$RELAY_MODEL:generateContent" \
  -H "x-goog-api-key: $RELAY_API_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"contents":[{"role":"user","parts":[{"text":"你好"}]}]}'

curl -N "$RELAY_BASE/v1beta/models/$RELAY_MODEL:streamGenerateContent?alt=sse" \
  -H "x-goog-api-key: $RELAY_API_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"contents":[{"role":"user","parts":[{"text":"你好"}]}]}'
```

## 错误码说明

Gemini 接口错误遵循 `{"error":{"code":…,"status":"…","message":"…","details":[{"reason":"<本站错误码>"}]}}`，流内错误通过 SSE `data: {"error":…}` 返回；所有错误信息均会脱敏，绝不回显真实上游凭据。

- **400**：参数或输出上限不合法、跨协议能力不支持，或 Gemini 流式请求缺少 `alt=sse`。
- **401**：API Key 缺失、错误、停用、过期、吊销，或多处认证值不一致。
- **403**：IP/模型权限不允许，或触发提示词防护拦截。
- **409**：重复提交相同的图片 `Idempotency-Key`（返回原请求 ID，不重复生成或扣费）。
- **429 / 503**：额度不足、并发受限或暂无可用上游渠道。
- **501**：未实现的 Gemini 扩展操作（如 `countTokens`、`embedContent`、文件/缓存管理、Live API、Vertex AI）。

## 图片生成、编辑与多轮改图

### 1. 模型配置模式

管理员在「模型与路由 → 添加/编辑模型 → 模型用途」选择 OpenAI 或 Gemini 文生图（或在渠道批量导入时选择「生图（美元 / 张）」），保存后在路由中绑定同供应商渠道与真实上游模型 ID：

- **简单模式（默认，统一按张计价）**：只需填写每张生成标价（`edit_price_micros` 留空则编辑同价），调用方可自由传入上游支持的 `size`、`quality`、`imageConfig` 等原生参数；默认开启参考图编辑、OpenAI 透明遮罩、Responses 生图工具与最多 4 轮改图。管理 API 示例（`config.image_generation`）：
  ```json
  {"mode":"passthrough","provider":"openai","price_micros":100000,"max_images":4}
  ```
  （`provider` 为 `gemini` 时 `max_images` 为 `1`；可选 `edit_price_micros`。）
- **高级模式（按规格分别定价）**：为每种 `size`/`quality` 或 `imageSize`/`aspectRatio` 分别设置生成价与编辑价，并显式配置 `editing`、`responses.tool_model`、`conversation.max_turns`（2–4）。管理 API 示例：
  ```json
  {"provider":"openai","max_images":1,"responses":{"tool_model":"YOUR_IMAGE_TOOL_MODEL"},"conversation":{"max_turns":3},"editing":{"max_input_images":4,"masks":false},"variants":[{"size":"1024x1024","quality":"medium","price_micros":100000,"edit_price_micros":200000}]}
  ```

> 控制台「调试台 → 生成图片」支持便捷表单与「编辑请求 JSON」切换（可直接复制请求用于 API 调用）。生成的图片仅保存在当前浏览器会话内存中，刷新、退出或切换模型/账户即清除，不写入服务器日志或图片库。

### 2. 文生图

OpenAI `POST /v1/images/generations`（返回原生 `data[].b64_json`；简单模式可只传 `model` 与 `prompt`）：

```bash
curl "$RELAY_BASE/v1/images/generations" \
  -H "Authorization: Bearer $RELAY_API_KEY" \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: my-image-request-001' \
  -d '{"model":"my-openai-image","prompt":"画一只坐在窗边的猫","n":1,"size":"1024x1024","quality":"medium","stream":false}'
```

Gemini `POST /v1beta/models/{model}:generateContent`（图片位于 `candidates[].content.parts[].inlineData`）：

```bash
curl "$RELAY_BASE/v1beta/models/my-gemini-image:generateContent" \
  -H "x-goog-api-key: $RELAY_API_KEY" \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: my-image-request-002' \
  -d '{"contents":[{"role":"user","parts":[{"text":"画一只坐在窗边的猫"}]}],"generationConfig":{"responseModalities":["TEXT","IMAGE"],"imageConfig":{"imageSize":"1K","aspectRatio":"1:1"}}}'
```

### 3. 参考图与图片编辑

OpenAI `POST /v1/images/edits` 支持原生 multipart（`mask` 可选，须为与第一张原图同尺寸且含透明区域的 PNG），也支持 JSON（`images: [{"image_url":"data:image/png;base64,…"}]`，可选 `mask` 与 `input_fidelity=high|low`）；不支持远程 URL 或供应商文件 ID：

```bash
curl "$RELAY_BASE/v1/images/edits" \
  -H "Authorization: Bearer $RELAY_API_KEY" \
  -H 'Idempotency-Key: my-edit-001' \
  -F 'model=my-openai-image' \
  -F 'prompt=保留主体，把背景改成蓝色' \
  -F 'image[]=@reference.png;type=image/png' \
  -F 'mask=@mask.png;type=image/png' \
  -F 'size=1024x1024' -F 'quality=medium' -F 'n=1'
```

Gemini 使用 `:generateContent`，在单条 `user` 内容中同时提供修改指令与参考图 `inlineData`：

```json
{
  "contents": [{"role":"user","parts":[
    {"text":"保留主体，把背景改成天空"},
    {"inlineData":{"mimeType":"image/png","data":"<原图Base64>"}}
  ]}],
  "generationConfig": {
    "responseModalities":["TEXT","IMAGE"],
    "imageConfig":{"imageSize":"1K","aspectRatio":"1:1"}
  }
}
```

### 4. 多轮图片对话（Responses / Gemini）

OpenAI 通过 `POST /v1/responses` 调用单个非并行 `image_generation` 工具（渠道路由须指向支持该工具的主对话模型）：

```json
// 首轮
{"model":"YOUR_PUBLIC_IMAGE_MODEL","input":"生成一片绿色叶子","tools":[{"type":"image_generation","size":"1024x1024","quality":"medium"}]}

// 续改（需同用户、同 API Key、同公开模型，最多 4 轮）
{"model":"YOUR_PUBLIC_IMAGE_MODEL","previous_response_id":"PREVIOUS_RESPONSE_ID","input":"把叶子改成蓝色","tools":[{"type":"image_generation","size":"1024x1024","quality":"medium","action":"edit"}]}
```

- 高级模式强制 `store=true`，简单模式保留调用方传入的 `store` 选项；需要续改时应允许上游保留响应。平台仅记录响应 ID 归属与费用，不保存图片。
- Gemini 多轮继续使用 `:generateContent`，下一轮 `contents` 为 `[首轮 user, 完整 candidates[0].content, 新 user]`，须原样保留 `thoughtSignature`、`thought` 与所有 `parts`（最多 4 轮，历史与参考图合计最多 4 张）。

### 5. 体积限制、计费与幂等

- **体积与并发**：单张输入图 ≤ 5 MiB，参考图加遮罩总计 ≤ 16 MiB，整包请求体 ≤ 24 MiB（普通文本请求保持 2 MiB）；全局图片解码并发名额为 2，仅支持非流式 Base64 图片（PNG / JPEG / WebP）。
- **计费规则**：按「实际完整图片数 × 每张标价 × 模型分组倍率」向上取整到 1 micros；伴随文本费用包含在单价内。请求时按申请张数预留，少返回自动退还差额；无完整图片输出时释放用户预留，已发往上游且结果不明确时标记为待核查。
- **幂等与重试**：相同 `Idempotency-Key` 重复提交返回 `409` 与原请求 ID，不会重复生成或扣费；图片请求在超时或 5xx 时不做透明重试，避免重复产生上游费用。

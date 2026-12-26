//! Native image generation and editing support. Prices are per completed image, not
//! estimates based on Base64 length or an upstream's text-token counters.
use super::protocol::Protocol;
use crate::{
    error::{AppError, Result},
    models::Model,
};
use axum::http::StatusCode;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
pub(super) const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageConfig {
    pub provider: String,
    #[serde(default)]
    pub mode: ImageMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_micros: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_price_micros: Option<i64>,
    #[serde(default = "default_max_images")]
    pub max_images: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<EditingConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responses: Option<ResponsesConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<ConversationConfig>,
    /// The first variant supplies omitted parameters only in configured mode.
    #[serde(default)]
    pub variants: Vec<ImageVariant>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageMode {
    #[default]
    Configured,
    Passthrough,
}
fn default_max_images() -> u8 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponsesConfig {
    pub tool_model: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationConfig {
    pub max_turns: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditingConfig {
    pub max_input_images: u8,
    #[serde(default)]
    pub masks: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageVariant {
    pub size: String,
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub aspect_ratio: String,
    pub price_micros: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_price_micros: Option<i64>,
}

impl ImageConfig {
    pub fn passthrough(&self) -> bool {
        self.mode == ImageMode::Passthrough
    }
    pub fn validate(&self) -> Result<()> {
        if self.passthrough() {
            if !matches!(self.provider.as_str(), "openai" | "gemini")
                || !(1..=4).contains(&self.max_images)
                || (self.provider == "gemini" && self.max_images != 1)
                || !self
                    .price_micros
                    .is_some_and(|p| (0..=1_000_000_000_000).contains(&p))
                || self
                    .edit_price_micros
                    .is_some_and(|p| !(0..=1_000_000_000_000).contains(&p))
                || !self.variants.is_empty()
                || self.editing.is_some()
                || self.responses.is_some()
                || self.conversation.is_some()
            {
                return Err(AppError::bad_request(
                    "简单生图须配置供应商和每张标价；编辑缺省同价，不混用规格、工具或对话配置",
                ));
            }
            return Ok(());
        }
        if self.price_micros.is_some() || self.edit_price_micros.is_some() {
            return Err(AppError::bad_request("按规格定价请在各规格中填写价格"));
        }
        if !matches!(self.provider.as_str(), "openai" | "gemini")
            || !(1..=4).contains(&self.max_images)
            || (self.provider == "gemini" && self.max_images != 1)
            || self.variants.is_empty()
            || self.variants.len() > 32
        {
            return Err(AppError::bad_request(
                "生图须选择 OpenAI 或 Gemini、配置 1–32 个规格；OpenAI 每次最多 4 张，Gemini 每次 1 张",
            ));
        }
        if let Some(editing) = &self.editing
            && (!(1..=4).contains(&editing.max_input_images)
                || (self.provider == "gemini" && editing.masks)
                || self
                    .variants
                    .iter()
                    .any(|variant| variant.edit_price_micros.is_none()))
        {
            return Err(AppError::bad_request(
                "图片编辑须配置 1–4 张输入及所有规格的编辑价格；遮罩仅支持 OpenAI",
            ));
        }
        if let Some(responses) = &self.responses
            && (self.provider != "openai"
                || self.max_images != 1
                || self.editing.as_ref().is_some_and(|e| e.masks)
                || responses.tool_model.is_empty()
                || responses.tool_model.len() > 200
                || !responses
                    .tool_model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b)))
        {
            return Err(AppError::bad_request(
                "Responses 生图仅限 OpenAI、每轮一张、明确工具型号且不支持遮罩",
            ));
        }
        if let Some(conversation) = &self.conversation
            && (!(2..=4).contains(&conversation.max_turns)
                || self.editing.is_none()
                || self.max_images != 1
                || (self.provider == "openai" && self.responses.is_none()))
        {
            return Err(AppError::bad_request(
                "图片对话须开启编辑及其价格、每轮一张、最多 2–4 轮；OpenAI 须配置 Responses 工具",
            ));
        }
        let mut seen = HashSet::new();
        for variant in &self.variants {
            if variant
                .edit_price_micros
                .is_some_and(|price| !(0..=1_000_000_000_000).contains(&price))
                || !(0..=1_000_000_000_000).contains(&variant.price_micros)
                || !seen.insert((&variant.size, &variant.quality, &variant.aspect_ratio))
            {
                return Err(AppError::bad_request(
                    "图片规格不得重复，每张价格须为 0–10^12 的整数 micros",
                ));
            }
            let valid = if self.provider == "openai" {
                dimensions(&variant.size).is_some()
                    && matches!(
                        variant.quality.as_str(),
                        "low" | "medium" | "high" | "standard" | "hd"
                    )
                    && variant.aspect_ratio.is_empty()
            } else {
                matches!(variant.size.as_str(), "512" | "1K" | "2K" | "4K")
                    && variant.quality.is_empty()
                    && matches!(
                        variant.aspect_ratio.as_str(),
                        "1:1"
                            | "1:4"
                            | "1:8"
                            | "2:3"
                            | "3:2"
                            | "3:4"
                            | "4:1"
                            | "4:3"
                            | "4:5"
                            | "5:4"
                            | "8:1"
                            | "9:16"
                            | "16:9"
                            | "21:9"
                    )
            };
            if !valid {
                return Err(AppError::bad_request(
                    "图片规格无效：OpenAI 使用明确尺寸和质量；Gemini 使用分辨率和宽高比",
                ));
            }
        }
        Ok(())
    }
}

fn dimensions(size: &str) -> Option<(u32, u32)> {
    let (width, height) = size.split_once('x')?;
    let width: u32 = width.parse().ok()?;
    let height: u32 = height.parse().ok()?;
    ((64..=8192).contains(&width)
        && (64..=8192).contains(&height)
        && u64::from(width) * u64::from(height) <= 16_777_216)
        .then_some((width, height))
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Plan {
    pub passthrough: bool,
    pub provider: String,
    pub requested: u8,
    pub protocol: &'static str,
    pub turn: u8,
    pub max_turns: u8,
    pub tool_model: Option<String>,
    pub operation: &'static str,
    pub input_images: u8,
    pub mask: bool,
    pub input_media: Vec<Value>,
    #[serde(flatten)]
    pub variant: ImageVariant,
}
impl Plan {
    pub fn amount(&self, count: u8, rate: i64) -> Result<i64> {
        if rate < 0 || count > self.requested {
            return Err(AppError::bad_request("图片数量或计费倍率无效"));
        }
        let numerator =
            i128::from(self.variant.price_micros) * i128::from(count) * i128::from(rate);
        i64::try_from((numerator + 999_999) / 1_000_000)
            .map_err(|_| AppError::bad_request("图片计费金额超出允许范围"))
    }
    pub fn supports(&self, channel_protocol: &str) -> bool {
        self.provider == channel_protocol
    }
}

#[derive(Debug)]
pub(super) struct Evidence {
    pub count: u8,
    pub details: Value,
}

#[derive(Debug)]
pub(super) struct InspectError {
    pub error: AppError,
    pub preview: Value,
}

pub(super) fn unsupported(message: &str) -> AppError {
    AppError::new(
        StatusCode::BAD_REQUEST,
        "unsupported_image_feature",
        message,
    )
}
fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_GATEWAY, "invalid_image_response", message)
}
pub(super) fn fields(value: &Value, allowed: &[&str]) -> Result<()> {
    let object = value
        .as_object()
        .ok_or_else(|| AppError::bad_request("生图参数必须是 JSON 对象"))?;
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(unsupported(
            "生图请求包含本期未支持的参数；仅支持原生非流式生图和已配置的图片编辑",
        ));
    }
    Ok(())
}
pub(super) fn text_parts(content: &Value, allow_images: bool) -> Result<usize> {
    fields(content, &["role", "parts"])?;
    if content
        .get("role")
        .is_some_and(|role| !matches!(role.as_str(), Some("user" | "model" | "system")))
    {
        return Err(AppError::bad_request("Gemini 消息角色无效"));
    }
    let parts = content["parts"]
        .as_array()
        .filter(|parts| !parts.is_empty())
        .ok_or_else(|| AppError::bad_request("生图需要 parts"))?;
    let mut images = 0;
    for part in parts {
        if allow_images && part.get("inlineData").is_some() {
            fields(part, &["inlineData"])?;
            fields(&part["inlineData"], &["mimeType", "data"])?;
            images += 1;
        } else {
            fields(part, &["text"])?;
            if !part["text"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty() && text.len() <= 131072)
            {
                return Err(AppError::bad_request(
                    "生图提示词不能为空，单段最多 128 KiB",
                ));
            }
        }
    }
    Ok(images)
}

/// Determines the operation before text pricing, so an IMAGE request can never
/// accidentally be charged at a model's text rate.
pub(super) fn prepare(model: &Model, entry: Protocol, body: &mut Value) -> Result<Option<Plan>> {
    let responses_tool = body["tools"]
        .as_array()
        .is_some_and(|tools| tools.iter().any(|tool| tool["type"] == "image_generation"));
    let image_requested = responses_tool
        || matches!(entry, Protocol::Images | Protocol::ImageEdits)
        || body["generationConfig"]["responseModalities"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item == "IMAGE"))
        || body["generationConfig"].get("imageConfig").is_some();
    let config = model
        .config
        .get("image_generation")
        .filter(|v| !v.is_null());
    if !image_requested && config.is_none() {
        return Ok(None);
    }
    let capable = model
        .capabilities
        .as_array()
        .is_some_and(|caps| caps.iter().any(|cap| cap == "image_generation"));
    if !capable || config.is_none() {
        return Err(unsupported("模型未配置生图能力和图片价格"));
    }
    let config: ImageConfig =
        serde_json::from_value(config.cloned().ok_or_else(AppError::internal)?)
            .map_err(|_| AppError::internal())?;
    config.validate()?;
    if config.passthrough() {
        return super::image_passthrough::prepare(&config, &model.config, entry, body).map(Some);
    }
    if !image_requested
        || !matches!(
            (entry, config.provider.as_str()),
            (
                Protocol::Images | Protocol::ImageEdits | Protocol::Responses,
                "openai"
            ) | (Protocol::Gemini, "gemini")
        )
    {
        return Err(unsupported(
            "请使用模型对应的原生生图接口；Gemini 请求须包含 IMAGE 输出类型",
        ));
    }
    if body.get("stream").is_some_and(|value| value != false) {
        return Err(unsupported("本期生图仅支持非流式请求，请设置 stream=false"));
    }
    if config.responses.is_some() != (entry == Protocol::Responses) && config.provider == "openai" {
        return Err(unsupported(
            "该模型的生图接口与配置不符；Responses 工具与 Images 需使用分别配置的模型",
        ));
    }
    let default = config.variants.first().ok_or_else(AppError::internal)?;
    let mut input_images = 0;
    let mut has_mask = false;
    let mut turn = 1;
    let mut editing_request = false;
    let (size, quality, aspect_ratio, requested) = if entry == Protocol::Responses {
        let input = super::image_conversation::responses(&config, &model.config, body)?;
        input_images = input.images;
        editing_request = input.edit;
        (input.size, input.quality, String::new(), 1)
    } else if matches!(entry, Protocol::Images | Protocol::ImageEdits) {
        let mut allowed = vec![
            "model",
            "prompt",
            "n",
            "size",
            "quality",
            "background",
            "output_format",
            "output_compression",
            "moderation",
            "response_format",
            "stream",
            "user",
        ];
        if entry == Protocol::ImageEdits {
            allowed.extend(["images", "mask", "input_fidelity"]);
            let images = body["images"]
                .as_array()
                .filter(|items| !items.is_empty() && items.len() <= 4)
                .ok_or_else(|| AppError::bad_request("编辑需要 1–4 张参考图片"))?;
            for image in images {
                fields(image, &["image_url"])?;
            }
            input_images = images.len();
            has_mask = body.get("mask").is_some();
            if has_mask {
                fields(&body["mask"], &["image_url"])?;
            }
            if body
                .get("input_fidelity")
                .is_some_and(|value| !matches!(value.as_str(), Some("high" | "low")))
            {
                return Err(AppError::bad_request("input_fidelity 仅支持 high 或 low"));
            }
        }
        fields(body, &allowed)?;
        if body
            .get("user")
            .is_some_and(|value| !value.as_str().is_some_and(|text| text.len() <= 256))
        {
            return Err(AppError::bad_request("user 必须是最多 256 字节的字符串"));
        }
        if !body["prompt"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 131072)
        {
            return Err(AppError::bad_request("生图 prompt 必填且最多 128 KiB"));
        }
        for (key, options) in [
            ("background", &["auto", "opaque", "transparent"][..]),
            ("output_format", &["png", "jpeg", "webp"][..]),
            ("moderation", &["auto", "low"][..]),
            ("response_format", &["b64_json"][..]),
        ] {
            if body
                .get(key)
                .is_some_and(|v| !v.as_str().is_some_and(|s| options.contains(&s)))
            {
                return Err(unsupported("生图格式或选项不受支持；图片结果须使用 Base64"));
            }
        }
        if body
            .get("output_compression")
            .is_some_and(|v| !v.as_u64().is_some_and(|v| v <= 100))
        {
            return Err(AppError::bad_request(
                "output_compression 须为 0–100 的整数",
            ));
        }
        let requested = match body.get("n") {
            Some(v) => v
                .as_u64()
                .filter(|n| *n >= 1 && *n <= u64::from(config.max_images))
                .ok_or_else(|| AppError::bad_request("图片张数超出模型允许范围"))?
                as u8,
            None => 1,
        };
        let size = parameter(body, "size", &default.size)?;
        let quality = parameter(body, "quality", &default.quality)?;
        body["size"] = json!(size);
        body["quality"] = json!(quality);
        body["n"] = json!(requested);
        (size, quality, String::new(), requested)
    } else {
        fields(
            body,
            &[
                "model",
                "stream",
                "contents",
                "systemInstruction",
                "generationConfig",
                "safetySettings",
            ],
        )?;
        let contents = body["contents"]
            .as_array()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| AppError::bad_request("Gemini 生图需要 contents"))?;
        (input_images, turn) = super::image_conversation::gemini_contents(&config, contents)?;
        editing_request = turn > 1;
        if let Some(system) = body.get("systemInstruction") {
            text_parts(system, false)?;
        }
        let generation = &mut body["generationConfig"];
        fields(
            generation,
            &[
                "responseModalities",
                "imageConfig",
                "candidateCount",
                "temperature",
                "topP",
                "topK",
                "seed",
                "maxOutputTokens",
            ],
        )?;
        let modalities = generation["responseModalities"]
            .as_array()
            .filter(|v| {
                v.iter().any(|m| m == "IMAGE") && v.iter().all(|m| m == "IMAGE" || m == "TEXT")
            })
            .ok_or_else(|| {
                unsupported("Gemini 生图 responseModalities 须包含 IMAGE，仅支持 TEXT 和 IMAGE")
            })?;
        if modalities.len() > 2 || (modalities.len() == 2 && modalities[0] == modalities[1]) {
            return Err(AppError::bad_request("responseModalities 不得重复"));
        }
        if generation
            .get("candidateCount")
            .is_some_and(|v| v.as_u64() != Some(1))
        {
            return Err(unsupported("Gemini 生图每次只支持一个候选结果"));
        }
        if generation
            .get("maxOutputTokens")
            .is_some_and(|v| !v.as_u64().is_some_and(|v| (1..=16_000_000).contains(&v)))
        {
            return Err(AppError::bad_request("maxOutputTokens 无效"));
        }
        if generation.get("imageConfig").is_none() {
            generation["imageConfig"] = json!({});
        }
        let image = &mut generation["imageConfig"];
        fields(image, &["imageSize", "aspectRatio"])?;
        let size = parameter(image, "imageSize", &default.size)?;
        let aspect = parameter(image, "aspectRatio", &default.aspect_ratio)?;
        image["imageSize"] = json!(size);
        image["aspectRatio"] = json!(aspect);
        (size, String::new(), aspect, 1)
    };
    let mut variant = config
        .variants
        .iter()
        .find(|v| v.size == size && v.quality == quality && v.aspect_ratio == aspect_ratio)
        .ok_or_else(|| {
            AppError::bad_request("该图片规格尚未定价，请选择模型已配置的尺寸与质量或宽高比")
        })?
        .clone();
    editing_request |= input_images > 0;
    if editing_request {
        let editing = config
            .editing
            .as_ref()
            .ok_or_else(|| unsupported("模型尚未开启图片编辑并配置编辑价格"))?;
        if input_images > usize::from(editing.max_input_images) || (has_mask && !editing.masks) {
            return Err(unsupported("参考图数量或遮罩超出模型的编辑能力配置"));
        }
        variant.price_micros = variant.edit_price_micros.ok_or_else(AppError::internal)?;
    }
    Ok(Some(Plan {
        passthrough: false,
        protocol: entry.as_str(),
        turn,
        max_turns: config.conversation.as_ref().map_or(1, |c| c.max_turns),
        tool_model: config.responses.as_ref().map(|r| r.tool_model.clone()),
        provider: config.provider,
        requested,
        operation: if editing_request { "edit" } else { "generate" },
        input_images: input_images as u8,
        mask: has_mask,
        input_media: Vec::new(),
        variant,
    }))
}
pub(super) fn parameter(value: &Value, key: &str, default: &str) -> Result<String> {
    match value.get(key) {
        None => Ok(default.to_owned()),
        Some(v) => v
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| AppError::bad_request("图片规格参数必须是字符串")),
    }
}

fn object_keys(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            if map.is_empty() {
                return "(空对象)".into();
            }
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            let more = keys.len() > 12;
            keys.truncate(12);
            let mut out = keys.join(", ");
            if more {
                out.push_str(", …");
            }
            out
        }
        Value::Null => "null".into(),
        Value::Bool(_) => "布尔值".into(),
        Value::Number(_) => "数字".into(),
        Value::String(_) => "字符串".into(),
        Value::Array(_) => "数组".into(),
    }
}

fn short_tag(value: &Value) -> String {
    match value.as_str() {
        Some(text) if !text.is_empty() => {
            text.chars().filter(|c| !c.is_control()).take(48).collect()
        }
        _ => "缺失".into(),
    }
}

/// The caller owns the global image slot while decoding in the blocking pool.
/// Move the JSON into the task so large Base64 strings need not be cloned.
pub(super) async fn inspect(
    plan: Plan,
    mut body: Value,
    permit: tokio::sync::SemaphorePermit<'static>,
) -> std::result::Result<(Value, Evidence), InspectError> {
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let outcome: Result<Evidence> = (|| {
            let mut media = Vec::new();
            let usage = if plan.provider == "openai" {
                for (key, expected) in [("size", &plan.variant.size), ("quality", &plan.variant.quality)] {
                    if !plan.passthrough && body.get(key).is_some_and(|value| value.as_str() != Some(expected.as_str())) {
                        return Err(invalid(format!(
                            "上游返回的图片 {key}（{}）与请求规格（{expected}）不一致",
                            short_tag(&body[key])
                        )));
                    }
                }
                if plan.protocol == "responses" {
                    if body["status"] != "completed"
                        || !body["id"].as_str().is_some_and(|s| {
                            !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
                        })
                    {
                        return Err(invalid(format!(
                            "Responses 生图未完成或缺少有效响应 ID（status={}）",
                            short_tag(&body["status"])
                        )));
                    }
                    let top_keys = object_keys(&body);
                    let output = body
                        .get_mut("output")
                        .and_then(Value::as_array_mut)
                        .ok_or_else(|| {
                            invalid(format!("Responses 生图 output 缺失（响应顶层字段：{top_keys}）"))
                        })?;
                    if let Some(bad) = output.iter().find(|v| {
                        !matches!(
                            v["type"].as_str(),
                            Some("image_generation_call" | "message" | "reasoning")
                        )
                    }) {
                        return Err(invalid(format!(
                            "Responses 生图返回未定价的工具结果（type={}）",
                            short_tag(&bad["type"])
                        )));
                    }
                    let count = output
                        .iter()
                        .filter(|v| v["type"] == "image_generation_call")
                        .count();
                    if count == 0 {
                        return Err(invalid("Responses 生图未返回 image_generation_call 图片结果"));
                    }
                    if count > usize::from(plan.requested) {
                        return Err(invalid(format!(
                            "Responses 生图返回了 {count} 张图片，超出请求的 {} 张",
                            plan.requested
                        )));
                    }
                    for item in output
                        .iter_mut()
                        .filter(|v| v["type"] == "image_generation_call")
                    {
                        if item["status"] != "completed"
                            || (plan.tool_model.is_some()
                                && item
                                    .get("model")
                                    .is_some_and(|v| v.as_str() != plan.tool_model.as_deref()))
                            || (!plan.passthrough
                                && (item.get("action").is_some_and(|v| v != plan.operation)
                                    || item.get("size").is_some_and(|v| v != &plan.variant.size)
                                    || item
                                        .get("quality")
                                        .is_some_and(|v| v != &plan.variant.quality)))
                        {
                            return Err(invalid(format!(
                                "Responses 图片工具未完成或规格与请求不一致（status={}）",
                                short_tag(&item["status"])
                            )));
                        }
                        let encoded = item
                            .get("result")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .ok_or_else(|| {
                                invalid(format!(
                                    "Responses 图片工具缺少 result Base64 字段（工具项字段：{}）",
                                    object_keys(item)
                                ))
                            })?;
                        let (info, normalized) = validate_image(encoded, None)?;
                        if let Some(clean) = normalized {
                            item["result"] = Value::String(clean);
                        }
                        if !plan.passthrough {
                            let expected =
                                dimensions(&plan.variant.size).ok_or_else(AppError::internal)?;
                            if info["width"].as_u64() != Some(u64::from(expected.0))
                                || info["height"].as_u64() != Some(u64::from(expected.1))
                            {
                                return Err(invalid(format!(
                                    "上游图片实际尺寸（{}x{}）与请求规格（{}）不一致",
                                    info["width"], info["height"], plan.variant.size
                                )));
                            }
                        }
                        media.push(info);
                    }
                } else {
                    let top_keys = object_keys(&body);
                    let items = body
                        .get_mut("data")
                        .and_then(Value::as_array_mut)
                        .ok_or_else(|| {
                            invalid(format!("上游未返回 data 数组（响应顶层字段：{top_keys}）"))
                        })?;
                    if items.is_empty() {
                        return Err(invalid("上游返回的 data 数组为空，未包含图片"));
                    }
                    if items.len() > usize::from(plan.requested) {
                        return Err(invalid(format!(
                            "上游返回了 {} 张图片，超出请求的 {} 张",
                            items.len(),
                            plan.requested
                        )));
                    }
                    for item in items.iter_mut() {
                        let (encoded, from_data_url_field) =
                            match item.get("b64_json").and_then(Value::as_str) {
                                Some(value) if !value.trim().is_empty() => (value, false),
                                maybe_empty => {
                                    if let Some(url) = item
                                        .get("url")
                                        .and_then(Value::as_str)
                                        .map(str::trim)
                                        .filter(|u| !u.is_empty())
                                    {
                                        if url.len() >= 11
                                            && url[..11].eq_ignore_ascii_case("data:image/")
                                        {
                                            (url, true)
                                        } else {
                                            return Err(invalid(
                                                "上游返回了远程图片 url，但未返回 b64_json（当前仅支持内嵌 b64_json；可在请求中尝试传入 response_format=\"b64_json\"，或确认上游渠道是否仅支持 URL 返回）",
                                            ));
                                        }
                                    } else if maybe_empty.is_some() {
                                        return Err(invalid(format!(
                                            "上游返回的 b64_json 为空字符串（图片项字段：{}）",
                                            object_keys(item)
                                        )));
                                    } else {
                                        return Err(invalid(format!(
                                            "上游图片项缺少 b64_json 字段（图片项字段：{}）",
                                            object_keys(item)
                                        )));
                                    }
                                }
                            };
                        let (info, normalized) = validate_image(encoded, None)?;
                        if from_data_url_field {
                            if let Some(clean) = normalized
                                && let Some(obj) = item.as_object_mut()
                            {
                                obj.remove("url");
                                obj.insert("b64_json".into(), Value::String(clean));
                            }
                        } else if let Some(clean) = normalized {
                            item["b64_json"] = Value::String(clean);
                        }
                        if !plan.passthrough {
                            let expected =
                                dimensions(&plan.variant.size).ok_or_else(AppError::internal)?;
                            if info["width"].as_u64() != Some(u64::from(expected.0))
                                || info["height"].as_u64() != Some(u64::from(expected.1))
                            {
                                return Err(invalid(format!(
                                    "上游图片实际尺寸（{}x{}）与请求规格（{}）不一致",
                                    info["width"], info["height"], plan.variant.size
                                )));
                            }
                        }
                        media.push(info);
                    }
                }
                numeric_usage(&body["usage"])
            } else {
                if let Some(reason) = body["promptFeedback"].get("blockReason") {
                    return Err(invalid(format!(
                        "上游拒绝了生图请求（blockReason={}）",
                        short_tag(reason)
                    )));
                }
                let top_keys = object_keys(&body);
                let candidates = body
                    .get_mut("candidates")
                    .and_then(Value::as_array_mut)
                    .filter(|v| v.len() == 1)
                    .ok_or_else(|| {
                        invalid(format!(
                            "上游未返回唯一的生图候选结果（响应顶层字段：{top_keys}）"
                        ))
                    })?;
                let candidate = &mut candidates[0];
                if candidate["finishReason"] != "STOP" {
                    return Err(invalid(format!(
                        "上游生图未完整结束或被内容策略拦截（finishReason={}）",
                        short_tag(&candidate["finishReason"])
                    )));
                }
                let parts = candidate
                    .get_mut("content")
                    .and_then(|c| c.get_mut("parts"))
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| invalid("上游生图结果缺少 content.parts"))?;
                for part in parts.iter_mut() {
                    if part["thought"].as_bool() == Some(true) {
                        continue;
                    }
                    let has_camel = part.get("inlineData").is_some();
                    let has_snake = !has_camel && part.get("inline_data").is_some();
                    if has_camel || has_snake {
                        if has_snake
                            && let Some(obj) = part.as_object_mut()
                            && let Some(mut snake) = obj.remove("inline_data")
                        {
                            if let Some(blob_obj) = snake.as_object_mut()
                                && let Some(mt) = blob_obj.remove("mime_type")
                            {
                                blob_obj.entry("mimeType").or_insert(mt);
                            }
                            obj.insert("inlineData".into(), snake);
                        }
                        let blob = part
                            .get_mut("inlineData")
                            .ok_or_else(AppError::internal)?;
                        let encoded = blob
                            .get("data")
                            .and_then(Value::as_str)
                            .ok_or_else(|| invalid("上游图片 inlineData.data 缺失"))?;
                        let mime = blob
                            .get("mimeType")
                            .and_then(Value::as_str)
                            .ok_or_else(|| invalid("上游图片 inlineData.mimeType 缺失"))?;
                        let jpg_alias = mime.eq_ignore_ascii_case("image/jpg");
                        let (info, normalized) = validate_image(encoded, Some(mime))?;
                        if let Some(clean) = normalized {
                            blob["data"] = Value::String(clean);
                        }
                        if jpg_alias {
                            blob["mimeType"] = Value::String("image/jpeg".into());
                        }
                        if !plan.passthrough {
                            validate_gemini_dimensions(&plan.variant, &info)?;
                        }
                        media.push(info);
                    } else if !part["text"].is_string()
                        && !(plan.max_turns > 1 && part["thoughtSignature"].is_string())
                    {
                        return Err(invalid(format!(
                            "生图结果含有本期不支持的内容（part 字段：{}）",
                            object_keys(part)
                        )));
                    }
                }
                if media.len() != 1 {
                    return Err(invalid(format!(
                        "Gemini 必须完整返回一张图片（实际返回 {} 张）",
                        media.len()
                    )));
                }
                numeric_usage(&body["usageMetadata"])
            };
            let count = media.len() as u8;
            Ok(Evidence {
                count,
                details: json!({"source":"image_count","operation":plan.operation,"turn":plan.turn,"input_images":plan.input_images,"images":count,"requested_images":plan.requested,"specification":plan.variant,"media":media,"upstream_usage":usage}),
            })
        })();
        match outcome {
            Ok(evidence) => Ok((body, evidence)),
            Err(error) => {
                let mut preview = super::image_input::without_media(&body);
                if plan.protocol == "responses"
                    && let Some(obj) = preview.as_object_mut()
                    && obj.contains_key("id")
                {
                    obj.insert("id".into(), json!("[replay state omitted]"));
                }
                Err(InspectError { error, preview })
            }
        }
    })
    .await
    .map_err(|_| InspectError {
        error: AppError::internal(),
        preview: Value::Null,
    })?
}
fn validate_gemini_dimensions(variant: &ImageVariant, info: &Value) -> Result<()> {
    // Native model families round aspect ratios to different pixel grids. Check
    // the resolution tier and ratio with bounded tolerance, not one model's table.
    let side: u64 = match variant.size.as_str() {
        "512" => 512,
        "1K" => 1024,
        "2K" => 2048,
        "4K" => 4096,
        _ => return Err(AppError::internal()),
    };
    let (a, b) = variant
        .aspect_ratio
        .split_once(':')
        .ok_or_else(AppError::internal)?;
    let a: u64 = a.parse().map_err(|_| AppError::internal())?;
    let b: u64 = b.parse().map_err(|_| AppError::internal())?;
    let width = info["width"].as_u64().ok_or_else(AppError::internal)?;
    let height = info["height"].as_u64().ok_or_else(AppError::internal)?;
    let pixels = width * height;
    if pixels < side * side * 3 / 4
        || pixels > side * side * 5 / 4
        || (width * b).abs_diff(height * a) * 100 > height * a * 3
    {
        return Err(invalid(format!(
            "Gemini 图片实际分辨率（{width}x{height}）或宽高比与计费规格（{} {}）不一致",
            variant.size, variant.aspect_ratio
        )));
    }
    Ok(())
}
fn strip_data_url_prefix(text: &str) -> Result<(&str, bool)> {
    if text.len() < 5 || !text[..5].eq_ignore_ascii_case("data:") {
        return Ok((text, false));
    }
    let (header, rest) = text
        .split_once(',')
        .ok_or_else(|| invalid("上游图片 data URL 缺少 Base64 数据"))?;
    let header_lower = header.to_ascii_lowercase();
    let media_part = header_lower
        .strip_prefix("data:")
        .and_then(|s| s.strip_suffix(";base64"))
        .map(str::trim)
        .ok_or_else(|| invalid("上游图片 data URL 须为 Base64 编码"))?;
    if !matches!(
        media_part,
        "image/png" | "image/jpeg" | "image/jpg" | "image/webp"
    ) {
        return Err(invalid(format!(
            "上游图片 data URL 类型不受支持（{media_part}），须为 PNG、JPEG 或 WebP"
        )));
    }
    Ok((rest, true))
}
fn validate_image(encoded: &str, supplied_mime: Option<&str>) -> Result<(Value, Option<String>)> {
    let trimmed = encoded.trim();
    let mut normalized = trimmed.len() != encoded.len();
    let (payload, had_prefix) = strip_data_url_prefix(trimmed)?;
    normalized |= had_prefix;
    let max_b64 = MAX_IMAGE_BYTES.div_ceil(3) * 4;
    if payload.len() > max_b64 + 512 * 1024 {
        return Err(invalid("单张图片超过 16 MiB 限制"));
    }
    let owned_clean;
    let clean = if payload.bytes().any(|b| b.is_ascii_whitespace()) {
        normalized = true;
        owned_clean = payload
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect::<Vec<u8>>();
        if owned_clean.len() > max_b64 {
            return Err(invalid("单张图片超过 16 MiB 限制"));
        }
        std::str::from_utf8(&owned_clean).map_err(|_| invalid("上游图片 Base64 无效"))?
    } else {
        if payload.len() > max_b64 {
            return Err(invalid("单张图片超过 16 MiB 限制"));
        }
        payload
    };
    if clean.is_empty() {
        return Err(invalid("上游图片 Base64 内容为空"));
    }
    let bytes = match STANDARD.decode(clean) {
        Ok(bytes) => bytes,
        Err(_) if !clean.contains('=') => {
            normalized = true;
            STANDARD_NO_PAD
                .decode(clean)
                .map_err(|_| invalid("上游图片 Base64 解码失败"))?
        }
        Err(_) => return Err(invalid("上游图片 Base64 解码失败")),
    };
    if bytes.is_empty() {
        return Err(invalid("上游图片解码后为空"));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(invalid(format!(
            "单张图片大小（{} 字节）超过 16 MiB 限制",
            bytes.len()
        )));
    }
    let format = image::guess_format(&bytes)
        .map_err(|_| invalid("上游图片格式无效（无法识别图片文件头）"))?;
    let mime = match format {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::WebP => "image/webp",
        other => {
            return Err(invalid(format!(
                "上游图片格式为 {other:?}，目前仅支持 PNG、JPEG 或 WebP"
            )));
        }
    };
    if let Some(declared) = supplied_mime {
        let declared_norm = if declared.eq_ignore_ascii_case("image/jpg") {
            "image/jpeg"
        } else {
            declared
        };
        if !declared_norm.eq_ignore_ascii_case(mime) {
            return Err(invalid(format!(
                "上游图片声明类型（{declared}）与实际内容（{mime}）不一致"
            )));
        }
    }
    let size = bytes.len();
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| invalid("上游图片损坏或解码大小超过限制"))?;
    if u64::from(decoded.width()) * u64::from(decoded.height()) > 20_971_520 {
        return Err(invalid(format!(
            "上游图片像素数（{}x{}）超过 20,971,520 限制",
            decoded.width(),
            decoded.height()
        )));
    }
    let canonical = normalized.then(|| STANDARD.encode(&bytes));
    Ok((
        json!({"mime_type":mime,"bytes":size,"width":decoded.width(),"height":decoded.height()}),
        canonical,
    ))
}
fn numeric_usage(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| {
                    [
                        "input_tokens",
                        "output_tokens",
                        "total_tokens",
                        "input_tokens_details",
                        "output_tokens_details",
                        "cached_tokens",
                        "text_tokens",
                        "image_tokens",
                        "promptTokenCount",
                        "candidatesTokenCount",
                        "totalTokenCount",
                        "thoughtsTokenCount",
                        "cachedContentTokenCount",
                        "promptTokensDetails",
                        "candidatesTokensDetails",
                        "cacheTokensDetails",
                        "modality",
                        "tokenCount",
                    ]
                    .contains(&key.as_str())
                })
                .filter_map(|(key, value)| {
                    let safe = if key == "modality"
                        && matches!(value.as_str(), Some("TEXT" | "IMAGE" | "AUDIO" | "VIDEO"))
                    {
                        value.clone()
                    } else {
                        numeric_usage(value)
                    };
                    (!safe.is_null()).then(|| (key.clone(), safe))
                })
                .collect(),
        ),
        Value::Array(items) if items.len() <= 16 => Value::Array(
            items
                .iter()
                .map(numeric_usage)
                .filter(|v| !v.is_null())
                .collect(),
        ),
        Value::Number(number) if number.is_u64() => value.clone(),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_price_counts_units_once_with_fixed_point_rounding() {
        let config = ImageConfig {
            provider: "openai".into(),
            mode: ImageMode::Configured,
            price_micros: None,
            edit_price_micros: None,
            max_images: 4,
            editing: None,
            responses: None,
            conversation: None,
            variants: vec![ImageVariant {
                size: "1024x1024".into(),
                quality: "medium".into(),
                aspect_ratio: String::new(),
                price_micros: 101,
                edit_price_micros: None,
            }],
        };
        config.validate().unwrap();
        let plan = Plan {
            passthrough: false,
            provider: config.provider,
            requested: 3,
            protocol: "images",
            turn: 1,
            max_turns: 1,
            tool_model: None,
            operation: "generate",
            input_images: 0,
            mask: false,
            input_media: Vec::new(),
            variant: config.variants[0].clone(),
        };
        assert_eq!(plan.amount(3, 1_500_000).unwrap(), 455);
        assert_eq!(plan.amount(1, 1_500_000).unwrap(), 152);
        assert_eq!(plan.amount(0, 1_500_000).unwrap(), 0);
        assert!(plan.amount(4, 1_000_000).is_err());
        assert!(plan.amount(1, -1).is_err());
    }
    #[test]
    fn image_configuration_rejects_ambiguous_and_duplicate_prices() {
        let mut config = ImageConfig {
            provider: "gemini".into(),
            mode: ImageMode::Configured,
            price_micros: None,
            edit_price_micros: None,
            max_images: 1,
            editing: None,
            responses: None,
            conversation: None,
            variants: vec![ImageVariant {
                size: "1K".into(),
                quality: String::new(),
                aspect_ratio: "1:1".into(),
                price_micros: 1000,
                edit_price_micros: None,
            }],
        };
        config.validate().unwrap();
        config.variants.push(config.variants[0].clone());
        assert!(config.validate().is_err());
        config.variants.pop();
        config.max_images = 2;
        assert!(config.validate().is_err());
        config.provider = "openai".into();
        config.variants[0].size = "auto".into();
        assert!(config.validate().is_err());
    }
    #[test]
    fn image_gemini_resolution_checks_allow_native_pixel_rounding_and_wide_4k() {
        let mut variant = ImageVariant {
            size: "1K".into(),
            quality: String::new(),
            aspect_ratio: "16:9".into(),
            price_micros: 1,
            edit_price_micros: None,
        };
        assert!(validate_gemini_dimensions(&variant, &json!({"width":1376,"height":768})).is_ok());
        assert!(validate_gemini_dimensions(&variant, &json!({"width":64,"height":64})).is_err());
        variant.size = "4K".into();
        variant.aspect_ratio = "1:8".into();
        assert!(
            validate_gemini_dimensions(&variant, &json!({"width":1536,"height":12288})).is_ok()
        );
        assert!(validate_gemini_dimensions(&variant, &json!({"width":768,"height":6144})).is_err());
    }
    #[test]
    fn image_usage_retains_counts_without_arbitrary_strings() {
        let safe = numeric_usage(
            &json!({"input_tokens":3,"secret":"never persist","candidatesTokensDetails":[{"modality":"IMAGE","tokenCount":22}]}),
        );
        assert!(safe.get("secret").is_none());
        assert_eq!(safe["candidatesTokensDetails"][0]["tokenCount"], 22);
    }
}

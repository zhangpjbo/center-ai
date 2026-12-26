//! Native conversation constraints for priced image requests. No remote media or
//! arbitrary hosted tools are admitted under a per-image reservation.
use super::images::{ImageConfig, fields, unsupported};
use crate::error::{AppError, Result};
use serde_json::{Value, json};

pub(super) struct ResponsesInput {
    pub images: usize,
    pub edit: bool,
    pub size: String,
    pub quality: String,
}

fn text(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.len() <= 131072)
}

pub(super) fn responses(
    config: &ImageConfig,
    model_config: &Value,
    body: &mut Value,
) -> Result<ResponsesInput> {
    let mode = config
        .responses
        .as_ref()
        .ok_or_else(|| unsupported("模型尚未配置 Responses 生图工具"))?;
    if !config.passthrough() {
        fields(
            body,
            &[
                "model",
                "input",
                "instructions",
                "tools",
                "tool_choice",
                "max_tool_calls",
                "parallel_tool_calls",
                "previous_response_id",
                "stream",
                "store",
                "max_output_tokens",
            ],
        )?;
    }
    let previous = match body.get("previous_response_id") {
        None | Some(Value::Null) => false,
        Some(value)
            if value.as_str().is_some_and(|s| {
                !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
            }) =>
        {
            true
        }
        _ => return Err(AppError::bad_request("previous_response_id 无效")),
    };
    if previous && config.conversation.is_none() {
        return Err(unsupported("模型尚未开启图片对话"));
    }
    if body.get("instructions").is_some_and(|v| !text(v)) {
        return Err(AppError::bad_request(
            "instructions 须为非空文字且最多 128 KiB",
        ));
    }
    let mut images = 0;
    if !text(&body["input"]) {
        let messages = body["input"]
            .as_array()
            .filter(|v| v.len() == 1)
            .ok_or_else(|| unsupported("Responses 生图 input 须为文字或一条 user 消息"))?;
        let message = &messages[0];
        fields(message, &["role", "type", "content"])?;
        if message["role"] != "user" || message.get("type").is_some_and(|v| v != "message") {
            return Err(unsupported(
                "Responses 图片输入只接受 user 消息；续改请使用 previous_response_id",
            ));
        }
        let parts = message["content"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 8)
            .ok_or_else(|| AppError::bad_request("图片输入需要 content"))?;
        let mut has_text = false;
        for part in parts {
            match part["type"].as_str() {
                Some("input_text") => {
                    fields(part, &["type", "text"])?;
                    if !text(&part["text"]) {
                        return Err(AppError::bad_request("图片修改要求不能为空且最多 128 KiB"));
                    }
                    has_text = true;
                }
                Some("input_image") => {
                    fields(part, &["type", "image_url", "detail"])?;
                    if !part["image_url"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("data:image/"))
                        || part
                            .get("detail")
                            .is_some_and(|v| !matches!(v.as_str(), Some("auto" | "high" | "low")))
                    {
                        return Err(unsupported(
                            "图片仅支持内嵌 data URL 和 auto/high/low detail",
                        ));
                    }
                    images += 1;
                }
                _ => {
                    return Err(unsupported(
                        "Responses 图片输入只支持 input_text 和 input_image",
                    ));
                }
            }
        }
        if !has_text {
            return Err(AppError::bad_request("图片输入须包含文字要求"));
        }
    }
    let edit = previous || images > 0;
    let action = if edit { "edit" } else { "generate" };
    let tools = body["tools"]
        .as_array_mut()
        .filter(|v| v.len() == 1)
        .ok_or_else(|| unsupported("Responses 生图每轮仅允许一个 image_generation 工具"))?;
    let tool = &mut tools[0];
    if !config.passthrough() {
        fields(
            tool,
            &[
                "type",
                "model",
                "action",
                "size",
                "quality",
                "background",
                "output_format",
                "output_compression",
                "moderation",
            ],
        )?;
    }
    if config.passthrough()
        && ([
            "input_image_mask",
            "mask",
            "image",
            "images",
            "image_url",
            "file_id",
        ]
        .iter()
        .any(|key| tool.get(key).is_some())
            || tool.get("n").is_some_and(|value| value.as_u64() != Some(1)))
    {
        return Err(unsupported(
            "Responses 图片工具仅支持单张输出；参考图请通过 input_image 内嵌输入，遮罩使用 Images Edits",
        ));
    }
    if tool["type"] != "image_generation"
        || (!config.passthrough()
            && tool
                .get("model")
                .is_some_and(|v| v.as_str() != Some(&mode.tool_model)))
    {
        return Err(unsupported("图片工具型号须与模型定价配置一致"));
    }
    if tool
        .get("action")
        .is_some_and(|v| v != action && v != "auto")
    {
        return Err(unsupported("图片工具 action 与参考图或续改状态不一致"));
    }
    for (key, options) in [
        ("background", &["auto", "opaque", "transparent"][..]),
        ("output_format", &["png", "jpeg", "webp"][..]),
        ("moderation", &["auto", "low"][..]),
    ] {
        if tool
            .get(key)
            .is_some_and(|v| !v.as_str().is_some_and(|v| options.contains(&v)))
        {
            return Err(unsupported("图片工具选项无效"));
        }
    }
    if tool
        .get("output_compression")
        .is_some_and(|v| !v.as_u64().is_some_and(|n| n <= 100))
    {
        return Err(AppError::bad_request(
            "output_compression 须为 0–100 的整数",
        ));
    }
    let (size, quality) = if config.passthrough() {
        (
            super::image_passthrough::spec(tool, "size")?,
            super::image_passthrough::spec(tool, "quality")?,
        )
    } else {
        let default = config.variants.first().ok_or_else(AppError::internal)?;
        let size = super::images::parameter(tool, "size", &default.size)?;
        let quality = super::images::parameter(tool, "quality", &default.quality)?;
        tool["size"] = json!(size);
        tool["quality"] = json!(quality);
        tool["model"] = json!(mode.tool_model);
        tool["action"] = json!(action);
        (size, quality)
    };
    // Bound the hosted image operation even when all other parameters come from
    // the caller. Missing size/quality/model remain absent in passthrough mode.
    for (key, expected) in [
        ("max_tool_calls", json!(1)),
        ("parallel_tool_calls", json!(false)),
    ] {
        if body.get(key).is_some_and(|v| v != &expected) {
            return Err(unsupported("图片工具每轮仅支持一次调用且禁用并行"));
        }
        body[key] = expected;
    }
    if !config.passthrough() {
        for (key, expected) in [
            ("tool_choice", json!({"type":"image_generation"})),
            ("store", json!(true)),
        ] {
            if body.get(key).is_some_and(|v| v != &expected) {
                return Err(unsupported("图片工具必须强制调用并保留上游响应"));
            }
            body[key] = expected;
        }
    } else {
        if body.get("store").is_some_and(|v| !v.is_boolean()) {
            return Err(AppError::bad_request("store 须为布尔值"));
        }
        if body.get("tool_choice").is_some_and(|v| {
            v != "auto" && v != "required" && v != &json!({"type":"image_generation"})
        }) {
            return Err(unsupported(
                "图片工具 tool_choice 仅支持 auto、required 或 image_generation",
            ));
        }
    }
    let maximum = model_config["max_output_tokens"].as_u64().unwrap_or(4096);
    if body.get("max_output_tokens").is_some() || !config.passthrough() {
        let tokens = body
            .get("max_output_tokens")
            .map(Value::as_u64)
            .unwrap_or_else(|| {
                Some(
                    model_config["default_output_tokens"]
                        .as_u64()
                        .unwrap_or(maximum),
                )
            })
            .filter(|n| *n > 0 && *n <= maximum)
            .ok_or_else(|| AppError::bad_request("max_output_tokens 超出模型限制"))?;
        body["max_output_tokens"] = json!(tokens);
    }
    Ok(ResponsesInput {
        images,
        edit,
        size,
        quality,
    })
}

/// Count and validate all history parts without rewriting opaque signatures.
pub(super) fn gemini_contents(config: &ImageConfig, contents: &[Value]) -> Result<(usize, u8)> {
    let multi = contents.len() > 1;
    let turns = contents.len().div_ceil(2);
    if multi
        && config
            .conversation
            .as_ref()
            .is_none_or(|c| contents.len().is_multiple_of(2) || turns > usize::from(c.max_turns))
    {
        return Err(unsupported(
            "图片对话未开启、历史角色不完整或已达到轮数上限",
        ));
    }
    let mut images = 0;
    for (index, content) in contents.iter().enumerate() {
        fields(content, &["role", "parts"])?;
        let model = index % 2 == 1;
        let expected = if model { "model" } else { "user" };
        if (multi && content["role"] != expected)
            || (!multi && content.get("role").is_some_and(|v| v != "user"))
        {
            return Err(unsupported(
                "图片历史须以 user 开始、user/model 交替并以 user 结束",
            ));
        }
        let parts = content["parts"]
            .as_array()
            .filter(|p| !p.is_empty() && p.len() <= 32)
            .ok_or_else(|| AppError::bad_request("图片历史每条需要 1–32 个 parts"))?;
        let mut has_text = false;
        let mut has_image = false;
        for part in parts {
            if model {
                fields(part, &["text", "inlineData", "thought", "thoughtSignature"])?;
            } else {
                fields(part, &["text", "inlineData"])?;
            }
            if part.get("thought").is_some_and(|v| !v.is_boolean())
                || part.get("thoughtSignature").is_some_and(|v| {
                    !v.as_str()
                        .is_some_and(|s| !s.is_empty() && s.len() <= 65536)
                })
            {
                return Err(AppError::bad_request(
                    "图片历史 thought 或 thoughtSignature 无效",
                ));
            }
            if let Some(blob) = part.get("inlineData") {
                fields(blob, &["mimeType", "data"])?;
                if part.get("text").is_some() {
                    return Err(AppError::bad_request("一个 part 不能同时包含文字和图片"));
                }
                images += 1;
                has_image |= part["thought"] != true;
            } else if let Some(value) = part.get("text") {
                if !text(value) && !(model && value == "" && part.get("thoughtSignature").is_some())
                {
                    return Err(AppError::bad_request(
                        "图片历史文字不能为空且每段最多 128 KiB",
                    ));
                }
                has_text = true;
            } else if !model || part.get("thoughtSignature").is_none() {
                return Err(unsupported("图片历史只接受文字、图片或模型签名"));
            }
        }
        if model && !has_image {
            return Err(unsupported("每轮模型历史必须含完整图片"));
        }
        if !model && !has_text {
            return Err(AppError::bad_request("每轮 user 消息需要文字要求"));
        }
    }
    Ok((images, turns as u8))
}

//! Uniform per-image pricing with caller-supplied native parameters. Only fields
//! needed to bound execution, validate media and protect ownership are interpreted.
use super::{
    image_conversation,
    images::{
        ConversationConfig, EditingConfig, ImageConfig, ImageVariant, Plan, ResponsesConfig,
        fields, unsupported,
    },
    protocol::Protocol,
};
use crate::error::{AppError, Result};
use serde_json::Value;

pub(super) fn spec(body: &Value, key: &str) -> Result<String> {
    match body.get(key) {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
            .map(str::to_owned)
            .ok_or_else(|| AppError::bad_request("图片参数须为 1–128 字节字符串")),
    }
}

pub(super) fn prepare(
    config: &ImageConfig,
    model: &Value,
    entry: Protocol,
    body: &mut Value,
) -> Result<Plan> {
    if !matches!(
        (entry, config.provider.as_str()),
        (
            Protocol::Images | Protocol::ImageEdits | Protocol::Responses,
            "openai"
        ) | (Protocol::Gemini, "gemini")
    ) {
        return Err(unsupported("请使用对应供应商的原生生图接口"));
    }
    if body.get("stream").is_some_and(|v| v != false) {
        return Err(unsupported("生图目前仅支持非流式请求，请设置 stream=false"));
    }
    let mut effective = config.clone();
    effective.editing = Some(EditingConfig {
        max_input_images: 4,
        masks: entry == Protocol::ImageEdits,
    });
    effective.conversation = Some(ConversationConfig { max_turns: 4 });
    let (size, quality, aspect_ratio, requested, input_images, turn, editing, mask, tool_model) =
        match entry {
            Protocol::Responses => {
                if body.get("background").is_some_and(|v| v != false)
                    || body.get("conversation").is_some_and(|v| !v.is_null())
                    || body
                        .get("previous_response_id")
                        .is_some_and(|v| !v.is_null() && !v.is_string())
                {
                    return Err(unsupported(
                        "图片响应不支持后台任务或外部 conversation，请使用本平台 previous_response_id",
                    ));
                }
                let tool_model = body["tools"]
                    .as_array()
                    .and_then(|tools| tools.first())
                    .and_then(|tool| tool.get("model"));
                let tool_model = match tool_model {
                    None => None,
                    Some(value) => Some(
                        value
                            .as_str()
                            .filter(|s| {
                                !s.is_empty()
                                    && s.len() <= 200
                                    && s.bytes()
                                        .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b))
                            })
                            .ok_or_else(|| AppError::bad_request("图片工具型号无效"))?
                            .to_owned(),
                    ),
                };
                effective.responses = Some(ResponsesConfig {
                    tool_model: tool_model.clone().unwrap_or_default(),
                });
                let input = image_conversation::responses(&effective, model, body)?;
                (
                    input.size,
                    input.quality,
                    String::new(),
                    1,
                    input.images,
                    1,
                    input.edit,
                    false,
                    tool_model,
                )
            }
            Protocol::Images | Protocol::ImageEdits => {
                if !body["prompt"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 131072)
                {
                    return Err(AppError::bad_request("生图 prompt 必填且最多 128 KiB"));
                }
                if body.get("response_format").is_some_and(|v| v != "b64_json") {
                    return Err(unsupported("请使用 b64_json 图片结果；暂不支持 URL 结果"));
                }
                let count = body
                    .get("n")
                    .map_or(Some(1), Value::as_u64)
                    .filter(|n| *n >= 1 && *n <= u64::from(config.max_images))
                    .ok_or_else(|| AppError::bad_request("图片张数超出模型允许范围"))?
                    as u8;
                let editing = entry == Protocol::ImageEdits;
                let mut input_images = 0;
                let mask = body.get("mask").is_some();
                if body.get("image").is_some() {
                    return Err(unsupported(
                        "JSON 参考图请使用 images 数组；文件上传请使用 multipart",
                    ));
                }
                if editing {
                    let images = body["images"]
                        .as_array()
                        .filter(|items| !items.is_empty() && items.len() <= 4)
                        .ok_or_else(|| AppError::bad_request("编辑需要 1–4 张参考图"))?;
                    for image in images {
                        fields(image, &["image_url"])?;
                    }
                    input_images = images.len();
                    if mask {
                        fields(&body["mask"], &["image_url"])?;
                    }
                } else if body.get("images").is_some() || body.get("image").is_some() || mask {
                    return Err(unsupported("参考图请通过图片编辑接口提交"));
                }
                (
                    spec(body, "size")?,
                    spec(body, "quality")?,
                    String::new(),
                    count,
                    input_images,
                    1,
                    editing,
                    mask,
                    None,
                )
            }
            Protocol::Gemini => {
                if body.get("tools").is_some() || body.get("cachedContent").is_some() {
                    return Err(unsupported("图片统一价格不包含其他工具或外部缓存内容"));
                }
                let contents = body["contents"]
                    .as_array()
                    .filter(|items| !items.is_empty())
                    .ok_or_else(|| AppError::bad_request("Gemini 生图需要 contents"))?;
                let (images, turn) = image_conversation::gemini_contents(&effective, contents)?;
                if let Some(system) = body.get("systemInstruction") {
                    super::images::text_parts(system, false)?;
                }
                if let Some(generation) = body.get("generationConfig") {
                    if !generation.is_object()
                        || generation
                            .get("candidateCount")
                            .is_some_and(|v| v.as_u64() != Some(1))
                    {
                        return Err(unsupported("Gemini 生图每次只支持一个候选结果"));
                    }
                    if let Some(modalities) = generation.get("responseModalities")
                        && !modalities.as_array().is_some_and(|items| {
                            items.len() <= 2
                                && items.iter().any(|v| v == "IMAGE")
                                && items.iter().all(|v| v == "TEXT" || v == "IMAGE")
                                && (items.len() < 2 || items[0] != items[1])
                        })
                    {
                        return Err(unsupported(
                            "生图 responseModalities 须包含 IMAGE，仅支持不重复的 TEXT 和 IMAGE",
                        ));
                    }
                    if generation
                        .get("imageConfig")
                        .is_some_and(|v| !v.is_object())
                    {
                        return Err(AppError::bad_request("imageConfig 须为对象"));
                    }
                }
                let image = &body["generationConfig"]["imageConfig"];
                (
                    spec(image, "imageSize")?,
                    String::new(),
                    spec(image, "aspectRatio")?,
                    1,
                    images,
                    turn,
                    turn > 1 || images > 0,
                    false,
                    None,
                )
            }
            _ => return Err(unsupported("不支持该生图接口")),
        };
    if input_images > 4 {
        return Err(AppError::bad_request("参考图及历史图片合计最多四张"));
    }
    let price = config.price_micros.ok_or_else(AppError::internal)?;
    Ok(Plan {
        passthrough: true,
        provider: config.provider.clone(),
        requested,
        protocol: entry.as_str(),
        turn,
        max_turns: if matches!(entry, Protocol::Responses | Protocol::Gemini) {
            4
        } else {
            1
        },
        tool_model,
        operation: if editing { "edit" } else { "generate" },
        input_images: input_images as u8,
        mask,
        input_media: Vec::new(),
        variant: ImageVariant {
            size,
            quality,
            aspect_ratio,
            price_micros: if editing {
                config.edit_price_micros.unwrap_or(price)
            } else {
                price
            },
            edit_price_micros: Some(config.edit_price_micros.unwrap_or(price)),
        },
    })
}

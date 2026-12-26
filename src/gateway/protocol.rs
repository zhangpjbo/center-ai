//! Lossless native forwarding and explicitly bounded cross-protocol adapters.
//! Protocol details and capability boundaries are documented in docs/protocols.md.

use crate::error::{AppError, Result};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Chat,
    Images,
    ImageEdits,
    Responses,
    Messages,
    Gemini,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Images => "images",
            Self::ImageEdits => "image_edits",
            Self::Chat => "chat",
            Self::Responses => "responses",
            Self::Messages => "messages",
            Self::Gemini => "gemini",
        }
    }
}

impl std::str::FromStr for Protocol {
    type Err = AppError;
    fn from_str(value: &str) -> Result<Self> {
        match value {
            "images" => Ok(Self::Images),
            "image_edits" => Ok(Self::ImageEdits),
            "chat" | "openai" => Ok(Self::Chat),
            "responses" => Ok(Self::Responses),
            "messages" | "anthropic" => Ok(Self::Messages),
            "gemini" => Ok(Self::Gemini),
            _ => Err(AppError::bad_request("未知上游协议")),
        }
    }
}

/// Each input token is in exactly one bucket. Output includes billed reasoning.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

impl Usage {
    pub fn total_input(self) -> u64 {
        self.input_tokens
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }
}

fn unsupported(feature: &str) -> AppError {
    AppError::new(
        StatusCode::BAD_REQUEST,
        "unsupported_protocol_feature",
        format!("当前跨协议路由不支持 {feature}；请使用具备该能力的原生渠道"),
    )
}

fn malformed() -> AppError {
    AppError::new(
        StatusCode::BAD_GATEWAY,
        "invalid_upstream_response",
        "上游返回了无效或无法保真转换的协议数据",
    )
}

fn object(value: &Value) -> Result<&Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| AppError::bad_request("请求必须是 JSON 对象"))
}

fn check_fields(value: &Value, supported: &[&str]) -> Result<()> {
    for (key, value) in object(value)? {
        if !supported.contains(&key.as_str()) && !value.is_null() {
            return Err(unsupported(key));
        }
    }
    Ok(())
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .ok_or_else(|| AppError::bad_request(format!("{key} 必须是字符串")))
}

fn count(value: &Value, key: &str) -> Option<u64> {
    value.get(key)?.as_u64()
}

fn optional_count(value: &Value, key: &str) -> Option<u64> {
    match value.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(value) => value.as_u64(),
    }
}

/// Returns None for absent/incomplete/contradictory usage instead of inventing it.
pub fn extract_usage(protocol: Protocol, body: &Value) -> Option<Usage> {
    match protocol {
        Protocol::Images | Protocol::ImageEdits => None,
        Protocol::Chat | Protocol::Responses => {
            let usage = body.get("usage")?;
            let (input_key, output_key, details_key) = if protocol == Protocol::Chat {
                (
                    "prompt_tokens",
                    "completion_tokens",
                    "prompt_tokens_details",
                )
            } else {
                ("input_tokens", "output_tokens", "input_tokens_details")
            };
            let total_input = count(usage, input_key)?;
            let output_tokens = count(usage, output_key)?;
            let details = &usage[details_key];
            let cache_read_tokens = optional_count(details, "cached_tokens")?;
            let cache_write_tokens = optional_count(details, "cache_write_tokens")?;
            Some(Usage {
                input_tokens: total_input
                    .checked_sub(cache_read_tokens)?
                    .checked_sub(cache_write_tokens)?,
                output_tokens,
                cache_read_tokens,
                cache_write_tokens,
            })
        }
        Protocol::Messages => {
            let usage = body.get("usage")?;
            Some(Usage {
                input_tokens: count(usage, "input_tokens")?,
                output_tokens: count(usage, "output_tokens")?,
                cache_read_tokens: optional_count(usage, "cache_read_input_tokens")?,
                cache_write_tokens: optional_count(usage, "cache_creation_input_tokens")?,
            })
        }
        Protocol::Gemini => {
            let usage = body.get("usageMetadata")?;
            let cache_read_tokens = optional_count(usage, "cachedContentTokenCount")?;
            Some(Usage {
                input_tokens: count(usage, "promptTokenCount")?
                    .checked_sub(cache_read_tokens)?
                    .checked_add(optional_count(usage, "toolUsePromptTokenCount")?)?,
                output_tokens: count(usage, "candidatesTokenCount")?
                    .checked_add(optional_count(usage, "thoughtsTokenCount")?)?,
                cache_read_tokens,
                cache_write_tokens: 0,
            })
        }
    }
}

fn usage_json(protocol: Protocol, usage: Usage) -> Value {
    match protocol {
        Protocol::Images | Protocol::ImageEdits => Value::Null,
        Protocol::Chat => json!({
            "prompt_tokens": usage.total_input(), "completion_tokens": usage.output_tokens,
            "total_tokens": usage.total_input().saturating_add(usage.output_tokens),
            "prompt_tokens_details": {"cached_tokens": usage.cache_read_tokens, "cache_write_tokens": usage.cache_write_tokens}
        }),
        Protocol::Responses => json!({
            "input_tokens": usage.total_input(), "output_tokens": usage.output_tokens,
            "total_tokens": usage.total_input().saturating_add(usage.output_tokens),
            "input_tokens_details": {"cached_tokens": usage.cache_read_tokens, "cache_write_tokens": usage.cache_write_tokens}
        }),
        Protocol::Messages => json!({
            "input_tokens": usage.input_tokens, "output_tokens": usage.output_tokens,
            "cache_read_input_tokens": usage.cache_read_tokens, "cache_creation_input_tokens": usage.cache_write_tokens
        }),
        Protocol::Gemini => json!({
            "promptTokenCount": usage.total_input(), "candidatesTokenCount": usage.output_tokens,
            "cachedContentTokenCount": usage.cache_read_tokens,
            "totalTokenCount": usage.total_input().saturating_add(usage.output_tokens)
        }),
    }
}

/// Native bodies retain all fields; cross-protocol bodies accept only mapped fields.
pub fn prepare_request(
    entry: Protocol,
    upstream: Protocol,
    mut body: Value,
    upstream_model: &str,
) -> Result<Value> {
    object(&body)?;
    if entry != upstream
        && (matches!(entry, Protocol::Images | Protocol::ImageEdits)
            || matches!(upstream, Protocol::Images | Protocol::ImageEdits))
    {
        return Err(unsupported("cross-provider image generation"));
    }
    if entry == upstream {
        if upstream == Protocol::Gemini {
            if let Some(obj) = body.as_object_mut() {
                obj.remove("model");
                obj.remove("stream");
            }
        } else {
            body["model"] = json!(upstream_model);
        }
        return Ok(body);
    }
    let chat = request_to_chat(entry, &body)?;
    request_from_chat(upstream, chat, upstream_model)
}

const CHAT_REQUEST_FIELDS: &[&str] = &[
    "model",
    "messages",
    "stream",
    "stream_options",
    "max_tokens",
    "max_completion_tokens",
    "temperature",
    "top_p",
    "stop",
    "tools",
    "tool_choice",
    "parallel_tool_calls",
    "n",
];

fn request_to_chat(protocol: Protocol, body: &Value) -> Result<Value> {
    if protocol == Protocol::Chat {
        check_fields(body, CHAT_REQUEST_FIELDS)?;
        if body
            .get("n")
            .and_then(Value::as_u64)
            .is_some_and(|n| n != 1)
        {
            return Err(unsupported("n != 1"));
        }
        if let Some(options) = body.get("stream_options") {
            check_fields(options, &["include_usage"])?;
        }
        return Ok(body.clone());
    }
    let mut result = json!({"messages": [], "stream": body["stream"].as_bool().unwrap_or(false)});
    let mut messages = Vec::new();
    match protocol {
        Protocol::Images | Protocol::ImageEdits => {
            return Err(unsupported("Images conversion or streaming"));
        }
        Protocol::Messages => {
            check_fields(
                body,
                &[
                    "model",
                    "messages",
                    "system",
                    "max_tokens",
                    "stream",
                    "temperature",
                    "top_p",
                    "stop_sequences",
                    "tools",
                    "tool_choice",
                ],
            )?;
            if let Some(system) = body.get("system") {
                messages.push(json!({"role":"system", "content": anthropic_text(system)?}));
            }
            for message in body["messages"]
                .as_array()
                .ok_or_else(|| AppError::bad_request("messages 必须是数组"))?
            {
                check_fields(message, &["role", "content"])?;
                let role = string(message, "role")?;
                if !matches!(role, "user" | "assistant") {
                    return Err(unsupported("message role"));
                }
                if message["content"].is_string() {
                    messages.push(json!({"role":role,"content":message["content"]}));
                    continue;
                }
                let mut content = Vec::new();
                let mut calls = Vec::new();
                for part in message["content"]
                    .as_array()
                    .ok_or_else(|| AppError::bad_request("content 必须是字符串或数组"))?
                {
                    match part["type"].as_str() {
                        Some("text") => {
                            check_fields(part, &["type", "text"])?;
                            content.push(json!({"type":"text","text":string(part,"text")?}));
                        }
                        Some("image") => content.push(anthropic_image_to_chat(part)?),
                        Some("tool_use") if role == "assistant" => {
                            check_fields(part, &["type", "id", "name", "input"])?;
                            if !part["input"].is_object() {
                                return Err(AppError::bad_request("tool input 必须是对象"));
                            }
                            calls.push(json!({"id":string(part,"id")?,"type":"function","function":{"name":string(part,"name")?,"arguments":part["input"].to_string()}}));
                        }
                        Some("tool_result") if role == "user" => {
                            check_fields(part, &["type", "tool_use_id", "content", "is_error"])?;
                            let mut content = anthropic_text(&part["content"])?;
                            if part["is_error"].as_bool() == Some(true) {
                                content = format!("Tool error: {content}");
                            }
                            messages.push(json!({"role":"tool","tool_call_id":string(part,"tool_use_id")?,"content":content}));
                        }
                        _ => return Err(unsupported("Anthropic content block")),
                    }
                }
                if !content.is_empty() || !calls.is_empty() {
                    let mut out = json!({"role":role,"content":content});
                    if !calls.is_empty() {
                        out["tool_calls"] = json!(calls);
                    }
                    messages.push(out);
                }
            }
            if let Some(tools) = body.get("tools") {
                let mut converted = Vec::new();
                for tool in tools
                    .as_array()
                    .ok_or_else(|| AppError::bad_request("tools 必须是数组"))?
                {
                    check_fields(tool, &["name", "description", "input_schema"])?;
                    converted.push(json!({"type":"function","function":{"name":string(tool,"name")?,"description":tool.get("description").cloned().unwrap_or(json!("")),"parameters":tool["input_schema"]}}));
                }
                result["tools"] = json!(converted);
            }
            if let Some(choice) = body.get("tool_choice") {
                check_fields(choice, &["type", "name", "disable_parallel_tool_use"])?;
                result["tool_choice"] = match choice["type"].as_str() {
                    Some("auto") => json!("auto"),
                    Some("any") => json!("required"),
                    Some("none") => json!("none"),
                    Some("tool") => {
                        json!({"type":"function","function":{"name":string(choice,"name")?}})
                    }
                    _ => return Err(unsupported("tool_choice")),
                };
                if choice["disable_parallel_tool_use"].as_bool() == Some(true) {
                    result["parallel_tool_calls"] = json!(false);
                }
            }
            copy_fields(
                body,
                &mut result,
                &[
                    ("max_tokens", "max_tokens"),
                    ("temperature", "temperature"),
                    ("top_p", "top_p"),
                    ("stop_sequences", "stop"),
                ],
            );
        }
        Protocol::Responses => {
            check_fields(
                body,
                &[
                    "model",
                    "input",
                    "instructions",
                    "stream",
                    "max_output_tokens",
                    "temperature",
                    "top_p",
                    "tools",
                    "tool_choice",
                    "parallel_tool_calls",
                    "store",
                ],
            )?;
            if body["store"].as_bool() == Some(true) {
                return Err(unsupported("stored Responses on a non-Responses upstream"));
            }
            if let Some(instructions) = body.get("instructions").filter(|v| !v.is_null()) {
                if !instructions.is_string() {
                    return Err(AppError::bad_request("instructions 必须是字符串"));
                }
                messages.push(json!({"role":"system","content":instructions}));
            }
            if let Some(text) = body["input"].as_str() {
                messages.push(json!({"role":"user","content":text}));
            } else {
                for item in body["input"]
                    .as_array()
                    .ok_or_else(|| AppError::bad_request("input 必须是字符串或数组"))?
                {
                    match item["type"].as_str().unwrap_or("message") {
                        "message" => {
                            check_fields(item, &["type", "role", "content", "id", "status"])?;
                            let role = string(item, "role")?;
                            if !matches!(role, "user" | "assistant" | "system" | "developer") {
                                return Err(unsupported("Responses message role"));
                            }
                            let content = if item["content"].is_string() {
                                item["content"].clone()
                            } else {
                                let mut parts = Vec::new();
                                for part in item["content"].as_array().ok_or_else(|| {
                                    AppError::bad_request("message content 必须是数组")
                                })? {
                                    match part["type"].as_str() {
                                        Some("input_text" | "output_text") => {
                                            check_fields(part, &["type", "text", "annotations"])?;
                                            if part.get("annotations").is_some_and(|v| {
                                                v.as_array().is_none_or(|a| !a.is_empty())
                                            }) {
                                                return Err(unsupported("output annotations"));
                                            }
                                            parts.push(
                                                json!({"type":"text","text":string(part,"text")?}),
                                            );
                                        }
                                        Some("input_image") => {
                                            check_fields(part, &["type", "image_url", "detail"])?;
                                            parts.push(json!({"type":"image_url","image_url":{"url":string(part,"image_url")?,"detail":part.get("detail").cloned().unwrap_or(json!("auto"))}}));
                                        }
                                        _ => return Err(unsupported("Responses input content")),
                                    }
                                }
                                json!(parts)
                            };
                            messages.push(json!({"role":role,"content":content}));
                        }
                        "function_call" => {
                            check_fields(
                                item,
                                &["type", "id", "call_id", "name", "arguments", "status"],
                            )?;
                            messages.push(json!({"role":"assistant","content":null,"tool_calls":[{"id":string(item,"call_id")?,"type":"function","function":{"name":string(item,"name")?,"arguments":string(item,"arguments")?}}]}));
                        }
                        "function_call_output" => {
                            check_fields(item, &["type", "id", "call_id", "output", "status"])?;
                            messages.push(json!({"role":"tool","tool_call_id":string(item,"call_id")?,"content":string(item,"output")?}));
                        }
                        _ => {
                            return Err(unsupported(
                                "Responses opaque, stateful or hosted-tool input item",
                            ));
                        }
                    }
                }
            }
            if let Some(tools) = body.get("tools") {
                let mut converted = Vec::new();
                for tool in tools
                    .as_array()
                    .ok_or_else(|| AppError::bad_request("tools 必须是数组"))?
                {
                    check_fields(
                        tool,
                        &["type", "name", "description", "parameters", "strict"],
                    )?;
                    if tool["type"] != "function" {
                        return Err(unsupported("Responses hosted/custom tools"));
                    }
                    let mut function = tool.clone();
                    if let Some(obj) = function.as_object_mut() {
                        obj.remove("type");
                    }
                    converted.push(json!({"type":"function","function":function}));
                }
                result["tools"] = json!(converted);
            }
            if let Some(choice) = body.get("tool_choice") {
                result["tool_choice"] = if choice.is_string() {
                    choice.clone()
                } else {
                    check_fields(choice, &["type", "name"])?;
                    if choice["type"] != "function" {
                        return Err(unsupported("tool_choice"));
                    }
                    json!({"type":"function","function":{"name":string(choice,"name")?}})
                };
            }
            copy_fields(
                body,
                &mut result,
                &[
                    ("max_output_tokens", "max_tokens"),
                    ("temperature", "temperature"),
                    ("top_p", "top_p"),
                    ("parallel_tool_calls", "parallel_tool_calls"),
                ],
            );
        }
        Protocol::Gemini => {
            check_fields(
                body,
                &[
                    "model",
                    "contents",
                    "systemInstruction",
                    "generationConfig",
                    "tools",
                    "toolConfig",
                    "stream",
                ],
            )?;
            let mut pending_calls = BTreeMap::<String, Vec<String>>::new();
            if let Some(system) = body.get("systemInstruction") {
                messages.push(json!({"role":"system","content":gemini_text(&system["parts"])?}));
            }
            for item in body["contents"]
                .as_array()
                .ok_or_else(|| AppError::bad_request("contents 必须是数组"))?
            {
                check_fields(item, &["role", "parts"])?;
                let role = match item["role"].as_str() {
                    Some("model") => "assistant",
                    Some("user") | None => "user",
                    _ => return Err(unsupported("Gemini role")),
                };
                let mut parts = Vec::new();
                let mut calls = Vec::new();
                for part in item["parts"]
                    .as_array()
                    .ok_or_else(|| AppError::bad_request("parts 必须是数组"))?
                {
                    check_fields(
                        part,
                        &["text", "inlineData", "functionCall", "functionResponse"],
                    )?;
                    if let Some(text) = part.get("text") {
                        parts.push(json!({"type":"text","text":text}));
                    } else if let Some(blob) = part.get("inlineData") {
                        parts.push(json!({"type":"image_url","image_url":{"url":format!("data:{};base64,{}",string(blob,"mimeType")?,string(blob,"data")?)}}));
                    } else if let Some(call) = part.get("functionCall") {
                        let name = string(call, "name")?;
                        let id = call["id"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
                        pending_calls
                            .entry(name.to_owned())
                            .or_default()
                            .push(id.clone());
                        let args = call.get("args").cloned().unwrap_or(json!({}));
                        if !args.is_object() {
                            return Err(AppError::bad_request("工具参数必须是对象"));
                        }
                        calls.push(json!({"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}}));
                    } else if let Some(response) = part.get("functionResponse") {
                        let name = string(response, "name")?;
                        let id = if let Some(id) = response["id"].as_str() {
                            id.to_owned()
                        } else {
                            let ids = pending_calls
                                .get_mut(name)
                                .filter(|ids| ids.len() == 1)
                                .ok_or_else(|| {
                                    unsupported("ambiguous Gemini function response without id")
                                })?;
                            ids.remove(0)
                        };
                        messages.push(json!({"role":"tool","tool_call_id":id,"name":name,"content":response["response"].to_string()}));
                    } else {
                        return Err(unsupported("Gemini part"));
                    }
                }
                if !parts.is_empty() || !calls.is_empty() {
                    let mut out = json!({"role":role,"content":parts});
                    if !calls.is_empty() {
                        out["tool_calls"] = json!(calls);
                    }
                    messages.push(out);
                }
            }
            if let Some(config) = body.get("generationConfig") {
                check_fields(
                    config,
                    &[
                        "maxOutputTokens",
                        "temperature",
                        "topP",
                        "stopSequences",
                        "candidateCount",
                    ],
                )?;
                if config["candidateCount"].as_u64().is_some_and(|n| n != 1) {
                    return Err(unsupported("candidateCount != 1"));
                }
                copy_fields(
                    config,
                    &mut result,
                    &[
                        ("maxOutputTokens", "max_tokens"),
                        ("temperature", "temperature"),
                        ("topP", "top_p"),
                        ("stopSequences", "stop"),
                    ],
                );
            }
            if let Some(tools) = body.get("tools") {
                let mut converted = Vec::new();
                for tool in tools
                    .as_array()
                    .ok_or_else(|| AppError::bad_request("tools 必须是数组"))?
                {
                    check_fields(tool, &["functionDeclarations"])?;
                    for declaration in tool["functionDeclarations"]
                        .as_array()
                        .ok_or_else(|| AppError::bad_request("functionDeclarations 必须是数组"))?
                    {
                        converted.push(json!({"type":"function","function":declaration}));
                    }
                }
                result["tools"] = json!(converted);
            }
            if let Some(config) = body.get("toolConfig") {
                check_fields(config, &["functionCallingConfig"])?;
                let choice = &config["functionCallingConfig"];
                check_fields(choice, &["mode", "allowedFunctionNames"])?;
                let names = choice["allowedFunctionNames"].as_array();
                result["tool_choice"] = if let Some(names) = names.filter(|v| !v.is_empty()) {
                    if names.len() != 1 {
                        return Err(unsupported("multiple allowedFunctionNames"));
                    }
                    json!({"type":"function","function":{"name":names[0]}})
                } else {
                    match choice["mode"].as_str() {
                        Some("AUTO") => json!("auto"),
                        Some("ANY") => json!("required"),
                        Some("NONE") => json!("none"),
                        _ => return Err(unsupported("Gemini tool mode")),
                    }
                };
            }
        }
        Protocol::Chat => unreachable!(),
    }
    result["messages"] = json!(messages);
    Ok(result)
}

fn copy_fields(source: &Value, target: &mut Value, fields: &[(&str, &str)]) {
    for (from, to) in fields {
        if let Some(value) = source.get(*from).filter(|v| !v.is_null()) {
            target[*to] = value.clone();
        }
    }
}

fn anthropic_text(value: &Value) -> Result<String> {
    if let Some(s) = value.as_str() {
        return Ok(s.to_owned());
    }
    let mut out = String::new();
    for part in value
        .as_array()
        .ok_or_else(|| AppError::bad_request("文本块必须是字符串或数组"))?
    {
        check_fields(part, &["type", "text"])?;
        if part["type"] != "text" {
            return Err(unsupported("non-text system/tool result"));
        }
        out.push_str(string(part, "text")?);
    }
    Ok(out)
}

fn gemini_text(parts: &Value) -> Result<String> {
    let mut out = String::new();
    for part in parts
        .as_array()
        .ok_or_else(|| AppError::bad_request("parts 必须是数组"))?
    {
        check_fields(part, &["text"])?;
        out.push_str(string(part, "text")?);
    }
    Ok(out)
}

fn anthropic_image_to_chat(part: &Value) -> Result<Value> {
    check_fields(part, &["type", "source"])?;
    let source = &part["source"];
    let url = match source["type"].as_str() {
        Some("base64") => format!(
            "data:{};base64,{}",
            string(source, "media_type")?,
            string(source, "data")?
        ),
        Some("url") => string(source, "url")?.to_owned(),
        _ => return Err(unsupported("image source")),
    };
    Ok(json!({"type":"image_url","image_url":{"url":url}}))
}

fn image_source(part: &Value, target: Protocol) -> Result<Value> {
    check_fields(part, &["type", "image_url"])?;
    let image = &part["image_url"];
    check_fields(image, &["url", "detail"])?;
    if image["detail"].as_str().is_some_and(|v| v != "auto") {
        return Err(unsupported("image detail"));
    }
    let url = string(image, "url")?;
    if let Some(data) = url.strip_prefix("data:") {
        let (mime, data) = data
            .split_once(";base64,")
            .ok_or_else(|| AppError::bad_request("图片 data URL 格式无效"))?;
        if !mime.starts_with("image/") {
            return Err(unsupported("non-image inline data"));
        }
        return Ok(if target == Protocol::Messages {
            json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
        } else {
            json!({"inlineData":{"mimeType":mime,"data":data}})
        });
    }
    if target == Protocol::Messages {
        return Ok(json!({"type":"image","source":{"type":"url","url":url}}));
    }
    Err(unsupported("external image URL for Gemini"))
}

fn chat_parts(content: &Value) -> Result<Vec<Value>> {
    if content.is_null() {
        return Ok(Vec::new());
    }
    if let Some(text) = content.as_str() {
        return Ok(vec![json!({"type":"text","text":text})]);
    }
    let parts = content
        .as_array()
        .ok_or_else(|| AppError::bad_request("content 必须是字符串或数组"))?;
    for part in parts {
        match part["type"].as_str() {
            Some("text") => {
                check_fields(part, &["type", "text"])?;
                string(part, "text")?;
            }
            Some("image_url") => {}
            _ => return Err(unsupported("chat content part")),
        }
    }
    Ok(parts.clone())
}

fn request_from_chat(protocol: Protocol, mut chat: Value, model: &str) -> Result<Value> {
    if protocol == Protocol::Chat {
        chat["model"] = json!(model);
        return Ok(chat);
    }
    check_fields(&chat, CHAT_REQUEST_FIELDS)?;
    let messages = chat["messages"]
        .as_array()
        .ok_or_else(|| AppError::bad_request("messages 必须是数组"))?;
    let mut out = json!({"model":model,"stream":chat["stream"].as_bool().unwrap_or(false)});
    let mut converted = Vec::new();
    let mut systems = Vec::new();
    let mut tool_names = BTreeMap::<String, String>::new();
    for message in messages {
        check_fields(
            message,
            &["role", "content", "tool_calls", "tool_call_id", "name"],
        )?;
        let role = string(message, "role")?;
        if matches!(role, "system" | "developer") {
            let mut text = String::new();
            for part in chat_parts(&message["content"])? {
                if part["type"] != "text" {
                    return Err(unsupported("non-text system instruction"));
                }
                text.push_str(string(&part, "text")?);
            }
            systems.push(text);
            continue;
        }
        if role == "tool" {
            let id = string(message, "tool_call_id")?;
            let content = if let Some(text) = message["content"].as_str() {
                text.to_owned()
            } else {
                let mut text = String::new();
                for part in chat_parts(&message["content"])? {
                    if part["type"] != "text" {
                        return Err(unsupported("non-text tool result"));
                    }
                    text.push_str(string(&part, "text")?);
                }
                text
            };
            match protocol{
                Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
                Protocol::Messages=>converted.push(json!({"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":content}]})),
                Protocol::Responses=>converted.push(json!({"type":"function_call_output","call_id":id,"output":content})),
                Protocol::Gemini=>{
                    let name=message["name"].as_str().map(str::to_owned).or_else(||tool_names.get(id).cloned()).ok_or_else(||AppError::bad_request("Gemini 工具结果需要前置工具调用或名称"))?;
                    let response=serde_json::from_str::<Value>(&content).ok().filter(Value::is_object).unwrap_or_else(||json!({"output":content}));
                    converted.push(json!({"role":"user","parts":[{"functionResponse":{"id":id,"name":name,"response":response}}]}));
                }
                Protocol::Chat=>unreachable!(),
            }
            continue;
        }
        if !matches!(role, "user" | "assistant") {
            return Err(unsupported("chat role"));
        }
        let mut content = Vec::new();
        for part in chat_parts(&message["content"])? {
            content.push(match protocol{
                Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
                Protocol::Messages=>if part["type"]=="text"{part}else{image_source(&part,protocol)?},
                Protocol::Gemini=>if part["type"]=="text"{json!({"text":part["text"]})}else{image_source(&part,protocol)?},
                Protocol::Responses=>if part["type"]=="text"{
                    if role=="assistant"{json!({"type":"output_text","text":part["text"],"annotations":[]})}else{json!({"type":"input_text","text":part["text"]})}
                }else{json!({"type":"input_image","image_url":part["image_url"]["url"],"detail":part["image_url"].get("detail").cloned().unwrap_or(json!("auto"))})},
                Protocol::Chat=>unreachable!(),
            });
        }
        if protocol == Protocol::Responses && !content.is_empty() {
            converted.push(json!({"role":role,"content":content}));
            content = Vec::new();
        }
        if let Some(calls) = message.get("tool_calls").filter(|v| !v.is_null()) {
            if role != "assistant" {
                return Err(AppError::bad_request("只有 assistant 消息可以包含工具调用"));
            }
            for call in calls
                .as_array()
                .ok_or_else(|| AppError::bad_request("tool_calls 必须是数组"))?
            {
                check_fields(call, &["id", "type", "function"])?;
                if call["type"] != "function" {
                    return Err(unsupported("non-function tool call"));
                }
                let function = &call["function"];
                check_fields(function, &["name", "arguments"])?;
                let id = string(call, "id")?;
                let name = string(function, "name")?;
                let args = string(function, "arguments")?;
                let arguments: Value = serde_json::from_str(args)
                    .map_err(|_| AppError::bad_request("工具参数必须是有效 JSON"))?;
                if !arguments.is_object() {
                    return Err(AppError::bad_request("工具参数必须是 JSON 对象"));
                }
                tool_names.insert(id.to_owned(), name.to_owned());
                match protocol {
                    Protocol::Images | Protocol::ImageEdits => {
                        return Err(unsupported("Images conversion or streaming"));
                    }
                    Protocol::Messages => content
                        .push(json!({"type":"tool_use","id":id,"name":name,"input":arguments})),
                    Protocol::Gemini => {
                        content.push(json!({"functionCall":{"id":id,"name":name,"args":arguments}}))
                    }
                    Protocol::Responses => converted.push(
                        json!({"type":"function_call","call_id":id,"name":name,"arguments":args}),
                    ),
                    Protocol::Chat => unreachable!(),
                }
            }
        }
        if protocol != Protocol::Responses {
            converted.push(if protocol == Protocol::Messages {
                json!({"role":role,"content":content})
            } else {
                json!({"role":if role=="assistant"{"model"}else{"user"},"parts":content})
            });
        }
    }
    let cap = chat
        .get("max_completion_tokens")
        .or_else(|| chat.get("max_tokens"))
        .cloned();
    match protocol {
        Protocol::Images | Protocol::ImageEdits => {
            return Err(unsupported("Images conversion or streaming"));
        }
        Protocol::Messages => {
            out["messages"] = json!(converted);
            out["max_tokens"] = cap.unwrap_or(json!(4096));
            if !systems.is_empty() {
                out["system"] = json!(systems.join("\n\n"));
            }
            copy_fields(
                &chat,
                &mut out,
                &[("temperature", "temperature"), ("top_p", "top_p")],
            );
            if let Some(stop) = chat.get("stop").filter(|v| !v.is_null()) {
                out["stop_sequences"] = if stop.is_string() {
                    json!([stop])
                } else {
                    stop.clone()
                };
            }
        }
        Protocol::Responses => {
            if chat.get("stop").is_some_and(|v| !v.is_null()) {
                return Err(unsupported("stop sequences for Responses"));
            }
            out["input"] = json!(converted);
            out["store"] = json!(false);
            if let Some(cap) = cap {
                out["max_output_tokens"] = cap;
            }
            if !systems.is_empty() {
                out["instructions"] = json!(systems.join("\n\n"));
            }
            copy_fields(
                &chat,
                &mut out,
                &[
                    ("temperature", "temperature"),
                    ("top_p", "top_p"),
                    ("parallel_tool_calls", "parallel_tool_calls"),
                ],
            );
        }
        Protocol::Gemini => {
            if chat["parallel_tool_calls"].as_bool() == Some(false) {
                return Err(unsupported("disable parallel Gemini tool calls"));
            }
            out = json!({"contents":converted});
            if !systems.is_empty() {
                out["systemInstruction"] = json!({"parts":[{"text":systems.join("\n\n")}]});
            }
            let mut config = json!({});
            if let Some(cap) = cap {
                config["maxOutputTokens"] = cap;
            }
            copy_fields(
                &chat,
                &mut config,
                &[("temperature", "temperature"), ("top_p", "topP")],
            );
            if let Some(stop) = chat.get("stop").filter(|v| !v.is_null()) {
                config["stopSequences"] = if stop.is_string() {
                    json!([stop])
                } else {
                    stop.clone()
                };
            }
            if config.as_object().is_some_and(|o| !o.is_empty()) {
                out["generationConfig"] = config;
            }
        }
        Protocol::Chat => unreachable!(),
    }
    if let Some(tools) = chat.get("tools") {
        let mut converted_tools = Vec::new();
        for tool in tools
            .as_array()
            .ok_or_else(|| AppError::bad_request("tools 必须是数组"))?
        {
            check_fields(tool, &["type", "function"])?;
            if tool["type"] != "function" {
                return Err(unsupported("non-function tool"));
            }
            let function = &tool["function"];
            check_fields(function, &["name", "description", "parameters", "strict"])?;
            if protocol != Protocol::Responses && function["strict"].as_bool() == Some(true) {
                return Err(unsupported("strict function schema"));
            }
            let name = string(function, "name")?;
            let schema = function
                .get("parameters")
                .cloned()
                .unwrap_or(json!({"type":"object","properties":{}}));
            let description = function.get("description").cloned().unwrap_or(json!(""));
            converted_tools.push(match protocol{
                Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
                Protocol::Messages=>json!({"name":name,"description":description,"input_schema":schema}),
                Protocol::Gemini=>json!({"name":name,"description":description,"parameters":schema}),
                Protocol::Responses=>{let mut value=json!({"type":"function","name":name,"description":description,"parameters":schema});if let Some(strict)=function.get("strict"){value["strict"]=strict.clone();}value}
                Protocol::Chat=>unreachable!(),
            });
        }
        out["tools"] = if protocol == Protocol::Gemini {
            json!([{"functionDeclarations":converted_tools}])
        } else {
            json!(converted_tools)
        };
    }
    if let Some(choice) = chat.get("tool_choice").filter(|v| !v.is_null()) {
        let kind = choice.as_str().unwrap_or("function");
        let name = if kind == "function" {
            check_fields(choice, &["type", "function"])?;
            if choice["type"] != "function" {
                return Err(unsupported("tool_choice"));
            }
            Some(string(&choice["function"], "name")?)
        } else {
            None
        };
        match protocol {
            Protocol::Images | Protocol::ImageEdits => {
                return Err(unsupported("Images conversion or streaming"));
            }
            Protocol::Messages => {
                out["tool_choice"] = match kind {
                    "auto" => json!({"type":"auto"}),
                    "required" => json!({"type":"any"}),
                    "none" => json!({"type":"none"}),
                    "function" => json!({"type":"tool","name":name}),
                    _ => return Err(unsupported("tool_choice")),
                };
            }
            Protocol::Responses => {
                out["tool_choice"] = if kind == "function" {
                    json!({"type":"function","name":name})
                } else {
                    choice.clone()
                }
            }
            Protocol::Gemini => {
                let mode = match kind {
                    "auto" => "AUTO",
                    "none" => "NONE",
                    "required" | "function" => "ANY",
                    _ => return Err(unsupported("tool_choice")),
                };
                let mut config = json!({"mode":mode});
                if let Some(name) = name {
                    config["allowedFunctionNames"] = json!([name]);
                }
                out["toolConfig"] = json!({"functionCallingConfig":config});
            }
            Protocol::Chat => unreachable!(),
        }
    }
    if protocol == Protocol::Messages && chat["parallel_tool_calls"].as_bool() == Some(false) {
        if out.get("tool_choice").is_none() {
            out["tool_choice"] = json!({"type":"auto"});
        }
        out["tool_choice"]["disable_parallel_tool_use"] = json!(true);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct Completion {
    text: String,
    calls: Vec<Call>,
    finish: String,
    usage: Option<Usage>,
}

fn completed_to_chat(protocol: Protocol, body: &Value) -> Result<Completion> {
    let mut result = Completion {
        usage: extract_usage(protocol, body),
        finish: "stop".to_owned(),
        ..Completion::default()
    };
    if body.get("error").is_some_and(|v| !v.is_null()) {
        return Err(malformed());
    }
    match protocol {
        Protocol::Images | Protocol::ImageEdits => {
            return Err(unsupported("Images conversion or streaming"));
        }
        Protocol::Chat => {
            let choices = body["choices"].as_array().ok_or_else(malformed)?;
            if choices.len() != 1 {
                return Err(malformed());
            }
            let choice = &choices[0];
            let message = &choice["message"];
            if message["refusal"].is_string() || message.get("audio").is_some_and(|v| !v.is_null())
            {
                return Err(malformed());
            }
            if let Some(content) = message["content"].as_str() {
                result.text = content.to_owned();
            } else if !message["content"].is_null() {
                return Err(malformed());
            }
            if let Some(calls) = message["tool_calls"].as_array() {
                for call in calls {
                    if call["type"] != "function" {
                        return Err(malformed());
                    }
                    result.calls.push(Call {
                        id: response_string(call, "id")?,
                        name: response_string(&call["function"], "name")?,
                        arguments: response_string(&call["function"], "arguments")?,
                    });
                }
            }
            result.finish = choice["finish_reason"]
                .as_str()
                .unwrap_or("stop")
                .to_owned();
        }
        Protocol::Messages => {
            for part in body["content"].as_array().ok_or_else(malformed)? {
                match part["type"].as_str() {
                    Some("text") => result.text.push_str(&response_string(part, "text")?),
                    Some("tool_use") => {
                        if !part["input"].is_object() {
                            return Err(malformed());
                        }
                        result.calls.push(Call {
                            id: response_string(part, "id")?,
                            name: response_string(part, "name")?,
                            arguments: part["input"].to_string(),
                        });
                    }
                    _ => return Err(malformed()),
                }
            }
            result.finish = match body["stop_reason"].as_str() {
                Some("tool_use") => "tool_calls",
                Some("max_tokens") => "length",
                Some("end_turn" | "stop_sequence") => "stop",
                _ => return Err(malformed()),
            }
            .to_owned();
        }
        Protocol::Responses => {
            if !matches!(body["status"].as_str(), Some("completed" | "incomplete")) {
                return Err(malformed());
            }
            for item in body["output"].as_array().ok_or_else(malformed)? {
                match item["type"].as_str() {
                    Some("message") => {
                        for part in item["content"].as_array().ok_or_else(malformed)? {
                            if part["type"] != "output_text" {
                                return Err(malformed());
                            }
                            if part["annotations"]
                                .as_array()
                                .is_some_and(|a| !a.is_empty())
                            {
                                return Err(malformed());
                            }
                            result.text.push_str(&response_string(part, "text")?);
                        }
                    }
                    Some("function_call") => result.calls.push(Call {
                        id: response_string(item, "call_id")?,
                        name: response_string(item, "name")?,
                        arguments: response_string(item, "arguments")?,
                    }),
                    _ => return Err(malformed()),
                }
            }
            if body["status"] == "incomplete" {
                result.finish = if body["incomplete_details"]["reason"] == "max_output_tokens" {
                    "length"
                } else {
                    "content_filter"
                }
                .to_owned();
            } else if !result.calls.is_empty() {
                result.finish = "tool_calls".to_owned();
            }
        }
        Protocol::Gemini => {
            let candidates = body["candidates"].as_array().ok_or_else(malformed)?;
            if candidates.len() != 1 {
                return Err(malformed());
            }
            let candidate = &candidates[0];
            for part in candidate["content"]["parts"]
                .as_array()
                .ok_or_else(malformed)?
            {
                if part.get("thoughtSignature").is_some() || part["thought"].as_bool() == Some(true)
                {
                    return Err(malformed());
                }
                if let Some(text) = part["text"].as_str() {
                    result.text.push_str(text);
                } else if let Some(call) = part.get("functionCall") {
                    if !call["args"].is_object() {
                        return Err(malformed());
                    }
                    result.calls.push(Call {
                        id: call["id"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple())),
                        name: response_string(call, "name")?,
                        arguments: call["args"].to_string(),
                    });
                } else {
                    return Err(malformed());
                }
            }
            result.finish = match candidate["finishReason"].as_str() {
                Some("STOP") => {
                    if result.calls.is_empty() {
                        "stop"
                    } else {
                        "tool_calls"
                    }
                }
                Some("MAX_TOKENS") => "length",
                Some("SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT") => {
                    "content_filter"
                }
                _ => return Err(malformed()),
            }
            .to_owned();
        }
    }
    for call in &result.calls {
        let parsed: Value = serde_json::from_str(&call.arguments).map_err(|_| malformed())?;
        if !parsed.is_object() {
            return Err(malformed());
        }
    }
    Ok(result)
}

fn response_string(value: &Value, key: &str) -> Result<String> {
    value[key].as_str().map(str::to_owned).ok_or_else(malformed)
}

pub fn translate_response(
    entry: Protocol,
    upstream: Protocol,
    mut body: Value,
    public_model: &str,
) -> Result<Value> {
    if entry != upstream
        && (matches!(entry, Protocol::Images | Protocol::ImageEdits)
            || matches!(upstream, Protocol::Images | Protocol::ImageEdits))
    {
        return Err(unsupported("cross-provider image generation"));
    }
    if entry == upstream {
        if !body.is_object() {
            return Err(malformed());
        }
        body[if entry == Protocol::Gemini {
            "modelVersion"
        } else {
            "model"
        }] = json!(public_model);
        return Ok(body);
    }
    let completion = completed_to_chat(upstream, &body)?;
    completion_body(
        entry,
        &completion,
        public_model,
        &format!("relay_{}", uuid::Uuid::new_v4().simple()),
    )
}

fn completion_body(protocol: Protocol, c: &Completion, model: &str, id: &str) -> Result<Value> {
    let usage = c
        .usage
        .map(|u| usage_json(protocol, u))
        .unwrap_or(Value::Null);
    match protocol {
        Protocol::Images | Protocol::ImageEdits => {
            Err(unsupported("Images conversion or streaming"))
        }
        Protocol::Chat => {
            let mut message = json!({"role":"assistant","content":if c.text.is_empty()&&!c.calls.is_empty(){Value::Null}else{json!(c.text)}});
            if !c.calls.is_empty() {
                message["tool_calls"]=json!(c.calls.iter().map(|call|json!({"id":call.id,"type":"function","function":{"name":call.name,"arguments":call.arguments}})).collect::<Vec<_>>());
            }
            Ok(
                json!({"id":id,"object":"chat.completion","created":chrono::Utc::now().timestamp(),"model":model,"choices":[{"index":0,"message":message,"finish_reason":c.finish}],"usage":usage}),
            )
        }
        Protocol::Messages => {
            let mut content = Vec::new();
            if !c.text.is_empty() {
                content.push(json!({"type":"text","text":c.text}));
            }
            for call in &c.calls {
                let input: Value =
                    serde_json::from_str(&call.arguments).map_err(|_| malformed())?;
                content
                    .push(json!({"type":"tool_use","id":call.id,"name":call.name,"input":input}));
            }
            let stop = match c.finish.as_str() {
                "length" => "max_tokens",
                "tool_calls" => "tool_use",
                "stop" => "end_turn",
                _ => return Err(malformed()),
            };
            Ok(
                json!({"id":id,"type":"message","role":"assistant","model":model,"content":content,"stop_reason":stop,"stop_sequence":null,"usage":usage}),
            )
        }
        Protocol::Responses => {
            let mut output = Vec::new();
            if !c.text.is_empty() || c.calls.is_empty() {
                output.push(json!({"id":format!("msg_{id}"),"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":c.text,"annotations":[]}]}));
            }
            for (i, call) in c.calls.iter().enumerate() {
                output.push(json!({"id":format!("fc_{id}_{i}"),"type":"function_call","call_id":call.id,"name":call.name,"arguments":call.arguments,"status":"completed"}));
            }
            let incomplete = matches!(c.finish.as_str(), "length" | "content_filter");
            Ok(
                json!({"id":id,"object":"response","created_at":chrono::Utc::now().timestamp(),"model":model,"status":if incomplete{"incomplete"}else{"completed"},"error":null,"incomplete_details":if incomplete{json!({"reason":if c.finish=="length"{"max_output_tokens"}else{"content_filter"}})}else{Value::Null},"output":output,"usage":usage,"parallel_tool_calls":true,"store":false}),
            )
        }
        Protocol::Gemini => {
            let mut parts = Vec::new();
            if !c.text.is_empty() {
                parts.push(json!({"text":c.text}));
            }
            for call in &c.calls {
                let args: Value = serde_json::from_str(&call.arguments).map_err(|_| malformed())?;
                parts.push(json!({"functionCall":{"id":call.id,"name":call.name,"args":args}}));
            }
            Ok(
                json!({"responseId":id,"modelVersion":model,"candidates":[{"index":0,"content":{"role":"model","parts":parts},"finishReason":match c.finish.as_str(){"length"=>"MAX_TOKENS","content_filter"=>"SAFETY",_=>"STOP"}}],"usageMetadata":usage}),
            )
        }
    }
}

const MAX_FRAME: usize = 1024 * 1024;
const MAX_ACCUMULATED: usize = 16 * 1024 * 1024;

struct SseFrame {
    raw: Vec<u8>,
    fields: Vec<String>,
    event: Option<String>,
    data: Option<String>,
}

impl SseFrame {
    fn parse(raw: Vec<u8>) -> Result<Self> {
        let text = std::str::from_utf8(&raw).map_err(|_| malformed())?;
        let mut fields = Vec::new();
        let mut event = None;
        let mut data = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            if let Some(value) = line.strip_prefix("data:") {
                data.push(value.strip_prefix(' ').unwrap_or(value).to_owned());
            } else if line == "data" {
                data.push(String::new());
            } else {
                if let Some(value) = line.strip_prefix("event:") {
                    event = Some(value.trim_start().to_owned());
                }
                fields.push(line.to_owned());
            }
        }
        Ok(Self {
            raw,
            fields,
            event,
            data: if data.is_empty() {
                None
            } else {
                Some(data.join("\n"))
            },
        })
    }
    fn with_json(&self, value: &Value) -> Vec<u8> {
        let mut out = self.fields.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("data: ");
        out.push_str(&value.to_string());
        out.push_str("\n\n");
        out.into_bytes()
    }
}

#[derive(Clone, Debug)]
struct StreamTool {
    id: String,
    name: String,
    arguments: String,
    output_index: usize,
    block_index: usize,
    started: bool,
    done: bool,
}

/// Incremental SSE translator. push never waits for the complete response.
/// The caller must propagate downstream backpressure and call finish at EOF.
pub struct StreamTranslator {
    entry: Protocol,
    upstream: Protocol,
    model: String,
    id: String,
    native_response_id: Option<String>,
    terminal_reason: Option<String>,
    created: i64,
    pending: Vec<u8>,
    started: bool,
    terminal: bool,
    gemini_finished: bool,
    failed: bool,
    error_sample: Option<String>,
    usage: Option<Usage>,
    final_usage: bool,
    raw_usage: Map<String, Value>,
    text: String,
    tools: BTreeMap<usize, StreamTool>,
    next_output: usize,
    next_block: usize,
    text_output: Option<usize>,
    text_block: Option<usize>,
    sequence: u64,
    finish_reason: String,
}

impl StreamTranslator {
    pub fn new(entry: Protocol, upstream: Protocol, public_model: &str) -> Self {
        Self {
            entry,
            upstream,
            model: public_model.to_owned(),
            id: format!("resp_relay_{}", uuid::Uuid::new_v4().simple()),
            native_response_id: None,
            terminal_reason: None,
            created: chrono::Utc::now().timestamp(),
            pending: Vec::new(),
            started: false,
            terminal: false,
            gemini_finished: false,
            failed: false,
            error_sample: None,
            usage: None,
            final_usage: false,
            raw_usage: Map::new(),
            text: String::new(),
            tools: BTreeMap::new(),
            next_output: 0,
            next_block: 0,
            text_output: None,
            text_block: None,
            sequence: 0,
            finish_reason: "stop".to_owned(),
        }
    }

    pub fn usage(&self) -> Option<Usage> {
        self.usage.filter(|_| self.final_usage)
    }
    pub fn is_terminal(&self) -> bool {
        self.terminal
    }
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// The gateway may match configured error rules against this in-memory
    /// sample. It must redact the sample before persistence or client output.
    pub fn error_sample(&self) -> Option<&str> {
        self.error_sample.as_deref()
    }

    pub fn failure_frame(&mut self, message: &str) -> Vec<u8> {
        let error =
            json!({"type":"upstream_error","code":"upstream_stream_error","message":message});
        match self.entry {
            Protocol::Messages => self.event("error",json!({"type":"error","error":error})),
            Protocol::Responses => self.event("error",json!({"type":"error","code":"upstream_stream_error","message":message,"param":null})),
            Protocol::Gemini => self.event("",json!({"error":{"code":502,"status":"UNAVAILABLE","message":message}})),
            _ => self.event("",json!({"error":error})),
        }
    }

    /// Only a native Responses upstream/client pair owns an upstream response ID.
    /// Converted response IDs are deliberately not eligible for stateful routing.
    pub fn response_id(&self) -> Option<&str> {
        self.native_response_id.as_deref()
    }

    /// stop/tool_calls/length for converted streams; provider termination reason
    /// for native streams, or error/truncated for unsuccessful transport.
    pub fn terminal_reason(&self) -> Option<&str> {
        self.terminal_reason.as_deref()
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>> {
        if matches!(self.entry, Protocol::Images | Protocol::ImageEdits)
            || matches!(self.upstream, Protocol::Images | Protocol::ImageEdits)
        {
            return Err(unsupported("streamed image generation"));
        }
        self.pending.extend_from_slice(chunk);
        let mut output = Vec::new();
        loop {
            let lf = self
                .pending
                .windows(2)
                .position(|w| w == b"\n\n")
                .map(|p| (p, 2));
            let crlf = self
                .pending
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .map(|p| (p, 4));
            let boundary = match (lf, crlf) {
                (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
                (a, None) => a,
                (None, b) => b,
            };
            let Some((position, width)) = boundary else {
                break;
            };
            if position > MAX_FRAME {
                return Err(malformed());
            }
            let raw = self.pending.drain(..position + width).collect::<Vec<_>>();
            let frame = SseFrame::parse(raw)?;
            self.frame(frame, &mut output)?;
        }
        if self.pending.len() > MAX_FRAME {
            return Err(malformed());
        }
        Ok(output)
    }

    /// A truncated stream is a failure even if HTTP ended cleanly.
    pub fn finish(&mut self) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        // Gemini may send usageMetadata in a separate chunk after finishReason.
        // Its clean HTTP EOF, unlike OpenAI's [DONE], closes the response.
        if self.upstream == Protocol::Gemini && self.gemini_finished && !self.terminal {
            if self.pending.iter().any(|b| !b.is_ascii_whitespace()) {
                return Err(malformed());
            }
            if self.entry == self.upstream {
                self.terminal = true;
            } else {
                self.end(&mut out)?;
            }
        }
        if self.pending.iter().any(|b| !b.is_ascii_whitespace()) || !self.terminal {
            self.failed = true;
            self.terminal_reason = Some("truncated".to_owned());
            return Err(AppError::new(
                StatusCode::BAD_GATEWAY,
                "upstream_stream_truncated",
                "上游流在协议终止事件前结束",
            ));
        }
        self.pending.clear();
        Ok(out)
    }

    fn frame(&mut self, frame: SseFrame, out: &mut Vec<Vec<u8>>) -> Result<()> {
        let Some(data) = frame.data.as_deref() else {
            if self.entry == self.upstream {
                out.push(frame.raw);
            }
            return Ok(());
        };
        if data == "[DONE]" {
            if self.upstream != Protocol::Chat {
                return Err(malformed());
            }
            if self.entry == self.upstream {
                self.terminal = true;
                self.terminal_reason = Some(self.finish_reason.clone());
                out.push(frame.raw);
            } else if !self.terminal {
                self.end(out)?;
            }
            return Ok(());
        }
        let mut value: Value = serde_json::from_str(data).map_err(|_| malformed())?;
        if !value.is_object() {
            return Err(malformed());
        }
        self.observe_usage(&value);
        if self.entry == self.upstream {
            let id = match self.upstream {
                Protocol::Images | Protocol::ImageEdits => {
                    return Err(unsupported("Images conversion or streaming"));
                }
                Protocol::Chat => value["id"].as_str(),
                Protocol::Responses => value["response"]["id"].as_str(),
                Protocol::Messages => value["message"]["id"].as_str(),
                Protocol::Gemini => value["responseId"].as_str(),
            };
            if let Some(id) = id {
                self.id = id.to_owned();
                if self.entry == Protocol::Responses {
                    if self
                        .native_response_id
                        .as_ref()
                        .is_some_and(|known| known != id)
                    {
                        return Err(malformed());
                    }
                    self.native_response_id = Some(id.to_owned());
                }
            }
        }
        let event = value["type"]
            .as_str()
            .or(frame.event.as_deref())
            .unwrap_or("")
            .to_owned();
        let error = event == "error"
            || event == "response.failed"
            || value.get("error").is_some_and(|e| !e.is_null());
        if error {
            self.error_sample = Some(if data.len() <= 65536 {
                data.to_owned()
            } else {
                "上游错误事件超过大小限制".into()
            });
            return self.stream_error(out);
        }
        if self.entry == self.upstream {
            match self.upstream {
                Protocol::Images | Protocol::ImageEdits => {
                    return Err(unsupported("Images conversion or streaming"));
                }
                Protocol::Chat => {
                    if let Some(reason) = value["choices"]
                        .as_array()
                        .and_then(|items| items.first())
                        .and_then(|item| item["finish_reason"].as_str())
                    {
                        self.finish_reason = reason.to_owned();
                    }
                }
                Protocol::Messages => {
                    if let Some(reason) = value["delta"]["stop_reason"].as_str() {
                        self.finish_reason = reason.to_owned();
                    }
                    if event == "message_stop" {
                        self.terminal_reason = Some(self.finish_reason.clone());
                    }
                }
                Protocol::Responses => {
                    if event == "response.completed" {
                        self.terminal_reason = Some("completed".to_owned());
                    }
                    if event == "response.incomplete" {
                        self.terminal_reason = Some(
                            value["response"]["incomplete_details"]["reason"]
                                .as_str()
                                .unwrap_or("incomplete")
                                .to_owned(),
                        );
                    }
                }
                Protocol::Gemini => {
                    if let Some(reason) = value["candidates"]
                        .as_array()
                        .and_then(|items| items.first())
                        .and_then(|item| item["finishReason"].as_str())
                    {
                        self.terminal_reason = Some(reason.to_owned());
                        self.gemini_finished = true;
                    }
                }
            }
            if value.get("model").is_some() {
                value["model"] = json!(self.model);
            }
            if value.get("modelVersion").is_some() {
                value["modelVersion"] = json!(self.model);
            }
            for nested in ["response", "message"] {
                if value[nested].get("model").is_some() {
                    value[nested]["model"] = json!(self.model);
                }
            }
            self.terminal |= match self.upstream {
                Protocol::Images | Protocol::ImageEdits => {
                    return Err(unsupported("Images conversion or streaming"));
                }
                Protocol::Chat => false,
                Protocol::Messages => event == "message_stop",
                Protocol::Responses => {
                    matches!(event.as_str(), "response.completed" | "response.incomplete")
                }
                Protocol::Gemini => false,
            };
            out.push(frame.with_json(&value));
            return Ok(());
        }
        if self.terminal {
            return Ok(());
        }
        match self.upstream {
            Protocol::Images | Protocol::ImageEdits => {
                Err(unsupported("Images conversion or streaming"))
            }
            Protocol::Chat => self.chat_event(&value, out),
            Protocol::Messages => self.messages_event(&event, &value, out),
            Protocol::Responses => self.responses_event(&event, &value, out),
            Protocol::Gemini => self.gemini_event(&value, out),
        }
    }

    fn observe_usage(&mut self, value: &Value) {
        let usage = match self.upstream {
            Protocol::Responses => extract_usage(self.upstream, &value["response"]),
            Protocol::Messages => {
                let fragment = if value["type"] == "message_start" {
                    &value["message"]["usage"]
                } else {
                    &value["usage"]
                };
                if let Some(fragment) = fragment.as_object() {
                    for (key, value) in fragment {
                        self.raw_usage.insert(key.clone(), value.clone());
                    }
                }
                extract_usage(self.upstream, &json!({"usage":self.raw_usage}))
            }
            _ => extract_usage(self.upstream, value),
        };
        let final_frame = match self.upstream {
            Protocol::Images | Protocol::ImageEdits => false,
            Protocol::Chat => value["choices"].as_array().is_some_and(|choices| {
                choices.is_empty() || choices.iter().any(|c| c["finish_reason"].is_string())
            }),
            Protocol::Responses => matches!(
                value["type"].as_str(),
                Some("response.completed" | "response.incomplete")
            ),
            Protocol::Messages => {
                value["type"] == "message_delta" && value["delta"]["stop_reason"].is_string()
            }
            Protocol::Gemini => {
                value["candidates"].as_array().is_some_and(|candidates| {
                    candidates.iter().any(|c| c["finishReason"].is_string())
                }) || (self.gemini_finished && value.get("usageMetadata").is_some())
            }
        };
        if final_frame {
            self.final_usage = true;
            self.usage = if self.upstream == Protocol::Messages
                && !value["usage"]["output_tokens"].is_u64()
            {
                None
            } else {
                usage
            };
        } else if !self.final_usage && usage.is_some() {
            self.usage = usage;
        }
    }

    fn chat_event(&mut self, value: &Value, out: &mut Vec<Vec<u8>>) -> Result<()> {
        let choices = value["choices"].as_array().ok_or_else(malformed)?;
        if choices.is_empty() {
            return Ok(());
        }
        if choices.len() != 1 || choices[0]["index"].as_u64().is_some_and(|i| i != 0) {
            return Err(malformed());
        }
        let choice = &choices[0];
        let delta = &choice["delta"];
        for key in ["refusal", "reasoning", "reasoning_content", "audio"] {
            if delta
                .get(key)
                .is_some_and(|v| !v.is_null() && v != &json!(""))
            {
                return Err(malformed());
            }
        }
        if let Some(text) = delta["content"].as_str() {
            self.text_delta(text, out)?;
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for call in calls {
                let index = call["index"].as_u64().ok_or_else(malformed)? as usize;
                if index > 1024 {
                    return Err(malformed());
                }
                self.tool_delta(
                    index,
                    call["id"].as_str(),
                    call["function"]["name"].as_str(),
                    call["function"]["arguments"].as_str().unwrap_or(""),
                    out,
                )?;
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = reason.to_owned();
        }
        Ok(())
    }

    fn messages_event(&mut self, event: &str, value: &Value, out: &mut Vec<Vec<u8>>) -> Result<()> {
        match event {
            "message_start" | "ping" => {}
            "content_block_start" => {
                let index = value["index"].as_u64().ok_or_else(malformed)? as usize;
                let block = &value["content_block"];
                match block["type"].as_str() {
                    Some("text") => {
                        if let Some(text) = block["text"].as_str()
                            && !text.is_empty()
                        {
                            self.text_delta(text, out)?;
                        }
                    }
                    Some("tool_use") => {
                        self.tool_delta(
                            index,
                            block["id"].as_str(),
                            block["name"].as_str(),
                            "",
                            out,
                        )?;
                        if block["input"].as_object().is_some_and(|o| !o.is_empty()) {
                            self.tool_delta(index, None, None, &block["input"].to_string(), out)?;
                        }
                    }
                    _ => return Err(malformed()),
                }
            }
            "content_block_delta" => {
                let index = value["index"].as_u64().ok_or_else(malformed)? as usize;
                match value["delta"]["type"].as_str() {
                    Some("text_delta") => self
                        .text_delta(value["delta"]["text"].as_str().ok_or_else(malformed)?, out)?,
                    Some("input_json_delta") => self.tool_delta(
                        index,
                        None,
                        None,
                        value["delta"]["partial_json"]
                            .as_str()
                            .ok_or_else(malformed)?,
                        out,
                    )?,
                    _ => return Err(malformed()),
                }
            }
            "content_block_stop" => {
                let index = value["index"].as_u64().ok_or_else(malformed)? as usize;
                if self.tools.contains_key(&index) {
                    self.tool_done(index, out)?;
                }
            }
            "message_delta" => {
                if let Some(reason) = value["delta"]["stop_reason"].as_str() {
                    self.finish_reason = match reason {
                        "end_turn" | "stop_sequence" => "stop",
                        "max_tokens" => "length",
                        "tool_use" => "tool_calls",
                        _ => return Err(malformed()),
                    }
                    .to_owned();
                }
            }
            "message_stop" => self.end(out)?,
            _ => return Err(malformed()),
        }
        Ok(())
    }

    fn responses_event(
        &mut self,
        event: &str,
        value: &Value,
        out: &mut Vec<Vec<u8>>,
    ) -> Result<()> {
        match event {
            "response.created" | "response.in_progress" => {}
            "response.output_item.added" => match value["item"]["type"].as_str() {
                Some("message") => {}
                Some("function_call") => {
                    let index = value["output_index"].as_u64().ok_or_else(malformed)? as usize;
                    self.tool_delta(
                        index,
                        value["item"]["call_id"].as_str(),
                        value["item"]["name"].as_str(),
                        value["item"]["arguments"].as_str().unwrap_or(""),
                        out,
                    )?;
                }
                _ => return Err(malformed()),
            },
            "response.content_part.added" | "response.content_part.done" => {
                if value["part"]["type"] != "output_text"
                    || value["part"]["annotations"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty())
                {
                    return Err(malformed());
                }
            }
            "response.output_text.delta" => {
                self.text_delta(value["delta"].as_str().ok_or_else(malformed)?, out)?
            }
            "response.output_text.done" => {}
            "response.function_call_arguments.delta" => {
                let index = value["output_index"].as_u64().ok_or_else(malformed)? as usize;
                self.tool_delta(
                    index,
                    None,
                    None,
                    value["delta"].as_str().ok_or_else(malformed)?,
                    out,
                )?;
            }
            "response.function_call_arguments.done" => {
                let index = value["output_index"].as_u64().ok_or_else(malformed)? as usize;
                if let Some(arguments) = value["arguments"].as_str() {
                    let tool = self.tools.get(&index).ok_or_else(malformed)?;
                    if tool.arguments != arguments {
                        return Err(malformed());
                    }
                }
                self.tool_done(index, out)?;
            }
            "response.output_item.done" => match value["item"]["type"].as_str() {
                Some("message") => {}
                Some("function_call") => {
                    let index = value["output_index"].as_u64().ok_or_else(malformed)? as usize;
                    self.tool_done(index, out)?;
                }
                _ => return Err(malformed()),
            },
            "response.completed" => self.end(out)?,
            "response.incomplete" => {
                self.finish_reason =
                    if value["response"]["incomplete_details"]["reason"] == "max_output_tokens" {
                        "length"
                    } else {
                        "content_filter"
                    }
                    .to_owned();
                self.end(out)?;
            }
            _ => return Err(malformed()),
        }
        Ok(())
    }

    fn gemini_event(&mut self, value: &Value, out: &mut Vec<Vec<u8>>) -> Result<()> {
        if value["promptFeedback"].get("blockReason").is_some() {
            self.error_sample = Some("Gemini promptFeedback blocked the request".into());
            return self.stream_error(out);
        }
        let Some(candidates) = value["candidates"].as_array() else {
            if value.get("usageMetadata").is_some() {
                return Ok(());
            }
            return Err(malformed());
        };
        if candidates.is_empty() {
            return Ok(());
        }
        if candidates.len() != 1 {
            return Err(malformed());
        }
        let candidate = &candidates[0];
        if self.gemini_finished && candidate.get("content").is_some() {
            return Err(malformed());
        }
        if let Some(parts) = candidate["content"]["parts"].as_array() {
            for part in parts {
                if part.get("thoughtSignature").is_some() || part["thought"].as_bool() == Some(true)
                {
                    return Err(malformed());
                }
                if let Some(text) = part["text"].as_str() {
                    self.text_delta(text, out)?;
                } else if let Some(call) = part.get("functionCall") {
                    if !call["args"].is_object() {
                        return Err(malformed());
                    }
                    let index = self.tools.len();
                    let id = call["id"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
                    self.tool_delta(
                        index,
                        Some(&id),
                        call["name"].as_str(),
                        &call["args"].to_string(),
                        out,
                    )?;
                    self.tool_done(index, out)?;
                } else {
                    return Err(malformed());
                }
            }
        }
        if let Some(reason) = candidate["finishReason"].as_str() {
            self.finish_reason = match reason {
                "STOP" => "stop",
                "MAX_TOKENS" => "length",
                "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" => "content_filter",
                _ => return Err(malformed()),
            }
            .to_owned();
            self.gemini_finished = true;
        }
        Ok(())
    }

    fn event(&mut self, kind: &str, mut value: Value) -> Vec<u8> {
        if self.entry == Protocol::Responses {
            value["sequence_number"] = json!(self.sequence);
            self.sequence += 1;
        }
        if kind.is_empty() {
            format!("data: {value}\n\n").into_bytes()
        } else {
            format!("event: {kind}\ndata: {value}\n\n").into_bytes()
        }
    }

    fn chat_chunk(&mut self, delta: Value, finish: Value) -> Vec<u8> {
        self.event("",json!({"id":self.id,"object":"chat.completion.chunk","created":self.created,"model":self.model,"choices":[{"index":0,"delta":delta,"finish_reason":finish}]}))
    }

    fn start(&mut self, out: &mut Vec<Vec<u8>>) {
        if self.started {
            return;
        }
        self.started = true;
        match self.entry {
            Protocol::Images | Protocol::ImageEdits => {}
            Protocol::Chat => {
                out.push(self.chat_chunk(json!({"role":"assistant","content":""}), Value::Null))
            }
            Protocol::Responses => {
                let response = json!({"id":self.id,"object":"response","created_at":self.created,"model":self.model,"status":"in_progress","output":[],"usage":null,"error":null});
                out.push(self.event(
                    "response.created",
                    json!({"type":"response.created","response":response}),
                ));
                out.push(self.event(
                    "response.in_progress",
                    json!({"type":"response.in_progress","response":response}),
                ));
            }
            Protocol::Messages => {
                let usage = usage_json(Protocol::Messages, self.usage.unwrap_or_default());
                out.push(self.event("message_start",json!({"type":"message_start","message":{"id":self.id,"type":"message","role":"assistant","content":[],"model":self.model,"stop_reason":null,"stop_sequence":null,"usage":usage}})));
            }
            Protocol::Gemini => {}
        }
    }

    fn text_delta(&mut self, text: &str, out: &mut Vec<Vec<u8>>) -> Result<()> {
        if self.text.len().saturating_add(text.len()) > MAX_ACCUMULATED {
            return Err(malformed());
        }
        self.start(out);
        self.text.push_str(text);
        match self.entry{
            Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
            Protocol::Chat=>out.push(self.chat_chunk(json!({"content":text}),Value::Null)),
            Protocol::Messages=>{
                let index=match self.text_block{Some(index)=>index,None=>{
                    let index=self.next_block;self.next_block+=1;self.text_block=Some(index);
                    out.push(self.event("content_block_start",json!({"type":"content_block_start","index":index,"content_block":{"type":"text","text":""}})));index
                }};
                out.push(self.event("content_block_delta",json!({"type":"content_block_delta","index":index,"delta":{"type":"text_delta","text":text}})));
            }
            Protocol::Responses=>{
                let index=match self.text_output{Some(index)=>index,None=>{
                    let index=self.next_output;self.next_output+=1;self.text_output=Some(index);
                    out.push(self.event("response.output_item.added",json!({"type":"response.output_item.added","output_index":index,"item":{"id":format!("msg_{}",self.id),"type":"message","role":"assistant","status":"in_progress","content":[]}})));
                    out.push(self.event("response.content_part.added",json!({"type":"response.content_part.added","item_id":format!("msg_{}",self.id),"output_index":index,"content_index":0,"part":{"type":"output_text","text":"","annotations":[]}})));index
                }};
                out.push(self.event("response.output_text.delta",json!({"type":"response.output_text.delta","item_id":format!("msg_{}",self.id),"output_index":index,"content_index":0,"delta":text})));
            }
            Protocol::Gemini=>out.push(self.event("",json!({"responseId":self.id,"modelVersion":self.model,"candidates":[{"index":0,"content":{"role":"model","parts":[{"text":text}]}}]}))),
        }
        Ok(())
    }

    fn close_text_block(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(index) = self.text_block.take() {
            out.push(self.event(
                "content_block_stop",
                json!({"type":"content_block_stop","index":index}),
            ));
        }
    }

    fn tool_delta(
        &mut self,
        index: usize,
        id: Option<&str>,
        name: Option<&str>,
        delta: &str,
        out: &mut Vec<Vec<u8>>,
    ) -> Result<()> {
        if index > 1024 || self.tools.len() > 1024 {
            return Err(malformed());
        }
        self.start(out);
        if let std::collections::btree_map::Entry::Vacant(entry) = self.tools.entry(index) {
            let tool = StreamTool {
                id: String::new(),
                name: String::new(),
                arguments: String::new(),
                output_index: self.next_output,
                block_index: self.next_block,
                started: false,
                done: false,
            };
            self.next_output += 1;
            self.next_block += 1;
            entry.insert(tool);
        }
        {
            let tool = self.tools.get_mut(&index).ok_or_else(malformed)?;
            if tool.done {
                return Err(malformed());
            }
            if let Some(id) = id {
                if !tool.id.is_empty() && tool.id != id {
                    return Err(malformed());
                }
                tool.id = id.to_owned();
            }
            if let Some(name) = name {
                if tool.started && name != tool.name {
                    return Err(malformed());
                }
                if !tool.started {
                    tool.name.push_str(name);
                }
            }
            if tool.arguments.len().saturating_add(delta.len()) > MAX_FRAME {
                return Err(malformed());
            }
        }
        let can_start = self
            .tools
            .get(&index)
            .is_some_and(|t| !t.id.is_empty() && !t.name.is_empty());
        if !can_start {
            if delta.is_empty() {
                return Ok(());
            }
            return Err(malformed());
        }
        self.start_tool(index, out)?;
        let tool = self.tools.get_mut(&index).ok_or_else(malformed)?;
        tool.arguments.push_str(delta);
        let output_index = tool.output_index;
        let block_index = tool.block_index;
        if delta.is_empty() {
            return Ok(());
        }
        match self.entry{
            Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
            Protocol::Chat=>out.push(self.chat_chunk(json!({"tool_calls":[{"index":output_index,"function":{"arguments":delta}}]}),Value::Null)),
            Protocol::Messages=>out.push(self.event("content_block_delta",json!({"type":"content_block_delta","index":block_index,"delta":{"type":"input_json_delta","partial_json":delta}}))),
            Protocol::Responses=>out.push(self.event("response.function_call_arguments.delta",json!({"type":"response.function_call_arguments.delta","item_id":format!("fc_{}_{}",self.id,output_index),"output_index":output_index,"delta":delta}))),
            Protocol::Gemini=>{},
        }
        Ok(())
    }

    fn start_tool(&mut self, index: usize, out: &mut Vec<Vec<u8>>) -> Result<()> {
        let tool = self.tools.get_mut(&index).ok_or_else(malformed)?;
        if tool.started {
            return Ok(());
        }
        if tool.id.is_empty() || tool.name.is_empty() {
            return Err(malformed());
        }
        tool.started = true;
        let tool = tool.clone();
        match self.entry{
            Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
            Protocol::Chat=>out.push(self.chat_chunk(json!({"tool_calls":[{"index":tool.output_index,"id":tool.id,"type":"function","function":{"name":tool.name,"arguments":""}}]}),Value::Null)),
            Protocol::Messages=>{
                self.close_text_block(out);
                out.push(self.event("content_block_start",json!({"type":"content_block_start","index":tool.block_index,"content_block":{"type":"tool_use","id":tool.id,"name":tool.name,"input":{}}})));
            }
            Protocol::Responses=>out.push(self.event("response.output_item.added",json!({"type":"response.output_item.added","output_index":tool.output_index,"item":{"type":"function_call","id":format!("fc_{}_{}",self.id,tool.output_index),"call_id":tool.id,"name":tool.name,"arguments":"","status":"in_progress"}}))),
            Protocol::Gemini=>{},
        }
        Ok(())
    }

    fn tool_done(&mut self, index: usize, out: &mut Vec<Vec<u8>>) -> Result<()> {
        if self.tools.get(&index).is_some_and(|t| t.done) {
            return Ok(());
        }
        self.start_tool(index, out)?;
        if self
            .tools
            .get(&index)
            .is_some_and(|t| t.arguments.is_empty())
        {
            self.tool_delta(index, None, None, "{}", out)?;
        }
        let tool = self.tools.get_mut(&index).ok_or_else(malformed)?;
        let parsed: Value = serde_json::from_str(&tool.arguments).map_err(|_| malformed())?;
        if !parsed.is_object() {
            return Err(malformed());
        }
        tool.done = true;
        let tool = tool.clone();
        match self.entry{
            Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
            Protocol::Chat=>{},
            Protocol::Messages=>out.push(self.event("content_block_stop",json!({"type":"content_block_stop","index":tool.block_index}))),
            Protocol::Responses=>{
                out.push(self.event("response.function_call_arguments.done",json!({"type":"response.function_call_arguments.done","item_id":format!("fc_{}_{}",self.id,tool.output_index),"output_index":tool.output_index,"arguments":tool.arguments})));
                out.push(self.event("response.output_item.done",json!({"type":"response.output_item.done","output_index":tool.output_index,"item":{"type":"function_call","id":format!("fc_{}_{}",self.id,tool.output_index),"call_id":tool.id,"name":tool.name,"arguments":tool.arguments,"status":"completed"}})));
            }
            Protocol::Gemini=>out.push(self.event("",json!({"responseId":self.id,"modelVersion":self.model,"candidates":[{"index":0,"content":{"role":"model","parts":[{"functionCall":{"id":tool.id,"name":tool.name,"args":parsed}}]}}]}))),
        }
        Ok(())
    }

    fn end(&mut self, out: &mut Vec<Vec<u8>>) -> Result<()> {
        if self.terminal {
            return Ok(());
        }
        self.start(out);
        let indices = self.tools.keys().copied().collect::<Vec<_>>();
        for index in indices {
            self.tool_done(index, out)?;
        }
        if self.finish_reason == "stop" && !self.tools.is_empty() {
            self.finish_reason = "tool_calls".to_owned();
        }
        match self.entry {
            Protocol::Images | Protocol::ImageEdits => {
                return Err(unsupported("Images conversion or streaming"));
            }
            Protocol::Chat => {
                out.push(self.chat_chunk(json!({}), json!(self.finish_reason)));
                if let Some(usage) = self.usage() {
                    out.push(self.event("",json!({"id":self.id,"object":"chat.completion.chunk","created":self.created,"model":self.model,"choices":[],"usage":usage_json(Protocol::Chat,usage)})));
                }
                out.push(b"data: [DONE]\n\n".to_vec());
            }
            Protocol::Messages => {
                self.close_text_block(out);
                let stop = match self.finish_reason.as_str() {
                    "stop" => "end_turn",
                    "length" => "max_tokens",
                    "tool_calls" => "tool_use",
                    _ => return self.stream_error(out),
                };
                let usage = self
                    .usage()
                    .map(|u| usage_json(Protocol::Messages, u))
                    .unwrap_or(Value::Null);
                out.push(self.event("message_delta",json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":usage})));
                out.push(self.event("message_stop", json!({"type":"message_stop"})));
            }
            Protocol::Responses => {
                if self.text_output.is_none() && self.tools.is_empty() {
                    self.text_delta("", out)?;
                }
                if let Some(index) = self.text_output {
                    let item_id = format!("msg_{}", self.id);
                    out.push(self.event("response.output_text.done",json!({"type":"response.output_text.done","item_id":item_id,"output_index":index,"content_index":0,"text":self.text})));
                    out.push(self.event("response.content_part.done",json!({"type":"response.content_part.done","item_id":item_id,"output_index":index,"content_index":0,"part":{"type":"output_text","text":self.text,"annotations":[]}})));
                    out.push(self.event("response.output_item.done",json!({"type":"response.output_item.done","output_index":index,"item":{"id":item_id,"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":self.text,"annotations":[]}]}})));
                }
                let completion = Completion {
                    text: self.text.clone(),
                    calls: self
                        .tools
                        .values()
                        .map(|t| Call {
                            id: t.id.clone(),
                            name: t.name.clone(),
                            arguments: t.arguments.clone(),
                        })
                        .collect(),
                    finish: self.finish_reason.clone(),
                    usage: self.usage(),
                };
                let mut response =
                    completion_body(Protocol::Responses, &completion, &self.model, &self.id)?;
                // Keep the streamed item IDs and ordering in the final snapshot.
                let mut items = BTreeMap::<usize, Value>::new();
                if let Some(index) = self.text_output {
                    items.insert(index,json!({"id":format!("msg_{}",self.id),"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":self.text,"annotations":[]}]}));
                }
                for tool in self.tools.values() {
                    items.insert(tool.output_index,json!({"id":format!("fc_{}_{}",self.id,tool.output_index),"type":"function_call","call_id":tool.id,"name":tool.name,"arguments":tool.arguments,"status":"completed"}));
                }
                response["output"] = json!(items.into_values().collect::<Vec<_>>());
                response["created_at"] = json!(self.created);
                let kind = if response["status"] == "incomplete" {
                    "response.incomplete"
                } else {
                    "response.completed"
                };
                out.push(self.event(kind, json!({"type":kind,"response":response})));
            }
            Protocol::Gemini => {
                let usage = self
                    .usage()
                    .map(|u| usage_json(Protocol::Gemini, u))
                    .unwrap_or(Value::Null);
                out.push(self.event("",json!({"responseId":self.id,"modelVersion":self.model,"candidates":[{"index":0,"finishReason":match self.finish_reason.as_str(){"length"=>"MAX_TOKENS","content_filter"=>"SAFETY",_=>"STOP"}}],"usageMetadata":usage})));
            }
        }
        self.terminal = true;
        self.terminal_reason = Some(self.finish_reason.clone());
        Ok(())
    }

    fn stream_error(&mut self, out: &mut Vec<Vec<u8>>) -> Result<()> {
        if self.terminal {
            return Ok(());
        }
        self.failed = true;
        self.terminal = true;
        self.terminal_reason = Some("error".to_owned());
        let error = json!({"type":"upstream_error","code":"upstream_stream_error","message":"上游流处理失败"});
        let frame=match self.entry{
            Protocol::Images | Protocol::ImageEdits => return Err(unsupported("Images conversion or streaming")),
            Protocol::Chat=>self.event("",json!({"error":error})),
            Protocol::Messages=>self.event("error",json!({"type":"error","error":error})),
            Protocol::Responses=>self.event("response.failed",json!({"type":"response.failed","response":{"id":self.id,"object":"response","model":self.model,"status":"failed","error":error,"output":[],"usage":self.usage().map(|u|usage_json(Protocol::Responses,u))}})),
            Protocol::Gemini=>self.event("",json!({"error":{"code":502,"status":"UNAVAILABLE","message":"上游流处理失败"}})),
        };
        out.push(frame);
        Ok(())
    }
}

/// Replace only error text in already-created frames; ordinary text/tool events
/// keep their order and Responses sequence numbers.
pub fn rewrite_error_frames(frames: &mut [Vec<u8>], message: &str) -> Result<()> {
    for bytes in frames {
        let frame = SseFrame::parse(bytes.clone())?;
        let Some(data) = frame.data.as_deref().filter(|data| *data != "[DONE]") else {
            continue;
        };
        let mut value: Value = serde_json::from_str(data).map_err(|_| malformed())?;
        if value.get("error").is_some_and(Value::is_object) {
            value["error"]["message"] = json!(message);
            *bytes = frame.with_json(&value);
        } else if value["response"].get("error").is_some_and(Value::is_object) {
            value["response"]["error"]["message"] = json!(message);
            *bytes = frame.with_json(&value);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(value: Value) -> Vec<u8> {
        format!("data: {value}\n\n").into_bytes()
    }

    fn values(frames: &[Vec<u8>]) -> Vec<Value> {
        frames
            .iter()
            .filter_map(|raw| {
                let frame = SseFrame::parse(raw.clone()).expect("valid test frame");
                let data = frame.data?;
                if data == "[DONE]" {
                    None
                } else {
                    Some(serde_json::from_str(&data).expect("valid test JSON"))
                }
            })
            .collect()
    }

    #[test]
    fn native_request_retains_opaque_responses_and_changes_only_model() {
        let request = json!({"model":"public","input":[{"type":"reasoning","encrypted_content":"opaque"},{"type":"custom_tool_call_output","call_id":"call_1","output":"ok"}],"include":["reasoning.encrypted_content"],"previous_response_id":"resp_1","tools":[{"type":"custom","name":"patch"}]});
        let transformed = prepare_request(
            Protocol::Responses,
            Protocol::Responses,
            request.clone(),
            "private",
        )
        .unwrap();
        assert_eq!(transformed["input"], request["input"]);
        assert_eq!(transformed["previous_response_id"], "resp_1");
        assert_eq!(transformed["tools"], request["tools"]);
        assert_eq!(transformed["model"], "private");
        let error =
            prepare_request(Protocol::Responses, Protocol::Chat, request, "private").unwrap_err();
        assert_eq!(error.code, "unsupported_protocol_feature");
    }

    #[test]
    fn chat_messages_roundtrip_keeps_tool_ids_and_image_bytes() {
        let request = json!({"model":"public","max_tokens":100,"messages":[
            {"role":"system","content":"Rules"},
            {"role":"user","content":[{"type":"text","text":"read"},{"type":"image_url","image_url":{"url":"data:image/png;base64,YWJj"}}]},
            {"role":"assistant","content":null,"tool_calls":[{"id":"call_a","type":"function","function":{"name":"weather","arguments":"{\"city\":\"杭州\"}"}}]},
            {"role":"tool","tool_call_id":"call_a","content":"sunny"}],
            "tools":[{"type":"function","function":{"name":"weather","parameters":{"type":"object","properties":{"city":{"type":"string"}}}}}],"tool_choice":"required"});
        let messages = prepare_request(
            Protocol::Chat,
            Protocol::Messages,
            request,
            "claude-private",
        )
        .unwrap();
        assert_eq!(messages["system"], "Rules");
        assert_eq!(
            messages["messages"][0]["content"][1]["source"]["data"],
            "YWJj"
        );
        assert_eq!(messages["messages"][1]["content"][0]["id"], "call_a");
        assert_eq!(
            messages["messages"][2]["content"][0]["tool_use_id"],
            "call_a"
        );
        assert_eq!(messages["tool_choice"]["type"], "any");
        let chat = prepare_request(Protocol::Messages, Protocol::Chat, messages, "public").unwrap();
        assert_eq!(chat["messages"][2]["tool_calls"][0]["id"], "call_a");
        assert_eq!(chat["messages"][3]["tool_call_id"], "call_a");
    }

    #[test]
    fn chat_gemini_roundtrip_keeps_tool_names_and_results() {
        let request = json!({"messages":[{"role":"system","content":"Rules"},{"role":"user","content":"weather"},{"role":"assistant","tool_calls":[{"id":"call_b","type":"function","function":{"name":"weather","arguments":"{}"}}]},{"role":"tool","tool_call_id":"call_b","content":"sunny"}],"max_tokens":12});
        let gemini =
            prepare_request(Protocol::Chat, Protocol::Gemini, request, "upstream").unwrap();
        assert_eq!(gemini["systemInstruction"]["parts"][0]["text"], "Rules");
        assert_eq!(
            gemini["contents"][2]["parts"][0]["functionResponse"]["name"],
            "weather"
        );
        assert_eq!(
            gemini["contents"][2]["parts"][0]["functionResponse"]["response"]["output"],
            "sunny"
        );
        let chat = prepare_request(Protocol::Gemini, Protocol::Chat, gemini, "public").unwrap();
        assert_eq!(chat["messages"][2]["tool_calls"][0]["id"], "call_b");
        assert_eq!(chat["messages"][3]["tool_call_id"], "call_b");
    }

    #[test]
    fn responses_tool_results_use_call_id_not_item_id() {
        let request = json!({"model":"public","input":[{"role":"user","content":"read"},{"type":"function_call","id":"fc_1","call_id":"call_2","name":"read","arguments":"{}"},{"type":"function_call_output","call_id":"call_2","output":"contents"}],"store":false});
        let chat =
            prepare_request(Protocol::Responses, Protocol::Chat, request, "upstream").unwrap();
        assert_eq!(chat["messages"][1]["tool_calls"][0]["id"], "call_2");
        assert_eq!(chat["messages"][2]["tool_call_id"], "call_2");
        let responses =
            prepare_request(Protocol::Chat, Protocol::Responses, chat, "public").unwrap();
        assert_eq!(responses["input"][1]["call_id"], "call_2");
        assert_eq!(responses["input"][2]["call_id"], "call_2");
    }

    #[test]
    fn unsupported_fields_and_strict_tools_are_not_silently_dropped() {
        let request = json!({"messages":[{"role":"user","content":"x"}],"tools":[{"type":"function","function":{"name":"f","parameters":{"type":"object"},"strict":true}}]});
        assert_eq!(
            prepare_request(Protocol::Chat, Protocol::Messages, request, "x")
                .unwrap_err()
                .code,
            "unsupported_protocol_feature"
        );
        let request = json!({"messages":[{"role":"user","content":"x"}],"response_format":{"type":"json_schema"}});
        assert!(prepare_request(Protocol::Chat, Protocol::Gemini, request, "x").is_err());
    }

    #[test]
    fn usage_buckets_are_disjoint_for_all_providers() {
        let chat=extract_usage(Protocol::Chat,&json!({"usage":{"prompt_tokens":100,"completion_tokens":12,"prompt_tokens_details":{"cached_tokens":60,"cache_write_tokens":10}}})).unwrap();
        assert_eq!(
            chat,
            Usage {
                input_tokens: 30,
                output_tokens: 12,
                cache_read_tokens: 60,
                cache_write_tokens: 10
            }
        );
        let messages=extract_usage(Protocol::Messages,&json!({"usage":{"input_tokens":30,"output_tokens":12,"cache_read_input_tokens":60,"cache_creation_input_tokens":10}})).unwrap();
        assert_eq!(chat, messages);
        let gemini=extract_usage(Protocol::Gemini,&json!({"usageMetadata":{"promptTokenCount":100,"cachedContentTokenCount":60,"candidatesTokenCount":8,"thoughtsTokenCount":4,"toolUsePromptTokenCount":3}})).unwrap();
        assert_eq!(gemini.input_tokens, 43);
        assert_eq!(gemini.output_tokens, 12);
        assert!(extract_usage(Protocol::Chat,&json!({"usage":{"prompt_tokens":1,"completion_tokens":2,"prompt_tokens_details":{"cached_tokens":3}}})).is_none());
        assert!(extract_usage(Protocol::Chat, &json!({"usage":null})).is_none());
    }

    #[test]
    fn incremental_sse_handles_unicode_crlf_and_usage_only_chunks() {
        let mut translator = StreamTranslator::new(Protocol::Messages, Protocol::Chat, "public");
        let first = format!(
            "data: {}\r\n\r\n",
            json!({"choices":[{"index":0,"delta":{"content":"杭州"},"finish_reason":null}]})
        );
        let mut output = Vec::new();
        for byte in first.as_bytes() {
            output.extend(translator.push(&[*byte]).unwrap());
        }
        let parsed = values(&output);
        assert!(parsed.iter().any(|v| v["delta"]["text"] == "杭州"));
        assert!(
            !translator.is_terminal(),
            "text is emitted before upstream completes"
        );
        translator
            .push(&wire(
                json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
            ))
            .unwrap();
        translator
            .push(&wire(
                json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2}}),
            ))
            .unwrap();
        let done = translator.push(b"data: [DONE]\n\n").unwrap();
        assert!(values(&done).iter().any(|v| v["type"] == "message_stop"));
        assert_eq!(translator.usage().unwrap().output_tokens, 2);
        translator.finish().unwrap();
    }

    #[test]
    fn anthropic_cumulative_usage_is_replaced_not_summed() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Messages, "public");
        translator.push(&wire(json!({"type":"message_start","message":{"usage":{"input_tokens":7,"cache_read_input_tokens":11,"cache_creation_input_tokens":3,"output_tokens":1}}}))).unwrap();
        translator
            .push(&wire(
                json!({"type":"message_delta","delta":{},"usage":{"output_tokens":5}}),
            ))
            .unwrap();
        translator.push(&wire(json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9}}))).unwrap();
        translator
            .push(&wire(json!({"type":"message_stop"})))
            .unwrap();
        assert_eq!(
            translator.usage(),
            Some(Usage {
                input_tokens: 7,
                output_tokens: 9,
                cache_read_tokens: 11,
                cache_write_tokens: 3
            })
        );
    }

    #[test]
    fn initial_anthropic_usage_is_not_mistaken_for_final_billing() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Messages, "public");
        translator.push(&wire(json!({"type":"message_start","message":{"usage":{"input_tokens":7,"output_tokens":1}}}))).unwrap();
        assert!(translator.usage().is_none());
        translator
            .push(&wire(
                json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
            ))
            .unwrap();
        translator
            .push(&wire(json!({"type":"message_stop"})))
            .unwrap();
        assert!(translator.usage().is_none());
    }

    #[test]
    fn malformed_final_usage_invalidates_earlier_usage_instead_of_underbilling() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Chat, "public");
        translator.push(&wire(json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":1}}))).unwrap();
        assert_eq!(translator.usage().unwrap().output_tokens, 1);
        translator.push(&wire(json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":8,"prompt_tokens_details":{"cached_tokens":"invalid"}}}))).unwrap();
        translator.push(b"data: [DONE]\n\n").unwrap();
        translator.finish().unwrap();
        assert!(translator.usage().is_none());
        assert!(extract_usage(Protocol::Gemini,&json!({"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":2,"thoughtsTokenCount":-1}})).is_none());
    }

    #[test]
    fn interleaved_tool_arguments_produce_complete_responses_lifecycles() {
        let mut translator = StreamTranslator::new(Protocol::Responses, Protocol::Chat, "public");
        let mut output = Vec::new();
        for value in [
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"weather","arguments":"{\"city\":"}},{"index":1,"id":"call_b","type":"function","function":{"name":"clock","arguments":"{"}}]}}]}),
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"function":{"arguments":"}"}},{"index":0,"function":{"arguments":"\"杭州\"}"}}]}}]}),
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":20,"completion_tokens":8}}),
        ] {
            output.extend(translator.push(&wire(value)).unwrap());
        }
        assert!(
            values(&output)
                .iter()
                .any(|v| v["type"] == "response.function_call_arguments.delta")
        );
        assert!(!translator.is_terminal());
        output.extend(translator.push(b"data: [DONE]\n\n").unwrap());
        let parsed = values(&output);
        let last = parsed.last().unwrap();
        assert_eq!(last["type"], "response.completed");
        assert_eq!(last["response"]["output"][0]["call_id"], "call_a");
        assert_eq!(
            last["response"]["output"][0]["arguments"],
            "{\"city\":\"杭州\"}"
        );
        assert_eq!(last["response"]["output"][1]["arguments"], "{}");
        let sequences = parsed
            .iter()
            .map(|v| v["sequence_number"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert!(sequences.windows(2).all(|pair| pair[1] == pair[0] + 1));
        translator.finish().unwrap();
    }

    #[test]
    fn responses_stream_to_chat_preserves_call_ids_and_final_usage() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Responses, "public");
        let mut output = Vec::new();
        for value in [
            json!({"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","id":"fc_1","call_id":"call_9","name":"weather","arguments":""}}),
            json!({"type":"response.function_call_arguments.delta","output_index":0,"item_id":"fc_1","delta":"{}"}),
            json!({"type":"response.function_call_arguments.done","output_index":0,"arguments":"{}"}),
            json!({"type":"response.completed","response":{"usage":{"input_tokens":10,"output_tokens":4,"input_tokens_details":{"cached_tokens":2}}}}),
        ] {
            output.extend(translator.push(&wire(value)).unwrap());
        }
        let parsed = values(&output);
        assert!(
            parsed
                .iter()
                .any(|v| v["choices"][0]["delta"]["tool_calls"][0]["id"] == "call_9")
        );
        assert!(
            parsed
                .iter()
                .any(|v| v["choices"][0]["finish_reason"] == "tool_calls")
        );
        assert_eq!(translator.usage().unwrap().input_tokens, 8);
        translator.finish().unwrap();
    }

    #[test]
    fn gemini_text_is_delivered_before_finish_and_thought_usage_is_counted() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Gemini, "public");
        let first = translator
            .push(&wire(
                json!({"candidates":[{"content":{"role":"model","parts":[{"text":"first"}]}}]}),
            ))
            .unwrap();
        assert!(
            values(&first)
                .iter()
                .any(|v| v["choices"][0]["delta"]["content"] == "first")
        );
        assert!(!translator.is_terminal());
        translator.push(&wire(json!({"candidates":[{"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":3,"thoughtsTokenCount":2}}))).unwrap();
        assert_eq!(translator.usage().unwrap().output_tokens, 5);
        translator.finish().unwrap();
    }

    #[test]
    fn gemini_final_usage_after_finish_reason_is_forwarded_before_terminal() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Gemini, "public");
        let frames = translator
            .push(&wire(
                json!({"candidates":[{"content":{"parts":[{"text":"hi"}]},"finishReason":"STOP"}]}),
            ))
            .unwrap();
        assert!(!frames.concat().ends_with(b"data: [DONE]\n\n"));
        assert!(!translator.is_terminal());
        assert!(translator.usage().is_none());
        translator.push(&wire(json!({"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":3,"thoughtsTokenCount":2}}))).unwrap();
        let end = translator.finish().unwrap();
        assert!(translator.is_terminal());
        assert_eq!(translator.usage().unwrap().output_tokens, 5);
        assert!(
            values(&end)
                .iter()
                .any(|v| v["usage"]["completion_tokens"] == 5)
        );
        assert!(end.concat().ends_with(b"data: [DONE]\n\n"));
    }

    #[test]
    fn native_unknown_events_and_opaque_reasoning_are_preserved() {
        let mut translator =
            StreamTranslator::new(Protocol::Responses, Protocol::Responses, "public");
        let value = json!({"type":"response.future_event","opaque":"retained","response":{"id":"r1","model":"private"}});
        let output = translator.push(&wire(value)).unwrap();
        let output = values(&output);
        assert_eq!(output[0]["opaque"], "retained");
        assert_eq!(output[0]["response"]["model"], "public");
        translator.push(&wire(json!({"type":"response.completed","response":{"id":"r1","model":"private","output":[{"type":"reasoning","encrypted_content":"opaque"}]}}))).unwrap();
        translator.finish().unwrap();
        assert_eq!(translator.response_id(), Some("r1"));
        assert_eq!(translator.terminal_reason(), Some("completed"));
    }

    #[test]
    fn native_response_id_is_stable_and_incomplete_is_not_transport_failure() {
        let mut translator =
            StreamTranslator::new(Protocol::Responses, Protocol::Responses, "public");
        translator
            .push(&wire(
                json!({"type":"response.created","response":{"id":"real_42","model":"private"}}),
            ))
            .unwrap();
        assert_eq!(translator.response_id(), Some("real_42"));
        translator.push(&wire(json!({"type":"response.incomplete","response":{"id":"real_42","status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"usage":{"input_tokens":2,"output_tokens":4}}}))).unwrap();
        assert!(translator.is_terminal());
        assert!(!translator.failed());
        assert_eq!(translator.terminal_reason(), Some("max_output_tokens"));
        assert_eq!(translator.usage().unwrap().output_tokens, 4);
        translator.finish().unwrap();
        let mut translated = StreamTranslator::new(Protocol::Responses, Protocol::Chat, "public");
        translated
            .push(&wire(
                json!({"choices":[{"index":0,"delta":{"content":"a"},"finish_reason":"stop"}]}),
            ))
            .unwrap();
        translated.push(b"data: [DONE]\n\n").unwrap();
        assert!(translated.response_id().is_none());
    }

    #[test]
    fn streaming_errors_are_terminal_failed_and_redacted() {
        let mut translator =
            StreamTranslator::new(Protocol::Messages, Protocol::Messages, "public");
        let output=translator.push(&wire(json!({"type":"error","error":{"type":"overloaded_error","message":"secret-key https://private.example"}}))).unwrap();
        assert!(translator.failed());
        assert!(translator.is_terminal());
        let text = String::from_utf8(output.concat()).unwrap();
        assert!(!text.contains("secret-key"));
        assert!(!text.contains("private.example"));
        translator.finish().unwrap();
    }

    #[test]
    fn eof_without_terminal_and_oversize_frames_fail() {
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Chat, "public");
        translator
            .push(&wire(json!({"choices":[{"delta":{"content":"partial"}}]})))
            .unwrap();
        assert_eq!(
            translator.finish().unwrap_err().code,
            "upstream_stream_truncated"
        );
        let mut translator = StreamTranslator::new(Protocol::Chat, Protocol::Chat, "public");
        assert!(translator.push(&vec![b'x'; MAX_FRAME + 1]).is_err());
    }

    #[test]
    fn complete_response_conversion_does_not_drop_tools_or_usage() {
        let response = json!({"id":"msg_up","content":[{"type":"text","text":"checking"},{"type":"tool_use","id":"tool_u","name":"check","input":{"x":1}}],"stop_reason":"tool_use","usage":{"input_tokens":2,"output_tokens":3,"cache_read_input_tokens":8,"cache_creation_input_tokens":4}});
        let chat =
            translate_response(Protocol::Chat, Protocol::Messages, response, "public").unwrap();
        assert_eq!(chat["model"], "public");
        assert_eq!(
            chat["choices"][0]["message"]["tool_calls"][0]["id"],
            "tool_u"
        );
        assert_eq!(chat["usage"]["prompt_tokens"], 14);
        assert_eq!(chat["usage"]["prompt_tokens_details"]["cached_tokens"], 8);
        let responses =
            translate_response(Protocol::Responses, Protocol::Chat, chat, "public").unwrap();
        assert_eq!(responses["output"][1]["call_id"], "tool_u");
        assert_eq!(responses["usage"]["input_tokens"], 14);
    }

    #[test]
    fn anthropic_streamed_tool_arguments_and_usage_reach_chat_and_responses() {
        for entry in [Protocol::Chat, Protocol::Responses] {
            let mut translator = StreamTranslator::new(entry, Protocol::Messages, "public");
            let mut output = Vec::new();
            for value in [
                json!({"type":"message_start","message":{"id":"m1","model":"private","usage":{"input_tokens":7,"output_tokens":1,"cache_read_input_tokens":11,"cache_creation_input_tokens":3}}}),
                json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"call_m","name":"weather","input":{}}}),
                json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"city\":"}}),
                json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"\"杭州\"}"}}),
                json!({"type":"content_block_stop","index":0}),
                json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}),
            ] {
                output.extend(translator.push(&wire(value)).unwrap());
            }
            assert!(!translator.is_terminal());
            let before = values(&output);
            assert!(before.iter().any(|event| if entry == Protocol::Chat {
                event["choices"][0]["delta"]["tool_calls"][0]["id"] == "call_m"
            } else {
                event["type"] == "response.function_call_arguments.delta"
            }));
            output.extend(
                translator
                    .push(&wire(json!({"type":"message_stop"})))
                    .unwrap(),
            );
            translator.finish().unwrap();
            let parsed = values(&output);
            if entry == Protocol::Chat {
                let arguments = parsed
                    .iter()
                    .filter_map(|event| {
                        event["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"]
                            .as_str()
                    })
                    .collect::<String>();
                assert_eq!(arguments, "{\"city\":\"杭州\"}");
                assert!(
                    parsed
                        .iter()
                        .any(|event| event["choices"][0]["finish_reason"] == "tool_calls")
                );
            } else {
                let completed = parsed.last().unwrap();
                assert_eq!(completed["type"], "response.completed");
                assert_eq!(completed["response"]["output"][0]["call_id"], "call_m");
                assert_eq!(
                    completed["response"]["output"][0]["arguments"],
                    "{\"city\":\"杭州\"}"
                );
            }
            assert_eq!(
                translator.usage(),
                Some(Usage {
                    input_tokens: 7,
                    output_tokens: 9,
                    cache_read_tokens: 11,
                    cache_write_tokens: 3
                })
            );
        }
    }

    #[test]
    fn gemini_streamed_tools_preserve_ids_arguments_and_finish_reason() {
        for entry in [Protocol::Chat, Protocol::Messages] {
            let mut translator = StreamTranslator::new(entry, Protocol::Gemini, "public");
            let mut output=translator.push(&wire(json!({"candidates":[{"index":0,"content":{"role":"model","parts":[{"functionCall":{"id":"call_g","name":"weather","args":{"city":"杭州"}}}]}}]}))).unwrap();
            assert!(
                !output.is_empty(),
                "tool invocation must be forwarded before HTTP EOF"
            );
            output.extend(
                translator
                    .push(&wire(
                        json!({"candidates":[{"index":0,"finishReason":"STOP"}]}),
                    ))
                    .unwrap(),
            );
            output.extend(translator.push(&wire(json!({"usageMetadata":{"promptTokenCount":10,"cachedContentTokenCount":4,"candidatesTokenCount":3,"thoughtsTokenCount":1}}))).unwrap());
            assert!(!translator.is_terminal());
            output.extend(translator.finish().unwrap());
            let parsed = values(&output);
            if entry == Protocol::Chat {
                assert!(
                    parsed.iter().any(
                        |event| event["choices"][0]["delta"]["tool_calls"][0]["id"] == "call_g"
                    )
                );
                let arguments = parsed
                    .iter()
                    .filter_map(|event| {
                        event["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"]
                            .as_str()
                    })
                    .collect::<String>();
                assert_eq!(
                    serde_json::from_str::<Value>(&arguments).unwrap(),
                    json!({"city":"杭州"})
                );
                assert!(
                    parsed
                        .iter()
                        .any(|event| event["choices"][0]["finish_reason"] == "tool_calls")
                );
            } else {
                assert!(
                    parsed
                        .iter()
                        .any(|event| event["content_block"]["id"] == "call_g")
                );
                let arguments = parsed
                    .iter()
                    .filter_map(|event| event["delta"]["partial_json"].as_str())
                    .collect::<String>();
                assert_eq!(
                    serde_json::from_str::<Value>(&arguments).unwrap(),
                    json!({"city":"杭州"})
                );
                assert!(
                    parsed
                        .iter()
                        .any(|event| event["delta"]["stop_reason"] == "tool_use")
                );
                assert_eq!(parsed.last().unwrap()["type"], "message_stop");
            }
            assert_eq!(
                translator.usage(),
                Some(Usage {
                    input_tokens: 6,
                    output_tokens: 4,
                    cache_read_tokens: 4,
                    cache_write_tokens: 0
                })
            );
        }
    }

    #[test]
    fn responses_text_conversion_has_one_complete_ordered_item_lifecycle() {
        let mut translator = StreamTranslator::new(Protocol::Responses, Protocol::Chat, "public");
        let mut output = Vec::new();
        for text in ["你", "好"] {
            output.extend(translator.push(&wire(json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":null}]}))).unwrap());
        }
        assert!(!translator.is_terminal());
        assert!(
            values(&output)
                .iter()
                .any(|event| event["type"] == "response.output_text.delta")
        );
        output.extend(
            translator
                .push(&wire(
                    json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
                ))
                .unwrap(),
        );
        output.extend(
            translator
                .push(&wire(
                    json!({"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":2}}),
                ))
                .unwrap(),
        );
        output.extend(translator.push(b"data: [DONE]\n\n").unwrap());
        translator.finish().unwrap();
        let parsed = values(&output);
        let kinds = parsed
            .iter()
            .map(|event| event["type"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            vec![
                "response.created",
                "response.in_progress",
                "response.output_item.added",
                "response.content_part.added",
                "response.output_text.delta",
                "response.output_text.delta",
                "response.output_text.done",
                "response.content_part.done",
                "response.output_item.done",
                "response.completed"
            ]
        );
        let item_id = parsed[2]["item"]["id"].as_str().unwrap();
        for (sequence, event) in parsed.iter().enumerate() {
            assert_eq!(event["sequence_number"], sequence);
            if event.get("item_id").is_some() {
                assert_eq!(event["item_id"], item_id);
            }
            if event.get("output_index").is_some() {
                assert_eq!(event["output_index"], 0);
            }
            if event.get("content_index").is_some() {
                assert_eq!(event["content_index"], 0);
            }
        }
        let completed = parsed.last().unwrap();
        assert_eq!(completed["response"]["model"], "public");
        assert_eq!(completed["response"]["output"][0]["id"], item_id);
        assert_eq!(
            completed["response"]["output"][0]["content"][0]["text"],
            "你好"
        );
        assert_eq!(completed["response"]["usage"]["input_tokens"], 7);
        assert_eq!(completed["response"]["usage"]["output_tokens"], 2);
    }

    #[test]
    fn gemini_inline_image_roundtrip_preserves_mime_and_bytes() {
        let request = json!({"messages":[{"role":"user","content":[{"type":"text","text":"describe"},{"type":"image_url","image_url":{"url":"data:image/png;base64,YWJj","detail":"auto"}}]}],"max_tokens":8});
        let gemini = prepare_request(Protocol::Chat, Protocol::Gemini, request, "private").unwrap();
        assert_eq!(
            gemini["contents"][0]["parts"][1]["inlineData"],
            json!({"mimeType":"image/png","data":"YWJj"})
        );
        let chat = prepare_request(Protocol::Gemini, Protocol::Chat, gemini, "public").unwrap();
        assert_eq!(
            chat["messages"][0]["content"][1]["image_url"]["url"],
            "data:image/png;base64,YWJj"
        );
        let remote = json!({"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":"https://example.test/image.png"}}]}]});
        assert_eq!(
            prepare_request(Protocol::Chat, Protocol::Gemini, remote, "private")
                .unwrap_err()
                .code,
            "unsupported_protocol_feature"
        );
    }

    #[test]
    fn native_thinking_and_thought_signatures_survive_requests_json_and_sse() {
        let content = json!([{"type":"thinking","thinking":"internal","signature":"opaque-signature"},{"type":"redacted_thinking","data":"opaque-redacted"},{"type":"text","text":"answer"}]);
        let messages = json!({"model":"public","max_tokens":2048,"thinking":{"type":"enabled","budget_tokens":1024},"messages":[{"role":"assistant","content":content},{"role":"user","content":"continue"}]});
        let native = prepare_request(
            Protocol::Messages,
            Protocol::Messages,
            messages.clone(),
            "private",
        )
        .unwrap();
        assert_eq!(native["messages"], messages["messages"]);
        assert_eq!(native["thinking"], messages["thinking"]);
        assert_eq!(
            prepare_request(Protocol::Messages, Protocol::Chat, messages, "private")
                .unwrap_err()
                .code,
            "unsupported_protocol_feature"
        );
        let json_response=translate_response(Protocol::Messages,Protocol::Messages,json!({"id":"m1","model":"private","content":content,"stop_reason":"end_turn","usage":{"input_tokens":2,"output_tokens":4}}),"public").unwrap();
        assert_eq!(json_response["content"], content);
        let mut translator =
            StreamTranslator::new(Protocol::Messages, Protocol::Messages, "public");
        let mut output = Vec::new();
        for event in [
            json!({"type":"message_start","message":{"id":"m1","model":"private","usage":{"input_tokens":2,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"internal"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"opaque-signature"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}),
            json!({"type":"message_stop"}),
        ] {
            output.extend(translator.push(&wire(event)).unwrap());
        }
        translator.finish().unwrap();
        let parsed = values(&output);
        assert!(
            parsed
                .iter()
                .any(|event| event["delta"]["signature"] == "opaque-signature")
        );
        assert!(
            parsed
                .iter()
                .any(|event| event["delta"]["thinking"] == "internal")
        );
        assert_eq!(translator.usage().unwrap().output_tokens, 4);
        let part = json!({"functionCall":{"id":"call_signed","name":"weather","args":{}},"thoughtSignature":"opaque-thought"});
        let gemini = json!({"model":"public","contents":[{"role":"model","parts":[part]}],"generationConfig":{"maxOutputTokens":8}});
        let native = prepare_request(
            Protocol::Gemini,
            Protocol::Gemini,
            gemini.clone(),
            "private",
        )
        .unwrap();
        assert_eq!(native["contents"], gemini["contents"]);
        assert_eq!(
            prepare_request(Protocol::Gemini, Protocol::Chat, gemini, "private")
                .unwrap_err()
                .code,
            "unsupported_protocol_feature"
        );
        let reply = json!({"responseId":"g1","modelVersion":"private","candidates":[{"index":0,"content":{"role":"model","parts":[part]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":2,"candidatesTokenCount":4}});
        let converted =
            translate_response(Protocol::Gemini, Protocol::Gemini, reply.clone(), "public")
                .unwrap();
        assert_eq!(converted["candidates"], reply["candidates"]);
        let mut translator = StreamTranslator::new(Protocol::Gemini, Protocol::Gemini, "public");
        let frames = translator.push(&wire(reply.clone())).unwrap();
        translator.finish().unwrap();
        assert_eq!(
            values(&frames)[0]["candidates"][0]["content"]["parts"][0]["thoughtSignature"],
            "opaque-thought"
        );
        let mut cross = StreamTranslator::new(Protocol::Chat, Protocol::Gemini, "public");
        assert_eq!(
            cross.push(&wire(reply)).unwrap_err().code,
            "invalid_upstream_response"
        );
    }
}

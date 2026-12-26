//! Bounded image input transport. No URL fetching or persistent uploads.
use super::images;
use crate::error::{AppError, Result};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, FromRequest, Multipart, Request},
    http::{StatusCode, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use image::GenericImageView;
use serde_json::{Value, json};
use std::{sync::LazyLock, time::Duration};

pub(super) const MAX_REQUEST: usize = 24 * 1024 * 1024;
const TEXT_LIMIT: usize = 2 * 1024 * 1024;
const FILE_LIMIT: usize = 5 * 1024 * 1024;
const TOTAL_FILES: usize = 16 * 1024 * 1024;
pub(super) type Permit = tokio::sync::SemaphorePermit<'static>;
pub(super) struct Input {
    pub body: Value,
    pub permit: Option<Permit>,
    pub size: usize,
}
impl From<Value> for Input {
    fn from(body: Value) -> Self {
        Self {
            body,
            permit: None,
            size: 0,
        }
    }
}
pub(super) fn slot() -> Result<Permit> {
    images::SLOTS.try_acquire().map_err(|_| {
        AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "image_busy",
            "图片处理繁忙，请稍后重试",
        )
    })
}
fn bad(message: &str) -> AppError {
    AppError::bad_request(message)
}
fn too_large() -> AppError {
    AppError::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        "image_input_too_large",
        "图片请求最多 24 MiB，单文件最多 5 MiB，总文件最多 16 MiB",
    )
}

/// Called only after authentication. Large bodies acquire a process slot before
/// buffering past the normal text allowance; incomplete uploads have a deadline.
pub(super) async fn read(request: Request, allow_multipart: bool) -> Result<Input> {
    tokio::time::timeout(Duration::from_secs(30), async {
        let content_type = request.headers().get(header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).unwrap_or("").to_owned();
        let multipart = allow_multipart && content_type.starts_with("multipart/form-data");
        if !multipart && content_type.split(';').next().map(str::trim) != Some("application/json") {
            return Err(AppError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE,"invalid_request","需要 JSON 或支持的 multipart 图片编辑请求"));
        }
        let (mut parts, body) = request.into_parts();
        let mut permit = if multipart { Some(slot()?) } else { None };
        let mut stream = body.into_data_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| bad("请求正文读取失败"))?;
            if bytes.len().saturating_add(chunk.len()) > MAX_REQUEST { return Err(too_large()); }
            if bytes.len() + chunk.len() > TEXT_LIMIT && permit.is_none() { permit = Some(slot()?); }
            bytes.extend_from_slice(&chunk);
        }
        let size = bytes.len();
        if multipart {
            parts.extensions.insert(DefaultBodyLimit::max(MAX_REQUEST));
            let request = Request::from_parts(parts, Body::from(bytes));
            let mut form = Multipart::from_request(request, &()).await.map_err(|_| bad("multipart 边界无效"))?;
            let mut body = json!({"images":[]});
            let mut total = 0;
            let mut count = 0;
            while let Some(field) = form.next_field().await.map_err(|_| bad("multipart 数据无效"))? {
                count += 1;
                if count > 24 { return Err(bad("multipart 字段过多")); }
                let name = field.name().ok_or_else(|| bad("multipart 字段缺少名称"))?.to_owned();
                let mime = field.content_type().unwrap_or("").to_owned();
                if matches!(name.as_str(), "image" | "image[]" | "mask") {
                    let bytes = field.bytes().await.map_err(|_| bad("图片上传不完整"))?;
                    total += bytes.len();
                    if bytes.len() > FILE_LIMIT || total > TOTAL_FILES { return Err(too_large()); }
                    if !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/webp") { return Err(bad("图片须声明 PNG/JPEG/WebP 类型")); }
                    let value = json!({"image_url":format!("data:{mime};base64,{}",STANDARD.encode(&bytes))});
                    if name == "mask" {
                        if body.get("mask").is_some() { return Err(bad("遮罩不得重复")); }
                        body["mask"] = value;
                    } else {
                        let images = body["images"].as_array_mut().ok_or_else(AppError::internal)?;
                        if images.len() >= 4 { return Err(bad("最多上传四张参考图")); }
                        images.push(value);
                    }
                } else {
                    if body.get(&name).is_some() { return Err(bad("multipart 参数不得重复")); }
                    let bytes = field.bytes().await.map_err(|_| bad("multipart 参数读取失败"))?;
                    if bytes.len() > 131072 { return Err(bad("文本参数过长")); }
                    let text = std::str::from_utf8(&bytes).map_err(|_| bad("文本参数须为 UTF-8"))?;
                    body[&name] = match name.as_str() {
                        "n" | "output_compression" => json!(text.parse::<u64>().map_err(|_|bad("图片参数须为整数"))?),
                        "stream" => json!(text.parse::<bool>().map_err(|_|bad("stream 须为 true/false"))?),
                        _ => json!(text),
                    };
                }
            }
            Ok(Input {body,permit,size})
        } else {
            tokio::task::spawn_blocking(move || {
                let body = serde_json::from_slice(&bytes).map_err(|_| bad("需要有效的 JSON 对象"))?;
                Ok(Input {body,permit,size})
            }).await.map_err(|_|AppError::internal())?
        }
    }).await.map_err(|_|AppError::new(StatusCode::REQUEST_TIMEOUT,"image_upload_timeout","图片上传超时"))?
}
pub(super) fn check_text_size(size: usize, image: bool) -> Result<()> {
    if !image && size > TEXT_LIMIT {
        Err(AppError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_request",
            "普通请求正文最多 2 MiB",
        ))
    } else {
        Ok(())
    }
}

fn data_url(value: &Value) -> Result<(String, Vec<u8>)> {
    let url = value
        .as_str()
        .ok_or_else(|| bad("参考图须为内嵌 data URL"))?;
    let (prefix, encoded) = url
        .split_once(',')
        .ok_or_else(|| bad("参考图须为内嵌 data URL，不支持远程地址或文件 ID"))?;
    let mime = prefix
        .strip_prefix("data:")
        .and_then(|p| p.strip_suffix(";base64"))
        .ok_or_else(|| bad("仅支持 Base64 data URL"))?;
    blob(mime, encoded)
}
fn blob(mime: &str, encoded: &str) -> Result<(String, Vec<u8>)> {
    if !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
        return Err(bad("参考图须为 PNG/JPEG/WebP"));
    }
    if encoded.len() > FILE_LIMIT.div_ceil(3) * 4 {
        return Err(too_large());
    }
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| bad("参考图 Base64 无效"))?;
    if bytes.is_empty() || bytes.len() > FILE_LIMIT {
        return Err(too_large());
    }
    Ok((mime.to_owned(), bytes))
}
fn decode(mime: &str, bytes: &[u8], mask: bool) -> Result<Value> {
    let format = image::guess_format(bytes).map_err(|_| bad("参考图格式无效"))?;
    let actual = match format {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::WebP => "image/webp",
        _ => return Err(bad("不支持的参考图格式")),
    };
    if actual != mime || (mask && mime != "image/png") {
        return Err(bad("图片声明类型与内容不符，遮罩须为 PNG"));
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| bad("参考图损坏或解码大小超限"))?;
    if u64::from(decoded.width()) * u64::from(decoded.height()) > 20_971_520 {
        return Err(bad("参考图像素数超限"));
    }
    if mask
        && (!decoded.color().has_alpha() || !decoded.pixels().any(|(_, _, pixel)| pixel.0[3] < 255))
    {
        return Err(bad("遮罩 PNG 必须含透明区域"));
    }
    Ok(
        json!({"mime_type":mime,"bytes":bytes.len(),"width":decoded.width(),"height":decoded.height(),"mask":mask}),
    )
}
/// Return the permit with validated input; an abandoned blocking task owns it
/// until decode finishes, preventing cancellation from opening extra decode slots.
pub(super) async fn validate(
    mut plan: images::Plan,
    body: Value,
    permit: Permit,
) -> Result<(images::Plan, Value, Permit)> {
    tokio::task::spawn_blocking(move || {
        let mut total = 0;
        let mut media = Vec::new();
        if plan.operation == "edit" {
            let mut files = Vec::new();
            if plan.provider == "openai" {
                if plan.protocol == "responses" {
                    if let Some(messages) = body["input"].as_array() {
                        for message in messages {
                            for part in message["content"]
                                .as_array()
                                .ok_or_else(AppError::internal)?
                            {
                                if part["type"] == "input_image" {
                                    files.push((data_url(&part["image_url"])?, false));
                                }
                            }
                        }
                    }
                } else {
                    for image in body["images"].as_array().ok_or_else(AppError::internal)? {
                        files.push((data_url(&image["image_url"])?, false));
                    }
                    if plan.mask {
                        files.push((data_url(&body["mask"]["image_url"])?, true));
                    }
                }
            } else {
                for content in body["contents"].as_array().ok_or_else(AppError::internal)? {
                    for part in content["parts"].as_array().ok_or_else(AppError::internal)? {
                        if let Some(image) = part.get("inlineData") {
                            files.push((
                                blob(
                                    image["mimeType"]
                                        .as_str()
                                        .ok_or_else(|| bad("图片 MIME 缺失"))?,
                                    image["data"].as_str().ok_or_else(|| bad("图片数据缺失"))?,
                                )?,
                                false,
                            ));
                        }
                    }
                }
            }
            for ((mime, bytes), mask) in files {
                total += bytes.len();
                if total > TOTAL_FILES {
                    return Err(too_large());
                }
                let info = decode(&mime, &bytes, mask)?;
                if mask
                    && media.first().is_some_and(|first: &Value| {
                        first["width"] != info["width"] || first["height"] != info["height"]
                    })
                {
                    return Err(bad("遮罩必须与第一张参考图尺寸相同"));
                }
                media.push(info);
            }
        }
        plan.input_media = media;
        Ok((plan, body, permit))
    })
    .await
    .map_err(|_| AppError::internal())?
}
pub(super) fn multipart(body: &Value) -> Result<reqwest::multipart::Form> {
    let mut form = reqwest::multipart::Form::new();
    for (name, value) in body.as_object().ok_or_else(AppError::internal)? {
        if matches!(name.as_str(), "images" | "mask" | "stream") {
            continue;
        }
        let text = value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string());
        form = form.text(name.clone(), text);
    }
    for image in body["images"].as_array().ok_or_else(AppError::internal)? {
        let (mime, bytes) = data_url(&image["image_url"])?;
        form = form.part(
            "image[]",
            reqwest::multipart::Part::bytes(bytes)
                .file_name("reference")
                .mime_str(&mime)
                .map_err(|_| AppError::internal())?,
        );
    }
    if let Some(mask) = body.get("mask") {
        let (mime, bytes) = data_url(&mask["image_url"])?;
        form = form.part(
            "mask",
            reqwest::multipart::Part::bytes(bytes)
                .file_name("mask.png")
                .mime_str(&mime)
                .map_err(|_| AppError::internal())?,
        );
    }
    Ok(form)
}

/// Providers can echo an image inside a message rather than a media field.
/// Match data URLs and the Base64 signatures of the three supported formats.
pub(super) fn redact_media_text(text: &str) -> String {
    static MEDIA: LazyLock<std::result::Result<regex::Regex, regex::Error>> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i:data:image/[a-z0-9.+-]+;base64,)[A-Za-z0-9+/=_-]*|(?:iVBORw0KGgo|/9j/|UklGR)[A-Za-z0-9+/=]{32,}",
        )
    });
    match &*MEDIA {
        Ok(pattern) => pattern.replace_all(text, "[image omitted]").into_owned(),
        Err(_) => "[image omitted]".into(),
    }
}

/// Remove media before applying textual guard rules or recording provider errors.
pub(super) fn without_media(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let lower = key.to_ascii_lowercase();
                    (
                        key.clone(),
                        if (lower == "id"
                            && map
                                .get("output")
                                .and_then(Value::as_array)
                                .is_some_and(|items| {
                                    items
                                        .iter()
                                        .any(|item| item["type"] == "image_generation_call")
                                }))
                            || matches!(
                                lower.as_str(),
                                "images"
                                    | "mask"
                                    | "image_url"
                                    | "inlinedata"
                                    | "inline_data"
                                    | "b64_json"
                                    | "thoughtsignature"
                                    | "result"
                                    | "previous_response_id"
                                    | "encrypted_content"
                            )
                        {
                            json!("[image omitted]")
                        } else {
                            without_media(value)
                        },
                    )
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.iter().map(without_media).collect()),
        Value::String(text) => json!(redact_media_text(text)),
        _ => value.clone(),
    }
}
pub(super) fn redact_replay_state(mut text: String, request: &Value) -> String {
    fn scrub(text: &mut String, value: &Value) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    if matches!(key.as_str(), "thoughtSignature" | "previous_response_id") {
                        if let Some(secret) = value.as_str().filter(|s| !s.is_empty()) {
                            // Error samples may still be serialized JSON; redact the
                            // escaped spelling as well as plain provider text.
                            if let Ok(encoded) = serde_json::to_string(secret)
                                && let Some(escaped) =
                                    encoded.get(1..encoded.len().saturating_sub(1))
                            {
                                *text = text.replace(escaped, "[replay state omitted]");
                            }
                            *text = text.replace(secret, "[replay state omitted]");
                        }
                    } else if !matches!(key.as_str(), "inlineData" | "image_url") {
                        scrub(text, value);
                    }
                }
            }
            Value::Array(values) => {
                for value in values {
                    scrub(text, value);
                }
            }
            _ => {}
        }
    }
    scrub(&mut text, request);
    text
}

pub(super) fn error_sample(sample: String) -> String {
    serde_json::from_str::<Value>(&sample)
        .map(|body| without_media(&body).to_string())
        .unwrap_or_else(|_| "图片上游请求失败，非 JSON 原文未保存".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_conversation_replay_state_and_result_are_never_logged() {
        let response = json!({"id":"opaque-response-handle","output":[{"type":"image_generation_call","result":"opaque-media"}],"thoughtSignature":"opaque-signature"});
        for logged in [
            without_media(&response),
            super::super::redact_logged_body(&response, None),
        ] {
            let text = logged.to_string();
            assert!(!text.contains("opaque-response-handle"));
            assert!(!text.contains("opaque-media"));
            assert!(!text.contains("opaque-signature"));
        }
        let request = json!({"previous_response_id":"opaque-response-handle","contents":[{"parts":[{"thoughtSignature":"opaque-signature"}]}]});
        let safe = redact_replay_state(
            "Invalid opaque-signature in opaque-response-handle".into(),
            &request,
        );
        assert!(!safe.contains("opaque-"));
        assert!(safe.contains("Invalid"));
        let signature = "opaque\"signature\\state";
        let request = json!({"contents":[{"parts":[{"thoughtSignature":signature}]}]});
        let echoed =
            json!({"error":{"message":format!("Invalid signature {signature}")}}).to_string();
        let safe = error_sample(redact_replay_state(echoed, &request));
        assert!(!safe.contains("opaque"));
        assert!(safe.contains("Invalid signature"));
    }
    #[test]
    fn image_error_text_and_logs_remove_embedded_media_without_losing_diagnostics() {
        for (format, mime) in [
            (image::ImageFormat::Png, "image/png"),
            (image::ImageFormat::Jpeg, "image/jpeg"),
            (image::ImageFormat::WebP, "image/webp"),
        ] {
            let mut encoded = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
                2,
                2,
                image::Rgb([20, 80, 40]),
            ))
            .write_to(&mut encoded, format)
            .unwrap();
            let encoded = STANDARD.encode(encoded.into_inner());
            let url = format!("data:{mime};base64,{encoded}");
            let body = json!({"error":{
                "code":"invalid_image", "image_url":url,
                "message":format!("bad image: {url}; encoded: {encoded}; please retry later")
            }});
            let sample = error_sample(body.to_string());
            assert!(
                !sample.contains(&encoded),
                "image data survived in an error message"
            );
            assert!(!sample.contains("data:image/"));
            assert!(sample.contains("invalid_image"));
            assert!(sample.contains("please retry later"));
            let logged = super::super::redact_logged_body(&body, None).to_string();
            assert!(
                !logged.contains(&encoded),
                "image data survived in a body log"
            );
            assert!(logged.contains("invalid_image"));
        }
        assert_eq!(
            error_sample("not JSON: data:image/png;base64,cHJpdmF0ZQ==".into()),
            "图片上游请求失败，非 JSON 原文未保存"
        );
    }

    #[tokio::test]
    async fn large_uploads_hold_global_slots_release_on_failure_and_keep_text_limit() {
        fn input(size: usize) -> Request {
            Request::builder()
                .header("content-type", "application/json")
                .body(Body::from(json!({"padding":"a".repeat(size)}).to_string()))
                .unwrap()
        }
        let first = read(input(TEXT_LIMIT), false).await.unwrap();
        let second = read(input(TEXT_LIMIT), false).await.unwrap();
        assert!(first.permit.is_some());
        assert!(second.permit.is_some());
        let error = read(input(TEXT_LIMIT), false).await.err().unwrap();
        assert_eq!(error.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            check_text_size(first.size, false).unwrap_err().status,
            StatusCode::PAYLOAD_TOO_LARGE
        );
        drop(first);
        drop(second);
        let error = read(input(MAX_REQUEST), false).await.err().unwrap();
        assert_eq!(error.status, StatusCode::PAYLOAD_TOO_LARGE);
        let valid = read(input(TEXT_LIMIT), false).await.unwrap();
        assert!(valid.permit.is_some());
    }
}

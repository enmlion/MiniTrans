use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

use crate::config::{ApiMode, AppConfig};

fn http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(8))
                .read_timeout(std::time::Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "无法初始化翻译服务连接。".to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn upstream_error_detail(body: &str, secrets: &[&str]) -> String {
    let parsed = serde_json::from_str::<Value>(body).ok();
    let candidate = parsed.as_ref().and_then(|value| {
        value["error"]
            .as_str()
            .or_else(|| value["error"]["message"].as_str())
            .or_else(|| value["message"].as_str())
            .or_else(|| value["detail"].as_str())
            .or_else(|| value["error_description"].as_str())
    });
    let Some(candidate) = candidate else {
        return String::new();
    };
    let mut detail = candidate
        .chars()
        .filter(|ch| !ch.is_control())
        .take(240)
        .collect::<String>();
    for secret in secrets.iter().copied().filter(|secret| !secret.is_empty()) {
        detail = detail.replace(secret, "[已隐藏]");
    }
    detail
}

pub async fn fetch_models(config: &AppConfig) -> Result<Vec<String>, String> {
    if config.api_mode == ApiMode::Youdao {
        return Err("有道翻译使用应用 ID 和应用密钥，不提供模型列表接口。".into());
    }
    if config.api_key.trim().is_empty() {
        return Err("请先填写并保存 API 密钥。".into());
    }
    let mut endpoint = config.endpoint()?;
    let (method, query_key) = match config.api_mode {
        ApiMode::OpenaiChat | ApiMode::OpenaiResponses => (reqwest::Method::GET, None),
        ApiMode::Claude => (reqwest::Method::GET, Some("x-api-key")),
        ApiMode::Gemini => (reqwest::Method::GET, Some("x-goog-api-key")),
        ApiMode::Youdao => unreachable!(),
    };
    let base = match config.api_mode {
        ApiMode::OpenaiChat => endpoint.path().strip_suffix("/chat/completions"),
        ApiMode::OpenaiResponses => endpoint.path().strip_suffix("/responses"),
        ApiMode::Claude => endpoint.path().strip_suffix("/messages"),
        ApiMode::Gemini => endpoint.path().split("/models/").next(),
        ApiMode::Youdao => unreachable!(),
    }
    .ok_or("请先填写完整且正确的 API 路径。")?;
    endpoint.set_path(&format!("{}/models", base.trim_end_matches('/')));
    endpoint.set_query(None);
    let mut request = http_client()?
        .request(method, endpoint)
        .timeout(std::time::Duration::from_secs(20))
        .header("accept", "application/json");
    request = match (config.api_mode, query_key) {
        (ApiMode::OpenaiChat | ApiMode::OpenaiResponses, _) => {
            request.bearer_auth(config.api_key.trim())
        }
        (ApiMode::Claude, Some(header)) | (ApiMode::Gemini, Some(header)) => {
            request.header(header, config.api_key.trim())
        }
        _ => request,
    };
    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            "获取模型列表超时。"
        } else {
            "无法连接模型列表接口，请检查 API 主机和网络。"
        }
    })?;
    if !response.status().is_success() {
        return Err(format!(
            "模型列表接口返回 HTTP {}。",
            response.status().as_u16()
        ));
    }
    let body: Value = response
        .json()
        .await
        .map_err(|_| "模型列表响应不是有效 JSON。")?;
    let models = if config.api_mode == ApiMode::Gemini {
        body["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|model| {
                model["supportedGenerationMethods"]
                    .as_array()
                    .is_some_and(|methods| {
                        methods
                            .iter()
                            .any(|method| method.as_str() == Some("streamGenerateContent"))
                    })
            })
            .filter_map(|model| model["name"].as_str())
            .map(|name| name.strip_prefix("models/").unwrap_or(name).to_string())
            .collect::<Vec<_>>()
    } else {
        body["data"]
            .as_array()
            .or_else(|| body["models"].as_array())
            .ok_or("模型列表响应缺少 data 或 models 数组。")?
            .iter()
            .filter_map(|model| model["id"].as_str().or_else(|| model["name"].as_str()))
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    if models.len() > 2000 {
        return Err("模型列表项目过多，已拒绝加载。".into());
    }
    if models.is_empty() {
        return Err("接口没有返回可用模型。".into());
    }
    Ok(models)
}

#[derive(Clone, Serialize)]
struct TranslationEvent {
    request_id: u32,
    text: String,
}

fn request_body(config: &AppConfig, prompt: &str, text: &str) -> Value {
    let model = config.model.trim();
    let messages =
        json!([{ "role": "system", "content": prompt }, { "role": "user", "content": text }]);
    match config.api_mode {
        ApiMode::OpenaiChat => json!({"model": model, "messages": messages, "stream": true}),
        ApiMode::OpenaiResponses => {
            json!({"model": model, "instructions": prompt, "input": text, "stream": true})
        }
        ApiMode::Claude => {
            json!({"model": model, "system": prompt, "messages": [{"role": "user", "content": text}], "max_tokens": 4096, "stream": true})
        }
        ApiMode::Gemini => {
            json!({"systemInstruction": {"parts": [{"text": prompt}]}, "contents": [{"role": "user", "parts": [{"text": text}]}]})
        }
        ApiMode::Youdao => Value::Null,
    }
}

fn supports_reasoning_parameter(config: &AppConfig) -> bool {
    if config.api_mode != ApiMode::OpenaiChat {
        return false;
    }
    let model = config.model.to_ascii_lowercase();
    ["deepseek-v4", "deepseek-v3", "qwen3"]
        .iter()
        .any(|marker| model.contains(marker))
}

fn rejects_reasoning_parameter(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("enable_thinking")
        && [
            "unsupported",
            "not support",
            "unknown",
            "unrecognized",
            "extra field",
            "invalid parameter",
            "not allowed",
            "unexpected field",
            "additional property",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
}

fn authorized_stream_request(
    config: &AppConfig,
    endpoint: reqwest::Url,
    body: &Value,
) -> Result<reqwest::RequestBuilder, String> {
    let request = http_client()?
        .post(endpoint)
        .timeout(std::time::Duration::from_secs(60))
        .header("accept", "text/event-stream");
    let key = config.api_key.trim();
    Ok(match config.api_mode {
        ApiMode::OpenaiChat | ApiMode::OpenaiResponses => request.bearer_auth(key),
        ApiMode::Claude => request
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01"),
        ApiMode::Gemini => request.header("x-goog-api-key", key),
        ApiMode::Youdao => return Err("有道接口不支持流式请求。".into()),
    }
    .json(body))
}

fn decode_event(mode: ApiMode, data: &str) -> Result<(String, bool), String> {
    if data == "[DONE]" {
        return Ok((String::new(), true));
    }
    let value: Value = serde_json::from_str(data)
        .map_err(|_| "无法解析流式响应，请检查 API 模式与路径是否匹配。")?;
    let kind = value["type"].as_str().unwrap_or_default();
    if value.get("error").is_some_and(|error| !error.is_null())
        || matches!(kind, "error" | "response.failed" | "response.incomplete")
    {
        return Err("翻译服务返回流式错误或未完成译文。".into());
    }
    let done;
    let text = match mode {
        ApiMode::OpenaiChat => {
            let choice = &value["choices"][0];
            if matches!(
                choice["finish_reason"].as_str(),
                Some("length" | "content_filter")
            ) {
                return Err("翻译服务截断或拦截了译文。".into());
            }
            done = choice["finish_reason"].as_str() == Some("stop");
            choice["delta"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        }
        ApiMode::OpenaiResponses => {
            done = kind == "response.completed";
            if kind == "response.output_text.delta" {
                value["delta"].as_str().unwrap_or_default().to_string()
            } else {
                String::new()
            }
        }
        ApiMode::Claude => {
            if kind == "message_delta"
                && matches!(
                    value["delta"]["stop_reason"].as_str(),
                    Some("max_tokens" | "refusal")
                )
            {
                return Err("Claude 截断或拦截了译文。".into());
            }
            done = kind == "message_stop";
            let part = if kind == "content_block_start" {
                &value["content_block"]
            } else if kind == "content_block_delta" {
                &value["delta"]
            } else {
                &Value::Null
            };
            if matches!(part["type"].as_str(), Some("text" | "text_delta")) {
                part["text"].as_str().unwrap_or_default().to_string()
            } else {
                String::new()
            }
        }
        ApiMode::Gemini => {
            let candidate = &value["candidates"][0];
            if value["promptFeedback"]["blockReason"].is_string()
                || candidate["finishReason"]
                    .as_str()
                    .is_some_and(|reason| reason != "STOP" && reason != "FINISH_REASON_UNSPECIFIED")
            {
                return Err("Gemini 截断或拦截了译文。".into());
            }
            done = candidate["finishReason"].as_str() == Some("STOP");
            candidate["content"]["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|part| part["thought"].as_bool() != Some(true))
                .filter_map(|part| part["text"].as_str())
                .collect()
        }
        ApiMode::Youdao => {
            done = true;
            String::new()
        }
    };
    Ok((text, done))
}

#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    data: String,
}

impl Sse {
    fn read(
        &mut self,
        bytes: &[u8],
        mut emit: impl FnMut(&str) -> Result<bool, String>,
    ) -> Result<bool, String> {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            if self.line.len() + self.data.len() + part.len() > 1024 * 1024 {
                return Err("流式响应事件过大。".into());
            }
            self.line.extend_from_slice(part);
            if self.line.last() != Some(&b'\n') {
                continue;
            }
            let line = std::str::from_utf8(&self.line[..self.line.len() - 1])
                .map_err(|_| "流式响应不是有效的 UTF-8。")?
                .trim_end_matches('\r');
            if line.is_empty() && !self.data.is_empty() {
                let done = emit(self.data.trim_end_matches('\n'))?;
                self.data.clear();
                if done {
                    self.line.clear();
                    return Ok(true);
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                self.data.push('\n');
            }
            self.line.clear();
        }
        Ok(false)
    }
}

pub async fn translate(
    app: &AppHandle,
    config: &AppConfig,
    text: String,
    request_id: u32,
) -> Result<String, String> {
    translate_to(
        app,
        config,
        text,
        request_id,
        "translator",
        "translation://chunk",
    )
    .await
}

pub async fn translate_to(
    app: &AppHandle,
    config: &AppConfig,
    text: String,
    request_id: u32,
    window_label: &str,
    event_name: &str,
) -> Result<String, String> {
    translate_to_inner(
        app,
        config,
        text,
        request_id,
        window_label,
        event_name,
        None,
    )
    .await
}

pub async fn translate_to_with_first_chunk<F>(
    app: &AppHandle,
    config: &AppConfig,
    text: String,
    request_id: u32,
    window_label: &str,
    event_name: &str,
    on_first_chunk: F,
) -> Result<String, String>
where
    F: FnOnce(Duration) + Send + 'static,
{
    translate_to_inner(
        app,
        config,
        text,
        request_id,
        window_label,
        event_name,
        Some(Box::new(on_first_chunk)),
    )
    .await
}

async fn translate_to_inner(
    app: &AppHandle,
    config: &AppConfig,
    text: String,
    request_id: u32,
    window_label: &str,
    event_name: &str,
    mut on_first_chunk: Option<Box<dyn FnOnce(Duration) + Send>>,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("没有可翻译的文本。".into());
    }
    if config.api_mode == ApiMode::Youdao {
        return translate_youdao(config, &text).await;
    }
    if config.api_key.trim().is_empty() {
        return Err("请先在设置中填写并保存 API 密钥。".into());
    }
    let configured_prompt = config.system_prompt.trim();
    let prompt_template = if configured_prompt.is_empty() {
        crate::config::default_system_prompt()
    } else {
        configured_prompt.to_string()
    };
    let prompt = prompt_template.replace("{target_lang}", &config.target_language);
    let request_url = config.endpoint()?;
    let request_started = Instant::now();
    let mut body = request_body(config, &prompt, &text);
    if supports_reasoning_parameter(config) {
        body["enable_thinking"] = json!(config.reasoning_enabled);
    }
    let mut response = authorized_stream_request(config, request_url.clone(), &body)?
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "翻译服务响应超时，请重试。"
            } else {
                "无法连接翻译服务，请检查接口与网络。"
            }
        })?;
    if response.status() == reqwest::StatusCode::BAD_REQUEST
        && body.get("enable_thinking").is_some()
    {
        let error_body = response.text().await.unwrap_or_default();
        if rejects_reasoning_parameter(&error_body) {
            crate::startup_log(
                "translation API rejected enable_thinking; retrying once without optional field",
            );
            if let Some(object) = body.as_object_mut() {
                object.remove("enable_thinking");
            }
            response = authorized_stream_request(config, request_url.clone(), &body)?
                .send()
                .await
                .map_err(|error| {
                    if error.is_timeout() {
                        "翻译服务响应超时，请重试。"
                    } else {
                        "无法连接翻译服务，请检查接口与网络。"
                    }
                })?;
        } else {
            let detail = upstream_error_detail(
                &error_body,
                &[config.api_key.trim(), config.youdao_secret.trim()],
            );
            return Err(if detail.is_empty() {
                "翻译服务返回 HTTP 400。请检查接口、模型、密钥和服务权限。".into()
            } else {
                format!("翻译服务返回 HTTP 400：{detail}。请检查接口、模型、密钥和服务权限。")
            });
        }
    }
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        let detail =
            upstream_error_detail(&body, &[config.api_key.trim(), config.youdao_secret.trim()]);
        let endpoint = format!(
            "{}://{}{}",
            request_url.scheme(),
            request_url.host_str().unwrap_or(""),
            request_url.path()
        );
        crate::startup_log(&format!(
            "translation upstream HTTP {status} at {endpoint}; provider detail present: {}",
            !detail.is_empty()
        ));
        let hint = if status == 404 {
            "请检查 API 主机、路径以及该服务是否提供所选模型。"
        } else {
            "请检查接口、模型、密钥和服务权限。"
        };
        return Err(if detail.is_empty() {
            format!("翻译服务返回 HTTP {status}。{hint}")
        } else {
            format!("翻译服务返回 HTTP {status}：{detail}。{hint}")
        });
    }
    if !response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
        })
    {
        return Err(
            "接口未返回 SSE 流，请检查 API 模式和路径（Gemini 路径须包含 alt=sse）。".into(),
        );
    }
    let mut stream = response.bytes_stream();
    let mut parser = Sse::default();
    let mut full_text = String::new();
    let mut consume = |data: &str| {
        let (text, done) = decode_event(config.api_mode, data)?;
        if !text.is_empty() {
            if let Some(callback) = on_first_chunk.take() {
                callback(request_started.elapsed());
            }
            if full_text.len() + text.len() > 512 * 1024 {
                return Err("译文超出大小限制。".into());
            }
            full_text.push_str(&text);
            app.emit_to(
                window_label,
                event_name,
                TranslationEvent { request_id, text },
            )
            .map_err(|_| "无法显示流式译文。")?;
        }
        Ok(done)
    };
    let mut complete = false;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            if error.is_timeout() {
                "接收译文超时，请重试。"
            } else {
                "接收译文时连接中断，请重试。"
            }
        })?;
        if parser.read(&chunk, &mut consume)? {
            complete = true;
            break;
        }
    }
    if !complete {
        complete = parser.read(b"\n\n", &mut consume)?;
    }
    if !complete {
        return Err("翻译流提前结束，译文可能不完整。".into());
    }
    if full_text.trim().is_empty() {
        return Err("翻译服务未返回文本。".into());
    }
    Ok(full_text)
}

async fn translate_youdao(config: &AppConfig, text: &str) -> Result<String, String> {
    let app_key = config.youdao_app_key.trim();
    let secret = config.youdao_secret.trim();
    if app_key.is_empty() || secret.is_empty() {
        return Err("请先填写有道应用 ID 和应用密钥。".into());
    }
    let salt = format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "无法生成请求时间。")?
            .as_millis()
    );
    let curtime = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "无法生成请求时间。")?
        .as_secs()
        .to_string();
    let input = text.trim();
    let sign = youdao_v3_sign(app_key, secret, input, &salt, &curtime);
    let target = match config.target_language.as_str() {
        "英语" => "en",
        "日语" => "ja",
        "韩语" => "ko",
        "法语" => "fr",
        "德语" => "de",
        _ => "zh-CHS",
    };
    let endpoint = config.endpoint()?;
    let response = http_client()?
        .post(endpoint)
        .timeout(std::time::Duration::from_secs(30))
        .form(&[
            ("q", input),
            ("from", "auto"),
            ("to", target),
            ("appKey", app_key),
            ("salt", salt.as_str()),
            ("sign", sign.as_str()),
            ("signType", "v3"),
            ("curtime", curtime.as_str()),
        ])
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "有道翻译请求超时。"
            } else {
                "无法连接有道翻译服务。"
            }
        })?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<Value>(&body).ok().and_then(|value| {
            let code = value["errorCode"].as_str().unwrap_or_default();
            let message = value["msg"]
                .as_str()
                .or_else(|| value["errorMsg"].as_str())
                .unwrap_or_default();
            if code.is_empty() && message.is_empty() {
                None
            } else {
                Some(format!("有道错误码 {code}：{message}"))
            }
        });
        return Err(format!(
            "有道翻译返回 HTTP {status}。{}",
            detail.unwrap_or_else(|| "请确认应用 ID、应用密钥、服务权限和签名配置。".into())
        ));
    }
    let body: Value = response
        .json()
        .await
        .map_err(|_| "有道翻译响应不是有效 JSON。")?;
    if let Some(code) = body["errorCode"].as_str().filter(|code| *code != "0") {
        return Err(format!("有道翻译错误码：{code}。"));
    }
    let translation = body["translation"]
        .as_array()
        .ok_or("有道翻译没有返回译文。")?
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if translation.trim().is_empty() {
        return Err("有道翻译返回了空译文。".into());
    }
    Ok(translation)
}

fn youdao_v3_sign(app_key: &str, secret: &str, input: &str, salt: &str, curtime: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let sign_source = if chars.len() <= 20 {
        input.to_string()
    } else {
        format!(
            "{}{}{}",
            chars[..10].iter().collect::<String>(),
            chars.len(),
            chars[chars.len() - 10..].iter().collect::<String>()
        )
    };
    let sign_text = format!("{app_key}{sign_source}{salt}{curtime}{secret}");
    let mut hasher = Sha256::new();
    hasher.update(sign_text.as_bytes());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_four_provider_formats() {
        for (mode, delta, end) in [
            (
                ApiMode::OpenaiChat,
                r#"{"choices":[{"delta":{"content":"译"}}]}"#,
                "[DONE]",
            ),
            (
                ApiMode::OpenaiResponses,
                r#"{"type":"response.output_text.delta","delta":"译"}"#,
                r#"{"type":"response.completed"}"#,
            ),
            (
                ApiMode::Claude,
                r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"译"}}"#,
                r#"{"type":"message_stop"}"#,
            ),
            (
                ApiMode::Gemini,
                r#"{"candidates":[{"content":{"parts":[{"text":"思考","thought":true},{"text":"译"}]}}]}"#,
                r#"{"candidates":[{"finishReason":"STOP"}]}"#,
            ),
        ] {
            assert_eq!(decode_event(mode, delta).unwrap(), ("译".into(), false));
            assert!(decode_event(mode, end).unwrap().1);
        }
    }

    #[test]
    fn ignores_openai_reasoning_content() {
        let event =
            r#"{"choices":[{"delta":{"reasoning_content":"内部推理","content":"用户可见译文"}}]}"#;
        assert_eq!(
            decode_event(ApiMode::OpenaiChat, event).unwrap(),
            ("用户可见译文".into(), false)
        );
    }

    #[test]
    fn sse_handles_split_utf8_and_multiple_data_lines() {
        let mut parser = Sse::default();
        let mut output = Vec::new();
        for byte in "event: test\r\ndata: 译\r\ndata: 文\r\n\r\n".as_bytes() {
            parser
                .read(&[*byte], |event| {
                    output.push(event.to_string());
                    Ok(false)
                })
                .unwrap();
        }
        assert_eq!(output, ["译\n文"]);
    }

    #[test]
    fn model_discovery_does_not_include_keys_in_endpoint() {
        let config = AppConfig {
            api_mode: ApiMode::OpenaiChat,
            api_host: "https://example.test/v1".into(),
            api_path: "/chat/completions".into(),
            ..Default::default()
        };
        let endpoint = config.endpoint().unwrap();
        let base = endpoint.path().strip_suffix("/chat/completions").unwrap();
        assert_eq!(
            format!("{}/models", base.trim_end_matches('/')),
            "/v1/models"
        );
        assert!(endpoint.query().is_none());
    }

    #[test]
    fn youdao_v3_sign_uses_sha256_and_curtime() {
        let sign = youdao_v3_sign("app", "secret", "你好", "123", "456");
        let mut expected = Sha256::new();
        expected.update("app你好123456secret".as_bytes());
        assert_eq!(sign, format!("{:x}", expected.finalize()));
        assert_eq!(sign.len(), 64);
    }

    #[test]
    fn youdao_v3_sign_summarizes_long_unicode_text_by_characters() {
        let text = "你".repeat(24);
        let sign = youdao_v3_sign("a", "s", &text, "1", "2");
        let summarized = format!("{}24{}", "你".repeat(10), "你".repeat(10));
        let mut expected = Sha256::new();
        expected.update(format!("a{summarized}12s").as_bytes());
        assert_eq!(sign, format!("{:x}", expected.finalize()));
    }

    #[test]
    fn extracts_provider_error_and_redacts_saved_secret() {
        let detail = upstream_error_detail(
            r#"{"error":{"message":"model denied for sk-private"}}"#,
            &["sk-private"],
        );
        assert_eq!(detail, "model denied for [已隐藏]");
    }

    #[test]
    fn reasoning_payload_is_limited_to_siliconflow_supported_models() {
        let mut config = AppConfig {
            api_mode: ApiMode::OpenaiChat,
            api_host: "https://api.siliconflow.com/v1".into(),
            model: "deepseek-ai/DeepSeek-V4.1-Flash".into(),
            reasoning_enabled: false,
            ..Default::default()
        };
        assert!(supports_reasoning_parameter(&config));
        let mut body = request_body(&config, "prompt", "text");
        if supports_reasoning_parameter(&config) {
            body["enable_thinking"] = json!(config.reasoning_enabled);
        }
        assert_eq!(body["enable_thinking"], false);
        config.reasoning_enabled = true;
        let mut body = request_body(&config, "prompt", "text");
        if supports_reasoning_parameter(&config) {
            body["enable_thinking"] = json!(config.reasoning_enabled);
        }
        assert_eq!(body["enable_thinking"], true);
        config.api_host = "https://compatible-provider.example/v1".into();
        assert!(supports_reasoning_parameter(&config));
        config.model = "gpt-4o-mini".into();
        assert!(!supports_reasoning_parameter(&config));
        assert!(request_body(&config, "prompt", "text")
            .get("enable_thinking")
            .is_none());
    }

    #[test]
    fn reasoning_compatibility_retry_requires_explicit_unsupported_field_error() {
        assert!(rejects_reasoning_parameter("Unknown field enable_thinking"));
        assert!(rejects_reasoning_parameter(
            "enable_thinking is not supported"
        ));
        assert!(rejects_reasoning_parameter(
            "additional property enable_thinking is not allowed"
        ));
        assert!(!rejects_reasoning_parameter("invalid API key"));
    }
}

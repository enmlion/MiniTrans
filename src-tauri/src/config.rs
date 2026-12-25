use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf, sync::Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApiMode {
    #[default]
    OpenaiChat,
    OpenaiResponses,
    Claude,
    Gemini,
    Youdao,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppConfig {
    pub api_url: String,
    pub api_mode: ApiMode,
    pub api_host: String,
    pub api_path: String,
    #[serde(skip_serializing)]
    pub api_key: String,
    pub youdao_app_key: String,
    pub youdao_secret: String,
    pub model: String,
    pub target_language: String,
    pub enabled: bool,
    pub launch_at_login: bool,
    pub api_profiles: HashMap<String, ApiProfile>,
    #[serde(default = "default_system_prompt")]
    pub system_prompt: String,
    #[serde(default = "default_motion_level")]
    pub motion_level: String,
    #[serde(default = "default_loading_style")]
    pub loading_style: String,
    #[serde(default = "default_text_reveal_style")]
    pub text_reveal_style: String,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: u16,
    #[serde(default = "default_dictionary_ai_mode")]
    pub dictionary_ai_mode: String,
    #[serde(default)]
    pub reasoning_enabled: bool,
    #[serde(default)]
    pub custom_cache_dir: Option<String>,
    #[serde(default = "default_reading_engine")]
    pub reading_engine: String,
    #[serde(default = "default_tts_base_url")]
    pub tts_base_url: String,
    #[serde(default)]
    #[serde(skip_serializing)]
    pub tts_api_key: String,
    #[serde(default = "default_tts_model")]
    pub tts_model: String,
    #[serde(default = "default_tts_voice")]
    pub tts_voice: String,
    #[serde(default = "default_tts_voice_us")]
    pub tts_voice_us: String,
    #[serde(default)]
    pub tts_voice_uk: String,
    #[serde(default = "default_tts_accent")]
    pub tts_accent: String,
    #[serde(default = "default_tts_rate")]
    pub tts_rate: f32,
    #[serde(default)]
    pub tts_auto_pronounce: bool,
    #[serde(default)]
    pub tts_hover_pronounce: bool,
}

pub fn default_reading_engine() -> String {
    "system".into()
}

pub fn default_tts_base_url() -> String {
    "https://api.openai.com/v1".into()
}

pub fn default_tts_model() -> String {
    "tts-1".into()
}

pub fn default_tts_voice() -> String {
    "alloy".into()
}

pub fn default_tts_voice_us() -> String {
    "Beth_v3.1".into()
}

pub fn default_tts_accent() -> String {
    "us".into()
}

pub fn default_tts_rate() -> f32 {
    1.0
}

pub fn normalize_tts_base_url(value: &str) -> Result<String, String> {
    let mut base = value.trim().trim_end_matches('/').to_string();
    for suffix in ["/v1/audio/speech", "/audio/speech"] {
        if base.to_ascii_lowercase().ends_with(suffix) {
            base.truncate(base.len() - suffix.len());
            base = base.trim_end_matches('/').to_string();
            break;
        }
    }
    let mut url = reqwest::Url::parse(&base).map_err(|_| "TTS API Base URL 无效。".to_string())?;
    if !matches!(url.scheme(), "https" | "http")
        || (url.scheme() != "https"
            && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1")))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("TTS Base URL 请使用 HTTPS；本机回环地址允许 HTTP。".into());
    }
    let path = url.path().trim_end_matches('/');
    let speech_path = if path.ends_with("/v1") {
        format!("{path}/audio/speech")
    } else if path.is_empty() || path == "/" {
        "/v1/audio/speech".to_string()
    } else {
        format!("{path}/v1/audio/speech")
    };
    url.set_path(&speech_path);
    Ok(url.to_string())
}

pub fn default_dictionary_ai_mode() -> String {
    "auto".into()
}

pub fn default_motion_level() -> String {
    "medium".into()
}

pub fn default_loading_style() -> String {
    "decode".into()
}

pub fn default_text_reveal_style() -> String {
    "blur".into()
}

pub fn default_font_family() -> String {
    "harmony".into()
}

pub fn default_font_size() -> u16 {
    16
}

pub fn default_system_prompt() -> String {
    "你是一名专业翻译与词典助手。请自动识别输入内容的语言和类型，按以下规则用 {target_lang} 输出：\n\n【如果输入是单个单词（或极简短语）】\n请按以下结构给出精简词典解析（不要有多余寒暄）：\n先用一句话概括最常见的意思和词性，然后换行列出：\n- **词性**：...\n- **音标**：英 /.../，美 /.../（仅英文单词提供）\n- **常见搭配**：\n  - 搭配1（中文释义）\n  - 搭配2（中文释义）\n  - 搭配3（中文释义）\n- **例句**：英文例句。（中文翻译）\n\n【如果输入是句子或段落】\n请将其准确翻译为自然地道、符合母语者表达习惯的 {target_lang}。不要生硬、不要带有机翻感，保留原文格式、换行及专业术语，仅输出译文，其余任何解释或多余内容一概不输出。".into()
}

fn legacy_default_system_prompt() -> &'static str {
    "你是一名专业翻译。请自动识别输入内容的语言，并将其准确翻译为自然地道、符合母语者表达习惯的 {target_lang}。\n规则：\n1. 译文不要生硬、不要带有机翻感。\n2. 保留原文格式、换行以及专业术语。\n3. 仅输出译文，其余任何解释、问候或多余内容一概不输出。"
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ApiProfile {
    pub api_host: String,
    pub api_path: String,
    #[serde(skip_serializing)]
    pub api_key: String,
    #[serde(default, skip_serializing)]
    pub api_key_changed: bool,
    pub youdao_app_key: String,
    pub youdao_secret: String,
    pub model: String,
    pub models: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            api_url: "https://api.openai.com/v1/chat/completions".into(),
            api_mode: ApiMode::default(),
            api_host: String::new(),
            api_path: String::new(),
            api_key: String::new(),
            youdao_app_key: String::new(),
            youdao_secret: String::new(),
            model: "gpt-4o-mini".into(),
            target_language: "中文（简体）".into(),
            enabled: true,
            launch_at_login: false,
            api_profiles: HashMap::new(),
            system_prompt: default_system_prompt(),
            motion_level: default_motion_level(),
            loading_style: default_loading_style(),
            text_reveal_style: default_text_reveal_style(),
            font_family: default_font_family(),
            font_size: default_font_size(),
            dictionary_ai_mode: default_dictionary_ai_mode(),
            reasoning_enabled: false,
            custom_cache_dir: None,
            reading_engine: default_reading_engine(),
            tts_base_url: default_tts_base_url(),
            tts_api_key: String::new(),
            tts_model: default_tts_model(),
            tts_voice: default_tts_voice(),
            tts_voice_us: default_tts_voice_us(),
            tts_voice_uk: String::new(),
            tts_accent: default_tts_accent(),
            tts_rate: default_tts_rate(),
            tts_auto_pronounce: false,
            tts_hover_pronounce: false,
        }
    }
}

impl AppConfig {
    pub fn endpoint(&self) -> Result<reqwest::Url, String> {
        if self.api_mode == ApiMode::Youdao {
            return reqwest::Url::parse("https://openapi.youdao.com/api")
                .map_err(|_| "有道 API 地址无效。".into());
        }
        let path = self.api_path.trim();
        let raw = if self.api_host.trim().is_empty() {
            self.api_url.clone()
        } else {
            let host = reqwest::Url::parse(self.api_host.trim())
                .map_err(|_| "API 主机不是有效的网址。")?;
            if host.query().is_some()
                || host.fragment().is_some()
                || !path.starts_with('/')
                || path.starts_with("//")
                || path.contains('\\')
            {
                return Err("API 主机不能包含查询参数或片段，API 路径须以单个 / 开头。".into());
            }
            format!("{}{}", self.api_host.trim().trim_end_matches('/'), path)
        };
        let raw = if self.api_mode == ApiMode::Gemini && raw.contains("{model}") {
            let model = self
                .model
                .trim()
                .strip_prefix("models/")
                .unwrap_or(self.model.trim());
            if model.is_empty()
                || model == "."
                || model == ".."
                || !model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            {
                return Err("Gemini 模型名称无效。".into());
            }
            raw.replace("{model}", model)
        } else {
            raw
        };
        let url = reqwest::Url::parse(&raw).map_err(|_| "完整 API 地址无效。")?;
        let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if url.host().is_none()
            || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "请使用不含用户名、密码或片段的 HTTPS 地址；本机回环地址允许 HTTP。".into(),
            );
        }
        if url.query_pairs().any(|(name, _)| {
            ["key", "api_key", "apikey", "api-key", "access_token"]
                .iter()
                .any(|key| name.eq_ignore_ascii_case(key))
        }) {
            return Err("请将密钥填在 API 密钥栏，不要放在接口地址里。".into());
        }
        Ok(url)
    }
}

pub struct ConfigState(Mutex<AppConfig>);

impl ConfigState {
    pub fn new(config: AppConfig) -> Self {
        Self(Mutex::new(config))
    }

    pub fn get(&self) -> AppConfig {
        self.0.lock().expect("config mutex poisoned").clone()
    }

    pub fn set_motion_level(&self, level: String) -> Result<(), String> {
        if !matches!(level.as_str(), "off" | "low" | "medium" | "high") {
            return Err("动效强度值无效。".into());
        }
        self.0
            .lock()
            .map_err(|_| "设置状态不可用。".to_string())?
            .motion_level = level;
        Ok(())
    }

    pub fn set_loading_style(&self, style: String) -> Result<(), String> {
        if !matches!(style.as_str(), "decode" | "glide" | "shimmer" | "dots") {
            return Err("加载动画样式无效。".into());
        }
        self.0
            .lock()
            .map_err(|_| "设置状态不可用。".to_string())?
            .loading_style = style;
        Ok(())
    }

    pub fn set_text_reveal_style(&self, style: String) -> Result<(), String> {
        if !matches!(
            style.as_str(),
            "blur" | "scramble" | "wipe" | "slide" | "pop"
        ) {
            return Err("译文动效样式无效。".into());
        }
        self.0
            .lock()
            .map_err(|_| "设置状态不可用。".to_string())?
            .text_reveal_style = style;
        Ok(())
    }

    pub fn set_reading_typography(&self, family: String, size: u16) -> Result<(), String> {
        if !matches!(
            family.as_str(),
            "harmony" | "system" | "yahei" | "pingfang" | "serif" | "mono"
        ) {
            return Err("字体选项无效。".into());
        }
        if !matches!(size, 14 | 15 | 16 | 18 | 20) {
            return Err("字号选项无效。".into());
        }
        let mut config = self.0.lock().map_err(|_| "设置状态不可用。".to_string())?;
        config.font_family = family;
        config.font_size = size;
        Ok(())
    }

    pub fn save(&self, mut config: AppConfig) -> std::io::Result<()> {
        self.save_with_secret_updates(&mut config, false, false)
    }

    pub fn save_with_secret_updates(
        &self,
        config: &mut AppConfig,
        api_key_changed: bool,
        tts_api_key_changed: bool,
    ) -> std::io::Result<()> {
        let invalid = |message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message);
        if config.model.trim().is_empty() {
            return Err(invalid("请填写模型名称。".to_string()));
        }
        if !matches!(
            config.motion_level.as_str(),
            "off" | "low" | "medium" | "high"
        ) {
            return Err(invalid("动效强度值无效。".to_string()));
        }
        if !matches!(
            config.loading_style.as_str(),
            "decode" | "glide" | "shimmer" | "dots"
        ) {
            return Err(invalid("加载动画样式无效。".to_string()));
        }
        if !matches!(
            config.text_reveal_style.as_str(),
            "blur" | "scramble" | "wipe" | "slide" | "pop"
        ) {
            return Err(invalid("译文动效样式无效。".to_string()));
        }
        if !matches!(
            config.font_family.as_str(),
            "harmony" | "system" | "yahei" | "pingfang" | "serif" | "mono"
        ) {
            return Err(invalid("字体选项无效。".to_string()));
        }
        if !matches!(config.font_size, 14 | 15 | 16 | 18 | 20) {
            return Err(invalid("字号选项无效。".to_string()));
        }
        if !matches!(config.dictionary_ai_mode.as_str(), "auto" | "manual") {
            return Err(invalid("词典 AI 讲解模式无效。".to_string()));
        }
        if !matches!(config.reading_engine.as_str(), "system" | "tts-api") {
            return Err(invalid("朗读引擎选项无效。".to_string()));
        }
        if config.tts_model.trim().is_empty() || config.tts_voice_us.trim().is_empty() {
            return Err(invalid("请填写 TTS 模型名称和音色。".to_string()));
        }
        if !matches!(config.tts_accent.as_str(), "uk" | "us") {
            return Err(invalid("默认发音选项无效。".to_string()));
        }
        if ![0.5_f32, 1.0, 1.5].contains(&config.tts_rate) {
            return Err(invalid("发音速度选项无效。".to_string()));
        }
        config.tts_voice = config.tts_voice_us.clone();
        config.tts_base_url = normalize_tts_base_url(&config.tts_base_url).map_err(invalid)?;
        if config.api_host.trim().is_empty() {
            return Err(invalid("请填写 API 主机。".to_string()));
        }
        config.api_url = config.endpoint().map_err(invalid)?.to_string();
        let current_mode = serde_json::to_value(config.api_mode)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "openai-chat".to_string());
        let previous = self
            .0
            .lock()
            .map_err(|_| invalid("设置状态不可用。".to_string()))?
            .clone();
        let mut credential_changes = Vec::<(String, Option<String>, Option<String>)>::new();

        for (mode, profile) in &mut config.api_profiles {
            let account = api_key_account(mode);
            if profile.api_key_changed {
                let old_secret = read_secret(&account)?;
                let new_secret = (!profile.api_key.is_empty()).then(|| profile.api_key.clone());
                credential_changes.push((account, old_secret, new_secret));
            } else if let Some(stored) = read_secret(&account)? {
                profile.api_key = stored;
            } else {
                profile.api_key = previous
                    .api_profiles
                    .get(mode)
                    .map(|old_profile| old_profile.api_key.clone())
                    .unwrap_or_default();
                if !profile.api_key.is_empty() {
                    credential_changes.push((account, None, Some(profile.api_key.clone())));
                }
            }
            profile.api_key_changed = false;
        }

        let active_account = api_key_account(&current_mode);
        if api_key_changed {
            credential_changes.push((
                active_account.clone(),
                read_secret(&active_account)?,
                (!config.api_key.is_empty()).then(|| config.api_key.clone()),
            ));
        } else if let Some(stored) = read_secret(&active_account)? {
            config.api_key = stored;
        } else if let Some(profile) = config.api_profiles.get(&current_mode) {
            config.api_key = profile.api_key.clone();
        } else if previous.api_mode == config.api_mode {
            config.api_key = previous.api_key.clone();
        } else {
            config.api_key.clear();
        }
        if !api_key_changed
            && !config.api_key.is_empty()
            && !credential_changes
                .iter()
                .any(|(account, _, _)| account == &active_account)
        {
            credential_changes.push((active_account.clone(), None, Some(config.api_key.clone())));
        }

        let previous_tts_secret = read_secret("tts-api-key")?;
        if tts_api_key_changed {
            credential_changes.push((
                "tts-api-key".to_string(),
                previous_tts_secret,
                (!config.tts_api_key.is_empty()).then(|| config.tts_api_key.clone()),
            ));
        } else if let Some(stored) = previous_tts_secret {
            config.tts_api_key = stored;
        } else {
            config.tts_api_key = previous.tts_api_key.clone();
            if !config.tts_api_key.is_empty() {
                credential_changes.push((
                    "tts-api-key".to_string(),
                    None,
                    Some(config.tts_api_key.clone()),
                ));
            }
        }

        let models = config
            .api_profiles
            .get(&current_mode)
            .map(|profile| profile.models.clone())
            .unwrap_or_default();
        config.api_profiles.insert(
            current_mode,
            ApiProfile {
                api_host: config.api_host.clone(),
                api_path: config.api_path.clone(),
                api_key: config.api_key.clone(),
                api_key_changed: false,
                youdao_app_key: config.youdao_app_key.clone(),
                youdao_secret: config.youdao_secret.clone(),
                model: config.model.clone(),
                models,
            },
        );

        let mut applied_credentials = Vec::<(String, Option<String>)>::new();
        for (account, old_secret, new_secret) in credential_changes {
            let result = match new_secret {
                Some(secret) => write_secret(&account, &secret),
                None => delete_secret(&account),
            };
            if let Err(error) = result {
                let mut rollback_failed = false;
                for (rollback_account, rollback_secret) in applied_credentials.into_iter().rev() {
                    let rollback = match rollback_secret {
                        Some(secret) => write_secret(&rollback_account, &secret),
                        None => delete_secret(&rollback_account),
                    };
                    rollback_failed |= rollback.is_err();
                }
                if rollback_failed {
                    return Err(std::io::Error::other(
                        "凭据保存失败且回滚未完成。请重新保存密钥设置。",
                    ));
                }
                return Err(error);
            }
            applied_credentials.push((account, old_secret));
        }

        if let Err(error) = save(config) {
            let mut rollback_failed = false;
            for (account, previous_secret) in applied_credentials.into_iter().rev() {
                let rollback = match previous_secret {
                    Some(secret) => write_secret(&account, &secret),
                    None => delete_secret(&account),
                };
                rollback_failed |= rollback.is_err();
            }
            if rollback_failed {
                return Err(std::io::Error::other(
                    "配置保存失败且凭据回滚未完成。请重新保存密钥设置。",
                ));
            }
            return Err(error);
        }
        *self.0.lock().expect("config mutex poisoned") = config.clone();
        Ok(())
    }
}

fn api_key_account(mode: &str) -> String {
    format!("api-key:{mode}")
}

fn read_secret(account: &str) -> std::io::Result<Option<String>> {
    crate::secrets::get(account).map_err(std::io::Error::other)
}

fn write_secret(account: &str, secret: &str) -> std::io::Result<()> {
    if secret.is_empty() {
        delete_secret(account)
    } else {
        crate::secrets::set(account, secret).map_err(std::io::Error::other)
    }
}

fn delete_secret(account: &str) -> std::io::Result<()> {
    crate::secrets::delete(account).map_err(std::io::Error::other)
}

fn migrate_legacy_secrets(config: &mut AppConfig) -> std::io::Result<()> {
    let current_mode = serde_json::to_value(config.api_mode)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "openai-chat".to_string());
    let mut modes = config.api_profiles.keys().cloned().collect::<Vec<_>>();
    if !modes.iter().any(|mode| mode == &current_mode) {
        modes.push(current_mode.clone());
    }

    for mode in modes {
        let account = api_key_account(&mode);
        let secure = read_secret(&account)?;
        let profile_secret = config
            .api_profiles
            .get(&mode)
            .map(|profile| profile.api_key.clone())
            .unwrap_or_default();
        let legacy = if !profile_secret.is_empty() {
            profile_secret
        } else if mode == current_mode {
            config.api_key.clone()
        } else {
            String::new()
        };
        let secret = match secure {
            Some(secret) => secret,
            None if !legacy.is_empty() => {
                crate::secrets::set(&account, &legacy).map_err(std::io::Error::other)?;
                legacy
            }
            None => String::new(),
        };
        if let Some(profile) = config.api_profiles.get_mut(&mode) {
            profile.api_key = secret.clone();
            profile.api_key_changed = false;
        }
        if mode == current_mode {
            config.api_key = secret;
        }
    }

    match read_secret("tts-api-key")? {
        Some(secret) => config.tts_api_key = secret,
        None if !config.tts_api_key.is_empty() => {
            crate::secrets::set("tts-api-key", &config.tts_api_key)
                .map_err(std::io::Error::other)?;
        }
        None => {}
    }
    Ok(())
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("MiniTrans").join("config.json"))
}

pub fn load() -> AppConfig {
    let stored_bytes = path().and_then(|path| fs::read(path).ok());
    let has_voice_us = stored_bytes
        .as_deref()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .is_some_and(|value| value.get("ttsVoiceUs").is_some());
    let mut config: AppConfig = stored_bytes
        .as_deref()
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_default();
    if !has_voice_us && !config.tts_voice.trim().is_empty() && config.tts_voice != "alloy" {
        config.tts_voice_us = config.tts_voice.clone();
    }
    if config.system_prompt == legacy_default_system_prompt() {
        config.system_prompt = default_system_prompt();
    }
    if migrate_legacy_secrets(&mut config).is_ok() {
        let _ = save(&config);
    }
    config
}

pub fn save(config: &AppConfig) -> std::io::Result<()> {
    let Some(path) = path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(config).map_err(std::io::Error::other)?;
    let temp_path = path.with_extension(format!("json.tmp-{}", std::process::id()));
    fs::write(&temp_path, bytes)?;
    match fs::rename(&temp_path, &path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp_path);
            Err(std::io::Error::other(format!(
                "配置文件替换失败，原配置已保留：{error}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_address_is_preserved() {
        let config: AppConfig =
            serde_json::from_str(r#"{"apiUrl":"https://example.test/gateway/chat/completions"}"#)
                .unwrap();
        assert_eq!(config.api_mode, ApiMode::OpenaiChat);
        assert_eq!(config.dictionary_ai_mode, "auto");
        assert!(!config.reasoning_enabled);
        assert_eq!(
            config.endpoint().unwrap().as_str(),
            "https://example.test/gateway/chat/completions"
        );
    }

    #[test]
    fn normalizes_tts_speech_endpoint_and_rejects_insecure_remote_http() {
        assert_eq!(
            normalize_tts_base_url("https://example.test/v1/").unwrap(),
            "https://example.test/v1/audio/speech"
        );
        assert_eq!(
            normalize_tts_base_url("https://example.test/v1/audio/speech/").unwrap(),
            "https://example.test/v1/audio/speech"
        );
        assert_eq!(
            normalize_tts_base_url("http://localhost:8080").unwrap(),
            "http://localhost:8080/v1/audio/speech"
        );
        assert!(normalize_tts_base_url("http://example.test/v1").is_err());
    }

    #[test]
    fn joins_gemini_model_path_and_rejects_credentials_in_query() {
        let mut config = AppConfig {
            api_mode: ApiMode::Gemini,
            api_host: "https://example.test/v1beta/".into(),
            api_path: "/models/{model}:streamGenerateContent?alt=sse".into(),
            model: "models/gemini-2.5-flash".into(),
            ..Default::default()
        };
        assert_eq!(
            config.endpoint().unwrap().as_str(),
            "https://example.test/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
        );
        config.api_path.push_str("&key=not-a-real-key");
        assert!(config.endpoint().is_err());
    }

    #[test]
    fn migrates_only_the_previous_builtin_prompt() {
        let mut config = AppConfig {
            system_prompt: legacy_default_system_prompt().into(),
            ..Default::default()
        };
        if config.system_prompt == legacy_default_system_prompt() {
            config.system_prompt = default_system_prompt();
        }
        assert!(config.system_prompt.contains("专业翻译与词典助手"));
        let custom = "保留我的自定义提示词";
        let mut config = AppConfig {
            system_prompt: custom.into(),
            ..Default::default()
        };
        if config.system_prompt == legacy_default_system_prompt() {
            config.system_prompt = default_system_prompt();
        }
        assert_eq!(config.system_prompt, custom);
    }

    #[test]
    fn secure_keys_are_not_serialized_to_config_json() {
        let mut config = AppConfig::default();
        config.api_key = "api-secret".into();
        config.tts_api_key = "tts-secret".into();
        let profile = ApiProfile {
            api_key: "profile-secret".into(),
            ..Default::default()
        };
        config.api_profiles.insert("openai-chat".into(), profile);
        let value = serde_json::to_value(config).unwrap();
        assert!(value.get("apiKey").is_none());
        assert!(value.get("ttsApiKey").is_none());
        assert!(value["apiProfiles"]["openai-chat"].get("apiKey").is_none());
    }
}

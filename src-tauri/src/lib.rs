mod cache_storage;
mod config;
mod dictionary;
mod secrets;
mod selection;
mod translator;
mod tray;

static TRANSLATION_PINNED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SETTINGS_CENTERED_ONCE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SETTINGS_WINDOW_CREATE_LOCK: Mutex<()> = Mutex::new(());
static TRANSLATOR_CENTERED_ONCE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PENDING_DICTIONARY_SELECTION: Mutex<Option<String>> = Mutex::new(None);

use config::AppConfig;
use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};

#[derive(Default)]
struct TranslationState(Mutex<Option<(u32, Arc<AtomicBool>)>>);

#[derive(Default)]
struct DictionaryAiState(TranslationState);

#[derive(Default)]
struct DictionaryTextTranslationState(TranslationState);

#[derive(Default)]
struct ExpressionCorrectionState(TranslationState);

#[derive(Default)]
struct SentenceToolState(TranslationState);

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ExpressionCorrection {
    has_error: bool,
    original: String,
    problematic_text: Option<String>,
    corrected: String,
    reason: String,
}

#[derive(serde::Deserialize)]
struct ExpressionCorrectionModelResponse {
    has_error: bool,
    problematic_text: Option<String>,
    corrected: Option<String>,
    reason: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SentenceToolResult {
    tool: String,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    versions: Vec<WritingUpgrade>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WritingUpgrade {
    label: String,
    text: String,
    explanation: String,
}

#[derive(Default)]
struct DictionaryDownloadState(Mutex<Option<(u32, Arc<AtomicBool>)>>);

impl DictionaryDownloadState {
    fn begin(&self, request_id: u32) -> Arc<AtomicBool> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut active = self.0.lock().expect("dictionary download mutex poisoned");
        if let Some((_, previous)) = active.replace((request_id, cancelled.clone())) {
            previous.store(true, Ordering::Release);
        }
        cancelled
    }

    fn cancel(&self, request_id: u32) {
        if let Some((active_id, cancelled)) = self
            .0
            .lock()
            .expect("dictionary download mutex poisoned")
            .as_ref()
        {
            if *active_id == request_id {
                cancelled.store(true, Ordering::Release);
            }
        }
    }

    fn finish(&self, request_id: u32) {
        let mut active = self.0.lock().expect("dictionary download mutex poisoned");
        if active
            .as_ref()
            .is_some_and(|(active_id, _)| *active_id == request_id)
        {
            *active = None;
        }
    }
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DictionaryDownloadProgress {
    request_id: u32,
    stage: String,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    percent: u8,
    message: String,
}

struct DictionaryDownloadFiles {
    archive: std::path::PathBuf,
    database: std::path::PathBuf,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WordCacheExport {
    version: u32,
    exported_at: String,
    #[serde(rename = "type")]
    export_type: String,
    items: Vec<dictionary::AiCacheRecord>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheWordPreview {
    words: Vec<String>,
    duplicates: usize,
    cached: usize,
    pending: usize,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheGenerationProgress {
    task_id: u32,
    state: String,
    total: usize,
    completed: usize,
    skipped_cached: usize,
    failed_words: Vec<String>,
    current_words: Vec<String>,
}

struct CacheGenerationTask {
    id: u32,
    total: usize,
    words: Mutex<Option<Vec<String>>>,
    next: std::sync::atomic::AtomicUsize,
    completed: std::sync::atomic::AtomicUsize,
    skipped_cached: std::sync::atomic::AtomicUsize,
    remaining_workers: std::sync::atomic::AtomicUsize,
    paused: AtomicBool,
    stopped: AtomicBool,
    state: Mutex<String>,
    failed_words: Mutex<Vec<String>>,
    current_words: Mutex<Vec<String>>,
}

#[derive(Default)]
struct CacheGenerationManager(Mutex<Option<Arc<CacheGenerationTask>>>);

impl CacheGenerationTask {
    fn progress(&self) -> CacheGenerationProgress {
        CacheGenerationProgress {
            task_id: self.id,
            state: self
                .state
                .lock()
                .map(|value| value.clone())
                .unwrap_or_else(|_| "error".into()),
            total: self.total,
            completed: self.completed.load(Ordering::Acquire),
            skipped_cached: self.skipped_cached.load(Ordering::Acquire),
            failed_words: self
                .failed_words
                .lock()
                .map(|value| value.clone())
                .unwrap_or_default(),
            current_words: self
                .current_words
                .lock()
                .map(|value| value.clone())
                .unwrap_or_default(),
        }
    }
}

static CACHE_GENERATION_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

impl Drop for DictionaryDownloadFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.archive);
        let _ = std::fs::remove_file(&self.database);
    }
}

impl TranslationState {
    fn begin(&self, request_id: u32) -> Arc<AtomicBool> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut active = self.0.lock().expect("translation state mutex poisoned");
        if let Some((_, previous)) = active.replace((request_id, cancelled.clone())) {
            previous.store(true, Ordering::Release);
        }
        cancelled
    }

    fn cancel(&self, request_id: u32) {
        if let Some((active_id, cancelled)) = self
            .0
            .lock()
            .expect("translation state mutex poisoned")
            .as_ref()
        {
            if *active_id == request_id {
                cancelled.store(true, Ordering::Release);
            }
        }
    }

    fn cancel_active(&self) {
        if let Some((_, cancelled)) = self
            .0
            .lock()
            .expect("translation state mutex poisoned")
            .as_ref()
        {
            cancelled.store(true, Ordering::Release);
        }
    }

    fn finish(&self, request_id: u32) {
        let mut active = self.0.lock().expect("translation state mutex poisoned");
        if active
            .as_ref()
            .is_some_and(|(active_id, _)| *active_id == request_id)
        {
            *active = None;
        }
    }
}

async fn wait_for_cancellation(cancelled: Arc<AtomicBool>) {
    while !cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
}

#[tauri::command]
fn get_config(state: State<'_, config::ConfigState>) -> serde_json::Value {
    let config = state.get();
    let api_key_configured = !config.api_key.is_empty();
    let tts_api_key_configured = !config.tts_api_key.is_empty();
    let mut response = serde_json::to_value(&config).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(object) = response.as_object_mut() {
        object.insert(
            "apiKeyConfigured".into(),
            serde_json::Value::Bool(api_key_configured),
        );
        object.insert(
            "ttsApiKeyConfigured".into(),
            serde_json::Value::Bool(tts_api_key_configured),
        );
        if let Some(profiles) = object
            .get_mut("apiProfiles")
            .and_then(|value| value.as_object_mut())
        {
            for (mode, profile) in profiles {
                let configured = config
                    .api_profiles
                    .get(mode)
                    .is_some_and(|entry| !entry.api_key.is_empty());
                if let Some(profile) = profile.as_object_mut() {
                    profile.insert(
                        "apiKeyConfigured".into(),
                        serde_json::Value::Bool(configured),
                    );
                }
            }
        }
    }
    response
}

#[tauri::command]
fn get_reading_engine(state: State<'_, config::ConfigState>) -> String {
    state.get().reading_engine
}

#[tauri::command]
fn save_config(
    mut config: AppConfig,
    api_key_changed: Option<bool>,
    tts_api_key_changed: Option<bool>,
    state: State<'_, config::ConfigState>,
) -> Result<(), String> {
    state
        .save_with_secret_updates(
            &mut config,
            api_key_changed.unwrap_or(false),
            tts_api_key_changed.unwrap_or(false),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn cache_storage_info(
    app: tauri::AppHandle,
    config_state: State<'_, config::ConfigState>,
) -> cache_storage::CacheStorageInfo {
    let paths = cache_storage::resolve_cache_paths(&app, &config_state.get());
    cache_storage::CacheStorageInfo::from(&paths)
}

#[tauri::command]
fn set_cache_directory(
    app: tauri::AppHandle,
    custom_cache_dir: Option<String>,
    config_state: State<'_, config::ConfigState>,
    dictionary: State<'_, dictionary::DictionaryState>,
) -> Result<cache_storage::CacheStorageInfo, String> {
    let custom_cache_dir = custom_cache_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty());
    if let Some(path) = custom_cache_dir.as_deref() {
        cache_storage::validate_cache_root(std::path::Path::new(path))?;
    }
    let old_config = config_state.get();
    let old_paths = cache_storage::resolve_cache_paths(&app, &old_config);
    let mut new_config = old_config.clone();
    new_config.custom_cache_dir = custom_cache_dir;
    let new_paths = cache_storage::resolve_cache_paths(&app, &new_config);
    if new_config.custom_cache_dir.is_some()
        && new_paths.source != cache_storage::CacheLocationSource::Custom
    {
        return Err("所选自定义目录不可写，缓存位置未更改。".into());
    }
    if old_paths.tts_dir.is_dir() && old_paths.tts_dir != new_paths.tts_dir {
        cache_storage::copy_directory_atomic(&old_paths.tts_dir, &new_paths.tts_dir)?;
    }

    dictionary.relocate(new_paths.dictionary_dir.clone())?;
    if let Err(error) = config_state.save(new_config) {
        if let Err(rollback_error) = dictionary.relocate(old_paths.dictionary_dir) {
            startup_log(&format!(
                "cache directory rollback failed: {rollback_error}"
            ));
        }
        return Err(format!("保存缓存目录配置失败：{error}"));
    }
    Ok(cache_storage::CacheStorageInfo::from(&new_paths))
}

#[tauri::command]
fn open_cache_directory(
    app: tauri::AppHandle,
    config_state: State<'_, config::ConfigState>,
) -> Result<(), String> {
    let root = cache_storage::resolve_cache_root(&app, &config_state.get());
    cache_storage::validate_cache_root(&root)?;
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(&root)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法打开缓存目录 {}：{error}", root.display()))
}

#[tauri::command]
fn set_motion_level(
    level: String,
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
) -> Result<(), String> {
    state.set_motion_level(level.clone())?;
    app.emit("minitrans://motion-level", level)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_text_reveal_style(
    style: String,
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
) -> Result<(), String> {
    state.set_text_reveal_style(style.clone())?;
    app.emit("minitrans://text-reveal-style", style)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_reading_typography(
    family: String,
    size: u16,
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
) -> Result<(), String> {
    state.set_reading_typography(family.clone(), size)?;
    app.emit(
        "minitrans://reading-typography",
        serde_json::json!({ "family": family, "size": size }),
    )
    .map_err(|error| error.to_string())
}

const DICTIONARY_LOOKUP_SCHEMA: &str = r#"你是一名英语词典老师。请围绕用户给出的英文单词或常见短语，严格只输出合法 JSON，不要包含 ```json 包裹或额外解释。字段如下：
{
  "word": "原词",
  "shortDef": "完整的最常用词性 + 2 到 4 个核心中文义项，不用省略号截断",
  "uk_phonetic": "/.../",
  "us_phonetic": "/.../",
  "tags": ["与当前学习模式相关的标签"],
  "word_forms": "复数 xxx；第三人称单数 xxx；过去式 xxx；过去分词 xxx（无则留空字符串）",
  "summary": "当前模式下的简明核心说明，不重复 shortDef",
  "summary_highlight": "当前模式最值得注意的一句用法、表达或辨析，不使用其它模式专属术语",
  "context_tips": ["简短语境提示"],
  "collocations": [{"phrase": "常用搭配", "note": "简短中文释义或使用提醒"}],
  "phrases": [{"en": "短语", "zh": "中文释义"}],
  "synonyms": [{"word": "同近义词", "pos": "词性", "meaning": "中文释义与细微辨析"}],
  "etymology": "简洁易记的词源或记忆提示（控制在 80 字内）"
}
所有 `collocations`、`phrases`、例句和英文用法都必须同时包含中文翻译。不要只输出纯英文，不要用分号把多条短语或例句拼成一行。使用直白中文和自然例句，不添加年级、考试标签或无关板块。"#;

fn dictionary_chinese_term_lookup_prompt() -> String {
    format!(
        "你是中译英词典。用户会输入一个中文单词或短语。请只输出合法 JSON，不要 Markdown 围栏或额外文字，结构如下：\n{{\n  \"word\": \"最核心、最常用的英文对应词或短语\",\n  \"shortDef\": \"简短中文核心义项\",\n  \"uk_phonetic\": \"单个英文词的英式音标；短语留空\",\n  \"us_phonetic\": \"单个英文词的美式音标；短语留空\",\n  \"definitions\": [{{\"pos\": \"n.\", \"meaning\": \"rice; cooked rice（煮熟的米饭）\"}}],\n  \"word_forms\": \"严格默认留空；不可数名词、短语和不常见变形必须留空\"\n}}\nword 必须是英文译文，不能填回中文释义。优先给出一个准确英文对应词或短语。definitions 用中文词性说明该中文词最自然的英文对应及必要的简短语义区别。只有常见、规则且确实适用于当前意义的可数名词或动词形式才可填词形，其他情况留空。短语的两个音标字段和词形字段都留空。不要编造多个词义或冷门变形。"
    )
}

fn contains_chinese(text: &str) -> bool {
    text.chars().any(
        |character| matches!(character as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF),
    )
}

fn english_expression_correction_prompt() -> String {
    format!(
        "你是英文表达校对助手。判断用户给出的英文句子或短语是否有明显语法、拼写、单复数、冠词或不自然的中式表达错误。若输入不是英文，或只是单个英文单词，返回 `{{\"has_error\":false}}`。只纠正明确错误，不要把正确、自然的表达改写成另一种风格。特别注意泛指可数名词的单复数，例如 `I like cat` 应改为 `I like cats.`。正确时只返回 JSON `{{\"has_error\":false}}`。有明显错误时只返回 JSON，格式为 `{{\"has_error\":true,\"problematic_text\":\"原句中出错的最短连续片段\",\"corrected\":\"完整且自然的正确英文句子\",\"reason\":\"用中文说明原因，1 至 2 句\"}}`。problematic_text 必须是用户原句中逐字出现的连续片段。不要翻译，不要 Markdown，不要添加 JSON 以外的内容。说明保持简短，必要时点明相关语法。",
    )
}

fn is_english_expression_candidate(text: &str) -> bool {
    !contains_chinese(text)
        && text
            .split_whitespace()
            .filter(|word| !word.is_empty())
            .count()
            >= 2
        && text
            .chars()
            .any(|character| character.is_ascii_alphabetic())
}

fn parse_expression_correction(original: &str, response: &str) -> Option<ExpressionCorrection> {
    let start = response.find('{')?;
    let end = response.rfind('}')?;
    let parsed: ExpressionCorrectionModelResponse =
        serde_json::from_str(&response[start..=end]).ok()?;
    if !parsed.has_error {
        return None;
    }
    let corrected = parsed.corrected?.trim().to_string();
    let reason = parsed.reason?.trim().to_string();
    if corrected.is_empty() || reason.is_empty() {
        return None;
    }
    let problematic_text = parsed
        .problematic_text
        .map(|problem| problem.trim().to_string())
        .filter(|problem| !problem.is_empty() && original.contains(problem));
    Some(ExpressionCorrection {
        has_error: true,
        original: original.trim().to_string(),
        problematic_text,
        corrected,
        reason,
    })
}

fn sentence_tool_prompt(tool: &str) -> Result<String, String> {
    match tool {
        "grammar" => Ok(format!(
            "你是英语句法分析老师。请分析用户给出的英文长句，只输出合法 JSON，禁止 Markdown 围栏。固定结构为 {{\"tool\":\"grammar\",\"markdown\":\"...\"}}。markdown 必须包含三个三级标题：`### 句子主干`、`### 修饰成分`、`### 直译与意译`。第一部分标出主语、谓语、宾语或表语并简译主干。第二部分用简洁列表说明从句、非谓语、插入语或同位语修饰谁、起什么作用。第三部分同时给出紧扣结构的直译与自然意译。遇到倒装、省略或非谓语结构时，简明说明它们在句中的作用。只分析句法，不重新翻译或改写整段。"
        )),
        "upgrade" => Ok(format!(
            "你是中英文写作老师。保留原句核心意思，不添加无关信息。只输出合法 JSON，禁止 Markdown 围栏，结构为 {{\"tool\":\"upgrade\",\"versions\":[{{\"label\":\"版本 A\",\"text\":\"...\",\"explanation\":\"...\"}},{{\"label\":\"版本 B\",\"text\":\"...\",\"explanation\":\"...\"}}]}}。必须且只能给两个升级版本。版本 A 是自然地道的进阶表达，适合日常书面语。版本 B 稍显正式、凝练，适当使用准确的词汇替换或句式。每个 explanation 用一至两句中文点出改进之处。若输入为中文，两版 text 必须是英文；若输入为英文，两版 text 仍为英文。严禁只返回原句或单词。"
        )),
        _ => Err("未知的句子工具类型。".into()),
    }
}

fn parse_sentence_tool_result(tool: &str, response: &str) -> Result<SentenceToolResult, String> {
    let start = response
        .find('{')
        .ok_or_else(|| "工具响应缺少 JSON 对象。".to_string())?;
    let end = response
        .rfind('}')
        .ok_or_else(|| "工具响应缺少 JSON 结束符。".to_string())?;
    let mut result: SentenceToolResult = serde_json::from_str(&response[start..=end])
        .map_err(|_| "工具响应格式不正确，请重试。".to_string())?;
    if result.tool != tool {
        return Err("工具响应类型不匹配，请重试。".into());
    }
    match tool {
        "grammar"
            if result
                .markdown
                .as_ref()
                .is_some_and(|markdown| !markdown.trim().is_empty()) => {}
        "upgrade"
            if result.versions.len() == 2
                && result.versions.iter().all(|version| {
                    !version.label.trim().is_empty()
                        && !version.text.trim().is_empty()
                        && !version.explanation.trim().is_empty()
                }) => {}
        "grammar" => return Err("语法拆解未返回有效内容，请重试。".into()),
        "upgrade" => return Err("写作升级未返回两个完整版本，请重试。".into()),
        _ => return Err("未知的句子工具类型。".into()),
    }
    result.tool = tool.to_string();
    if let Some(markdown) = result.markdown.as_mut() {
        *markdown = markdown.trim().to_string();
    }
    for version in &mut result.versions {
        version.label = version.label.trim().to_string();
        version.text = version.text.trim().to_string();
        version.explanation = version.explanation.trim().to_string();
    }
    Ok(result)
}

fn dictionary_translation_target_language(direction: &str, source_text: &str) -> &'static str {
    if source_text.chars().any(
        |character| matches!(character as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF),
    ) {
        // A Chinese character is an explicit source-language signal. Keep the
        // route Chinese-to-English even if the visible selector is stale or set
        // to the reverse direction.
        return "英语";
    }
    match direction {
        "汉译英" => "英语",
        "英译汉" => "中文（简体）",
        _ => "中文（简体）",
    }
}

fn dictionary_chinese_translation_prompt(style: &str, user_prompt: &str) -> String {
    format!(
        "{}\n\n你是中译英翻译助手。用户输入可能是中文单词、中文短语或中文句子，目标语言严格锁定为英语。第一行必须直接给出准确、自然、常用的英文译文，确保英文译文是结果主体。中文单词或短语优先给出最合适的英文表达，确有帮助时可在第二行给一个简短替代表达；中文句子完整保留原意和语气。必要时可在译文后追加至多一句简洁中文学习提示，不要为了填充内容强行补充。严禁输出音标、词性、复数、三单、过去式、过去分词、词源、固定词典栏目或 JSON 字段。不要输出标题、Markdown 代码块或源文本复述。\n\n{}",
        dictionary_translation_style_guidance(style),
        user_prompt.trim(),
    )
}

fn selection_sentence_prompt(target_language: &str) -> String {
    format!(
        "你是专业翻译。请把用户提供的完整句子或段落准确翻译成{target_language}，保留原意、语气和标点。只输出完整译文，不要做词典释义、词性分析、例句、词汇解释或源语言改写。"
    )
}

fn dictionary_translation_style_guidance(style: &str) -> &'static str {
    match style {
        "casual" => "译文使用自然口语语气，简洁流畅。",
        "formal" => "译文使用专业、严谨的语气，准确保留术语。",
        "friendly" => "译文使用亲切友好的语气，表达温和自然。",
        _ => "译文使用通用语气，准确自然地传达原意。",
    }
}

#[cfg(test)]
mod dictionary_explanation_tests {
    use super::{
        cache_word_key, cached_translation, dictionary_cache_key,
        dictionary_chinese_term_lookup_prompt, dictionary_chinese_translation_prompt,
        dictionary_translation_style_guidance, dictionary_translation_target_language,
        english_expression_correction_prompt, is_english_expression_candidate,
        is_single_ascii_english_word, parse_expression_correction, parse_sentence_tool_result,
        selection_sentence_prompt, sentence_tool_prompt, structured_dictionary_word_card,
        translation_cache_key,
    };
    use crate::config::AppConfig;

    #[test]
    fn legacy_difficulty_is_ignored_and_the_high_cache_key_is_reused() {
        let config: AppConfig = serde_json::from_value(serde_json::json!({
            "dictionaryDifficulty": "elementary",
            "targetLanguage": "中文（简体）"
        }))
        .unwrap();
        assert!(serde_json::to_value(&config)
            .unwrap()
            .get("dictionaryDifficulty")
            .is_none());
        let legacy_key = dictionary_cache_key(&config, "Run", "中文（简体）", "high");
        let root =
            std::env::temp_dir().join(format!("minitrans-legacy-cache-{}", uuid::Uuid::new_v4()));
        let cache = crate::dictionary::DictionaryState::new(root.clone());
        cache
            .save_explanation(&legacy_key, "Run", "历史讲解")
            .unwrap();
        let preview = super::preview_cache_words(vec![" run ".into()], 0, &config, &cache).unwrap();
        assert_eq!((preview.cached, preview.pending), (1, 0));
        assert_eq!(
            cache
                .cached_explanation(&cache_word_key(&config, "run"))
                .unwrap()
                .as_deref(),
            Some("历史讲解")
        );
        drop(cache);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn complete_explanation_cache_key_is_normalized_and_isolated_by_mode() {
        let config = AppConfig::default();
        let first = dictionary_cache_key(&config, " Run ", "中文（简体）", "high");
        assert_eq!(first, cache_word_key(&config, "run"));
        assert_eq!(
            first,
            dictionary_cache_key(&config, "run", "中文（简体）", "high")
        );
        assert_ne!(
            first,
            dictionary_cache_key(&config, "run", "中文（简体）", "elementary")
        );
        assert_ne!(first, dictionary_cache_key(&config, "run", "英语", "high"));
    }

    #[test]
    fn general_translation_cache_key_is_trimmed_and_isolated_by_target_model_and_mode() {
        let config = AppConfig::default();
        let (key, query) = translation_cache_key(&config, " run ", false);
        assert!(key.starts_with("translate:v3:auto:zh-CN:general:"));
        assert!(query.ends_with(":run"));
        assert_eq!(key, translation_cache_key(&config, "run", false).0);
        assert_ne!(key, translation_cache_key(&config, "run", true).0);

        let mut changed_model = config.clone();
        changed_model.model.push_str("-alternate");
        assert_ne!(key, translation_cache_key(&changed_model, "run", false).0);
        let mut changed_target = config;
        changed_target.target_language = "英语".into();
        assert_ne!(key, translation_cache_key(&changed_target, "run", false).0);
    }

    #[test]
    fn dictionary_explanation_cache_reuses_the_entire_core_section_for_single_words() {
        assert!(is_single_ascii_english_word(" command "));
        assert!(!is_single_ascii_english_word("ice cream"));
        assert!(!is_single_ascii_english_word("can't"));
        assert!(!is_single_ascii_english_word("命令"));
    }

    #[test]
    fn structured_word_card_keeps_core_highlight_and_adds_local_and_cached_details() {
        let explanation = "### 核心画面 / 一句话释义\n`advance` 表示 ==推进、前进、提前==，核心是向前发展。\n\n### 常见用法与搭配\n- **advance a plan**（推进计划；强调进程向前）— We advanced the plan.（我们推进了计划。）\n- in advance（提前；常用于安排）— Please book in advance.（请提前预订。）\n- advance rapidly（迅速发展）— Technology advances rapidly.（科技发展迅速。）\n\n### 近义词与词性辨析\n略。";
        let local_entry = serde_json::json!({
            "definitions": [
                {"pos": "v.", "meaning": "推进；前进"},
                {"pos": "n.", "meaning": "进步；预付款"},
                {"pos": "adj.", "meaning": "预先的"}
            ],
            "phonetic": "əd'vɑ:ns",
            "uk_phonetic": "ədˈvɑːns",
            "us_phonetic": "ədˈvæns"
        })
        .to_string();
        let card = structured_dictionary_word_card(&explanation, Some(&local_entry)).unwrap();
        assert!(card.starts_with("advance 表示 ==推进、前进、提前==，核心是向前发展。"));
        assert!(card.contains("**词性**：v. 推进；前进；n. 进步；预付款；adj. 预先的"));
        assert!(card.contains("**音标**：英 /ədˈvɑːns/；美 /ədˈvæns/"));
        assert!(card.contains("**常见搭配**：\n  - advance a plan（推进计划；强调进程向前）"));
        assert!(card.contains("**例句**：We advanced the plan.（我们推进了计划。）"));
        assert_eq!(card.matches("\n  - ").count(), 3);
    }

    #[test]
    fn general_translation_entries_reuse_and_overwrite_the_existing_sqlite_cache() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("test-temp")
            .join(format!("minitrans-translation-cache-{unique}"));
        let cache = crate::dictionary::DictionaryState::new(root.clone());
        let (key, query) = translation_cache_key(&AppConfig::default(), "run", false);
        assert_eq!(cache.cached_explanation(&key).unwrap(), None);
        cache.save_explanation(&key, &query, "跑").unwrap();
        assert_eq!(
            cache.cached_explanation(&key).unwrap().as_deref(),
            Some("跑")
        );
        assert_eq!(cached_translation(&cache, &key, true).unwrap(), None);
        cache.save_explanation(&key, &query, "运行").unwrap();
        assert_eq!(
            cache.cached_explanation(&key).unwrap().as_deref(),
            Some("运行")
        );
        drop(cache);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn common_dictionary_prompt_covers_both_directions() {
        for chinese in [false, true] {
            let prompt = crate::dictionary::explanation_prompt(chinese);
            for section in [
                "核心画面 / 一句话释义",
                "考试解析",
                "常见用法与搭配",
                "近义词与词性辨析",
            ] {
                assert!(prompt.contains(section));
            }
            assert!(
                prompt.find("核心画面 / 一句话释义").unwrap() < prompt.find("考试解析").unwrap()
            );
            assert!(prompt.find("考试解析").unwrap() < prompt.find("常见用法与搭配").unwrap());
            assert!(prompt.contains("熟词生义"));
            assert!(prompt.contains("形近易混词"));
            assert!(prompt.contains("没有就跳过"));
            assert!(prompt.contains("最多列 2～3 条"));
            assert!(prompt.contains("只给 3 个最核心的搭配"));
            assert!(prompt.contains("控制在 280～450 个汉字左右"));
            assert!(prompt.contains("==...=="));
        }
    }

    #[test]
    fn sentence_translation_target_is_based_only_on_original_text_and_direction() {
        assert_eq!(
            dictionary_translation_target_language("英汉互译", "I like cats."),
            "中文（简体）"
        );
        assert_eq!(
            dictionary_translation_target_language("英汉互译", "我喜欢猫。"),
            "英语"
        );
        assert_eq!(
            dictionary_translation_target_language("英译汉", "I like cats."),
            "中文（简体）"
        );
        assert_eq!(
            dictionary_translation_target_language("汉译英", "我喜欢猫。"),
            "英语"
        );
        assert_eq!(
            dictionary_translation_target_language("英译汉", "我的朋友"),
            "英语"
        );
    }

    #[test]
    fn chinese_translation_prompt_forces_plain_english_output() {
        let prompt = dictionary_chinese_translation_prompt("generic", "旧的通用提示");
        assert!(prompt.contains("中译英翻译助手"));
        assert!(prompt.contains("第一行必须直接给出准确、自然、常用的英文译文"));
        assert!(prompt.contains("至多一句简洁中文学习提示"));
        assert!(prompt.contains("严禁输出音标、词性"));
    }

    #[test]
    fn chinese_term_lookup_preserves_english_headword() {
        let lookup = dictionary_chinese_term_lookup_prompt();
        assert!(lookup.contains("最核心、最常用的英文对应词或短语"));
        assert!(lookup.contains("不可数名词、短语和不常见变形必须留空"));
    }

    #[test]
    fn english_expression_correction_prompt_and_visibility_cases() {
        let prompt = english_expression_correction_prompt();
        assert!(prompt.contains("I like cat` 应改为 `I like cats."));
        assert!(prompt.contains("1 至 2 句"));
        assert!(is_english_expression_candidate("I like cat"));
        assert!(is_english_expression_candidate(
            "He go to school yesterday."
        ));
        assert!(!is_english_expression_candidate("我喜欢猫。"));
        assert!(!is_english_expression_candidate("run"));

        let cat = parse_expression_correction(
            "I like cat",
            r#"{"has_error":true,"problematic_text":"cat","corrected":"I like cats.","reason":"cat 是可数名词，泛指一类事物时通常用复数 cats。"}"#,
        );
        assert!(cat.is_some_and(|correction| correction.has_error));

        let tense = parse_expression_correction(
            "He go to school yesterday.",
            r#"{"has_error":true,"problematic_text":"go","corrected":"He went to school yesterday.","reason":"yesterday 表示过去时间，谓语动词应使用过去式 went。"}"#,
        );
        assert!(tense.is_some_and(|correction| correction.has_error));

        let natural = parse_expression_correction("I like cats.", r#"{"has_error":false}"#);
        assert!(natural.is_none());
    }

    #[test]
    fn sentence_tool_prompts_and_results_are_type_specific() {
        let grammar_prompt = sentence_tool_prompt("grammar").unwrap();
        assert!(grammar_prompt.contains("### 句子主干"));
        assert!(grammar_prompt.contains("非谓语结构"));
        let upgrade_prompt = sentence_tool_prompt("upgrade").unwrap();
        assert!(upgrade_prompt.contains("必须且只能给两个升级版本"));

        let grammar = parse_sentence_tool_result(
            "grammar",
            r####"{"tool":"grammar","markdown":"### 句子主干\n主语为 The book，谓语为 explains。\n### 修饰成分\n- written by the author 修饰 book。\n### 直译与意译\n直译：作者写的书解释了这个问题。\n意译：这本书把问题讲清楚了。"}"####,
        )
        .unwrap();
        assert_eq!(grammar.tool, "grammar");

        let upgrade = parse_sentence_tool_result(
            "upgrade",
            r#"{"tool":"upgrade","versions":[{"label":"版本 A","text":"I enjoy reading every day.","explanation":"用 enjoy reading 替换 like read，使表达更自然。"},{"label":"版本 B","text":"Reading each day broadens my perspective.","explanation":"使用动名词作主语并替换为更凝练的动词。"}]}"#,
        )
        .unwrap();
        assert_eq!(upgrade.versions.len(), 2);
    }

    #[test]
    fn selection_sentence_prompt_forces_full_translation_in_target_language() {
        let prompt = selection_sentence_prompt("英语");
        assert!(prompt.contains("完整句子或段落"));
        assert!(prompt.contains("英语"));
        assert!(prompt.contains("不要做词典释义"));
    }

    #[test]
    fn sentence_style_guidance_changes_tone_without_changing_target_language() {
        assert!(dictionary_translation_style_guidance("casual").contains("口语"));
        assert!(dictionary_translation_style_guidance("formal").contains("专业"));
        assert!(dictionary_translation_style_guidance("friendly").contains("友好"));
        assert!(dictionary_translation_style_guidance("generic").contains("通用"));
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DictionaryExplanationResult {
    text: String,
    cached: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TranslationResult {
    text: String,
    cached: bool,
}

#[tauri::command]
fn dictionary_status(
    state: State<'_, dictionary::DictionaryState>,
) -> dictionary::DictionaryStatus {
    state.status()
}

#[tauri::command]
fn cache_management_stats(
    dictionary: State<'_, dictionary::DictionaryState>,
) -> Result<dictionary::AiCacheStats, String> {
    dictionary.ai_cache_stats()
}

#[tauri::command]
fn export_word_cache(
    path: String,
    dictionary: State<'_, dictionary::DictionaryState>,
) -> Result<usize, String> {
    let output = std::path::PathBuf::from(path.trim());
    if !output
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("缓存导出文件必须使用 .json 扩展名。".into());
    }
    let items = dictionary.export_ai_cache()?;
    let export = WordCacheExport {
        version: 1,
        exported_at: iso_utc_timestamp(),
        export_type: "minitrans_word_cache".into(),
        items,
    };
    let count = export.items.len();
    let bytes = serde_json::to_vec_pretty(&export)
        .map_err(|error| format!("生成缓存导出 JSON 失败：{error}"))?;
    std::fs::write(&output, bytes).map_err(|error| format!("写入缓存导出文件失败：{error}"))?;
    Ok(count)
}

#[tauri::command]
fn import_word_cache(
    path: String,
    dictionary: State<'_, dictionary::DictionaryState>,
) -> Result<dictionary::AiCacheImportStats, String> {
    let input = std::path::PathBuf::from(path.trim());
    if !input
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("缓存导入文件必须使用 .json 扩展名。".into());
    }
    let metadata =
        std::fs::metadata(&input).map_err(|error| format!("读取缓存文件信息失败：{error}"))?;
    if metadata.len() > 128 * 1024 * 1024 {
        return Err("缓存 JSON 超过 128 MB 限制。".into());
    }
    let bytes = std::fs::read(&input).map_err(|error| format!("读取缓存文件失败：{error}"))?;
    let export: WordCacheExport =
        serde_json::from_slice(&bytes).map_err(|error| format!("缓存 JSON 格式无效：{error}"))?;
    if export.version != 1 || export.export_type != "minitrans_word_cache" {
        return Err("缓存文件类型或版本不受支持，未修改现有缓存。".into());
    }
    dictionary.import_ai_cache(&export.items)
}

#[tauri::command]
fn clear_word_cache(dictionary: State<'_, dictionary::DictionaryState>) -> Result<(), String> {
    dictionary.clear_ai_cache()
}

fn normalize_cache_words(raw: &str) -> (Vec<String>, usize) {
    let normalized = raw.trim_start_matches('\u{feff}');
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    let mut duplicates = 0;
    for part in normalized.split(|character| matches!(character, ',' | '，' | '\r' | '\n')) {
        let word = part
            .trim()
            .trim_matches(|character| matches!(character, '\'' | '"' | '“' | '”' | '‘' | '’'))
            .trim();
        if word.is_empty() {
            continue;
        }
        if seen.insert(word.to_lowercase()) {
            words.push(word.to_string());
        } else {
            duplicates += 1;
        }
    }
    (words, duplicates)
}

fn cache_word_key(config: &config::AppConfig, word: &str) -> String {
    dictionary_cache_key(
        config,
        word,
        &config.target_language,
        dictionary::LEGACY_CACHE_MODE,
    )
}

fn preview_cache_words(
    words: Vec<String>,
    duplicates: usize,
    config: &config::AppConfig,
    dictionary: &dictionary::DictionaryState,
) -> Result<CacheWordPreview, String> {
    let mut cached = 0;
    for word in &words {
        if dictionary
            .cached_explanation(&cache_word_key(config, word))?
            .is_some()
        {
            cached += 1;
        }
    }
    Ok(CacheWordPreview {
        pending: words.len().saturating_sub(cached),
        words,
        duplicates,
        cached,
    })
}

#[tauri::command]
fn preview_word_list(
    path: String,
    config: State<'_, config::ConfigState>,
    dictionary: State<'_, dictionary::DictionaryState>,
) -> Result<CacheWordPreview, String> {
    let input = std::path::PathBuf::from(path.trim());
    if !input
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
    {
        return Err("词表文件必须使用 .txt 扩展名。".into());
    }
    let metadata =
        std::fs::metadata(&input).map_err(|error| format!("读取词表文件信息失败：{error}"))?;
    if metadata.len() > 8 * 1024 * 1024 {
        return Err("词表文件超过 8 MB 限制。".into());
    }
    let bytes = std::fs::read(&input).map_err(|error| format!("读取词表失败：{error}"))?;
    let text = String::from_utf8(bytes).map_err(|_| "词表不是有效的 UTF-8 文本。".to_string())?;
    let (words, duplicates) = normalize_cache_words(&text);
    if words.iter().any(|word| word.len() > 128) {
        return Err("词表中存在超过 128 字节的项目。".into());
    }
    preview_cache_words(words, duplicates, &config.get(), &dictionary)
}

#[tauri::command]
fn preview_ecdict_word_list(
    preset: String,
    config: State<'_, config::ConfigState>,
    dictionary: State<'_, dictionary::DictionaryState>,
) -> Result<CacheWordPreview, String> {
    let words_from_ecdict = dictionary.preset_words(&preset)?;
    let (words, duplicates) = normalize_cache_words(&words_from_ecdict.join("\n"));
    preview_cache_words(words, duplicates, &config.get(), &dictionary)
}

fn iso_utc_timestamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        day_seconds / 3_600,
        day_seconds / 60 % 60,
        day_seconds % 60
    )
}

#[tauri::command]
fn cache_generation_status(
    manager: State<'_, CacheGenerationManager>,
) -> Option<CacheGenerationProgress> {
    manager.0.lock().ok()?.as_ref().map(|task| task.progress())
}

#[tauri::command]
fn cache_generation_control(
    task_id: u32,
    action: String,
    manager: State<'_, CacheGenerationManager>,
) -> Result<CacheGenerationProgress, String> {
    let task = manager
        .0
        .lock()
        .map_err(|_| "批量缓存任务状态不可用。".to_string())?
        .clone()
        .ok_or_else(|| "没有缓存生成任务。".to_string())?;
    if task.id != task_id {
        return Err("缓存生成任务已更换，请刷新状态。".into());
    }
    match action.as_str() {
        "pause" if !task.stopped.load(Ordering::Acquire) => {
            task.paused.store(true, Ordering::Release);
            *task
                .state
                .lock()
                .map_err(|_| "批量缓存任务状态不可用。".to_string())? = "paused".into();
        }
        "resume" if !task.stopped.load(Ordering::Acquire) => {
            task.paused.store(false, Ordering::Release);
            *task
                .state
                .lock()
                .map_err(|_| "批量缓存任务状态不可用。".to_string())? = "running".into();
        }
        "stop" => {
            task.stopped.store(true, Ordering::Release);
            task.paused.store(false, Ordering::Release);
            *task
                .state
                .lock()
                .map_err(|_| "批量缓存任务状态不可用。".to_string())? = "stopping".into();
        }
        _ => return Err("批量任务操作无效。".into()),
    }
    Ok(task.progress())
}

#[tauri::command]
fn start_cache_generation(
    app: tauri::AppHandle,
    manager: State<'_, CacheGenerationManager>,
    config_state: State<'_, config::ConfigState>,
    words: Vec<String>,
    concurrency: u8,
) -> Result<CacheGenerationProgress, String> {
    let mut config = config_state.get();
    if config.api_mode == config::ApiMode::Youdao {
        return Err("批量 AI 讲解需要 OpenAI 兼容、Claude 或 Gemini 服务。".into());
    }
    if config.api_key.trim().is_empty() {
        return Err("请先配置并保存当前模型的 API Key。".into());
    }
    if !(1..=5).contains(&concurrency) {
        return Err("并发数必须在 1 到 5 之间。".into());
    }
    if words.len() > 100_000 {
        return Err("单次词表不能超过 100,000 项。".into());
    }
    let mut seen = HashSet::new();
    let words = words
        .into_iter()
        .map(|word| word.trim().to_string())
        .filter(|word| {
            !word.is_empty()
                && word.len() <= 128
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'-' | b'\'' | b' '))
        })
        .filter(|word| seen.insert(word.to_lowercase()))
        .collect::<Vec<_>>();
    if words.is_empty() {
        return Err("没有可生成的英文词条。".into());
    }
    let mut active = manager
        .0
        .lock()
        .map_err(|_| "批量缓存任务状态不可用。".to_string())?;
    if active.as_ref().is_some_and(|task| {
        matches!(
            task.progress().state.as_str(),
            "running" | "paused" | "stopping"
        )
    }) {
        return Err("已有批量生成任务正在运行，请先暂停或停止。".into());
    }
    config.reasoning_enabled = false;
    let id = CACHE_GENERATION_ID.fetch_add(1, Ordering::Relaxed).max(1);
    let total = words.len();
    let workers = usize::from(concurrency).min(total);
    let task = Arc::new(CacheGenerationTask {
        id,
        total,
        words: Mutex::new(Some(words)),
        next: std::sync::atomic::AtomicUsize::new(0),
        completed: std::sync::atomic::AtomicUsize::new(0),
        skipped_cached: std::sync::atomic::AtomicUsize::new(0),
        remaining_workers: std::sync::atomic::AtomicUsize::new(workers),
        paused: AtomicBool::new(false),
        stopped: AtomicBool::new(false),
        state: Mutex::new("running".into()),
        failed_words: Mutex::new(Vec::new()),
        current_words: Mutex::new(Vec::new()),
    });
    *active = Some(Arc::clone(&task));
    drop(active);
    emit_cache_generation_progress(&app, &task);
    for _ in 0..workers {
        let app = app.clone();
        let task = Arc::clone(&task);
        let config = config.clone();
        tauri::async_runtime::spawn(async move {
            cache_generation_worker(app, task, config).await;
        });
    }
    Ok(task.progress())
}

fn emit_cache_generation_progress(app: &tauri::AppHandle, task: &CacheGenerationTask) {
    let _ = app.emit_to(
        "settings",
        "cache-management://generation-progress",
        task.progress(),
    );
}

async fn cache_generation_worker(
    app: tauri::AppHandle,
    task: Arc<CacheGenerationTask>,
    config: config::AppConfig,
) {
    loop {
        if task.stopped.load(Ordering::Acquire) {
            break;
        }
        while task.paused.load(Ordering::Acquire) && !task.stopped.load(Ordering::Acquire) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if task.stopped.load(Ordering::Acquire) {
            break;
        }
        let index = task.next.fetch_add(1, Ordering::AcqRel);
        let word = task
            .words
            .lock()
            .ok()
            .and_then(|words| words.as_ref().and_then(|words| words.get(index).cloned()));
        let Some(word) = word else {
            break;
        };
        if let Ok(mut current) = task.current_words.lock() {
            current.push(word.clone());
        }
        emit_cache_generation_progress(&app, &task);
        let dictionary = app.state::<dictionary::DictionaryState>();
        let cache_key = cache_word_key(&config, &word);
        let result = match dictionary.cached_explanation(&cache_key) {
            Ok(Some(_)) => {
                task.skipped_cached.fetch_add(1, Ordering::AcqRel);
                Ok(())
            }
            Ok(None) => {
                generate_one_word_cache(&app, &task, &config, &dictionary, &word, &cache_key).await
            }
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            let cancelled_by_stop =
                task.stopped.load(Ordering::Acquire) && error == "批量任务已停止";
            if !cancelled_by_stop {
                if let Ok(mut failed) = task.failed_words.lock() {
                    failed.push(word.clone());
                }
                crate::startup_log(&format!(
                    "cache generation task={} word_failed=true detail={error}",
                    task.id
                ));
            }
        }
        if let Ok(mut current) = task.current_words.lock() {
            current.retain(|item| item != &word);
        }
        task.completed.fetch_add(1, Ordering::AcqRel);
        emit_cache_generation_progress(&app, &task);
    }
    if task.remaining_workers.fetch_sub(1, Ordering::AcqRel) == 1 {
        let next_state = if task.stopped.load(Ordering::Acquire) {
            "stopped"
        } else {
            "completed"
        };
        if let Ok(mut state) = task.state.lock() {
            *state = next_state.into();
        }
        if let Ok(mut words) = task.words.lock() {
            *words = None;
        }
        emit_cache_generation_progress(&app, &task);
    }
}

async fn generate_one_word_cache(
    app: &tauri::AppHandle,
    task: &CacheGenerationTask,
    config: &config::AppConfig,
    dictionary: &dictionary::DictionaryState,
    word: &str,
    cache_key: &str,
) -> Result<(), String> {
    let mut explain_config = config.clone();
    explain_config.system_prompt = dictionary::explanation_prompt(false);
    for attempt in 0..=2 {
        if task.stopped.load(Ordering::Acquire) {
            return Err("批量任务已停止".into());
        }
        let request_id = CACHE_GENERATION_ID.fetch_add(1, Ordering::Relaxed).max(1);
        let request = translator::translate_to(
            app,
            &explain_config,
            word.to_string(),
            request_id,
            "settings",
            "cache-management://generation-chunk",
        );
        let cancelled = async {
            loop {
                if task.stopped.load(Ordering::Acquire) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            }
        };
        tokio::pin!(request);
        tokio::pin!(cancelled);
        let response = match futures_util::future::select(request, cancelled).await {
            futures_util::future::Either::Left((result, _)) => result,
            futures_util::future::Either::Right(((), _)) => return Err("批量任务已停止".into()),
        };
        match response {
            Ok(response) if !response.trim().is_empty() => {
                let response = strip_dictionary_internal_markers(response.trim());
                if response.trim().is_empty() {
                    return Err("AI 未返回有效讲解。".into());
                }
                dictionary.save_explanation(cache_key, word, &response)?;
                return Ok(());
            }
            Ok(_) => {
                if attempt == 2 {
                    return Err("AI 未返回有效讲解。".into());
                }
            }
            Err(error) => {
                let retryable = error.contains("429")
                    || error.contains("超时")
                    || error.contains("无法连接")
                    || error.contains("连接失败");
                if !retryable || attempt == 2 {
                    return Err(error);
                }
            }
        }
        let delay_ms = 500_u64.saturating_mul(1_u64 << attempt);
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(delay_ms)) => {},
            _ = async {
                while !task.stopped.load(Ordering::Acquire) { tokio::time::sleep(std::time::Duration::from_millis(80)).await; }
            } => return Err("批量任务已停止".into()),
        }
    }
    Err("AI 讲解生成失败。".into())
}

#[tauri::command]
fn import_dictionary_db(
    path: String,
    state: State<'_, dictionary::DictionaryState>,
) -> Result<dictionary::DictionaryStatus, String> {
    let path = path.trim().trim_matches('"');
    state.import(std::path::Path::new(path))
}

#[tauri::command]
async fn download_import_dictionary(
    app: tauri::AppHandle,
    dictionary: State<'_, dictionary::DictionaryState>,
    download: State<'_, DictionaryDownloadState>,
    request_id: u32,
) -> Result<dictionary::DictionaryStatus, String> {
    let cancelled = download.begin(request_id);
    let result = download_and_import_ecdict(&app, &dictionary, request_id, cancelled).await;
    download.finish(request_id);
    if let Err(error) = &result {
        let cancelled = error == "下载已取消。";
        emit_dictionary_progress(
            &app,
            DictionaryDownloadProgress {
                request_id,
                stage: if cancelled { "cancelled" } else { "error" }.into(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: 0,
                message: if cancelled {
                    "下载已取消，临时文件已清理。".into()
                } else {
                    format!("{error} 可改用下方的本地文件导入。")
                },
            },
        );
    }
    result
}

#[tauri::command]
fn cancel_dictionary_download(request_id: u32, download: State<'_, DictionaryDownloadState>) {
    download.cancel(request_id);
}

fn emit_dictionary_progress(app: &tauri::AppHandle, progress: DictionaryDownloadProgress) {
    let _ = app.emit("dictionary://download-progress", progress);
}

async fn download_and_import_ecdict(
    app: &tauri::AppHandle,
    dictionary: &dictionary::DictionaryState,
    request_id: u32,
    cancelled: Arc<AtomicBool>,
) -> Result<dictionary::DictionaryStatus, String> {
    const DOWNLOAD_URL: &str =
        "https://github.com/skywind3000/ECDICT/releases/download/1.0.28/ecdict-sqlite-28.zip";
    let temp_dir = std::env::temp_dir().join("MiniTrans");
    std::fs::create_dir_all(&temp_dir).map_err(|error| format!("无法创建临时下载目录：{error}"))?;
    let files = DictionaryDownloadFiles {
        archive: temp_dir.join(format!("ecdict-{request_id}.zip")),
        database: temp_dir.join(format!("ecdict-{request_id}.db")),
    };
    let client = reqwest::Client::builder()
        .user_agent("MiniTrans/0.1 ECDICT downloader")
        .build()
        .map_err(|error| format!("无法初始化下载连接：{error}"))?;
    let response = tokio::select! {
        response = client.get(DOWNLOAD_URL).send() => response.map_err(|error| format!("连接 ECDICT 下载源失败：{error}"))?,
        _ = wait_for_cancellation(cancelled.clone()) => return Err("下载已取消。".into()),
    };
    let response = response
        .error_for_status()
        .map_err(|error| format!("ECDICT 下载源返回错误：{error}"))?;
    let total_bytes = response.content_length();
    let mut stream = response.bytes_stream();
    let mut output = std::fs::File::create(&files.archive)
        .map_err(|error| format!("无法创建临时压缩包：{error}"))?;
    let mut downloaded_bytes = 0_u64;
    loop {
        let chunk = tokio::select! {
            chunk = stream.next() => chunk,
            _ = wait_for_cancellation(cancelled.clone()) => return Err("下载已取消。".into()),
        };
        let Some(chunk) = chunk else { break };
        let chunk = chunk.map_err(|error| format!("ECDICT 下载中断：{error}"))?;
        std::io::Write::write_all(&mut output, &chunk)
            .map_err(|error| format!("写入临时压缩包失败：{error}"))?;
        downloaded_bytes += chunk.len() as u64;
        let percent = total_bytes
            .filter(|total| *total > 0)
            .map(|total| ((downloaded_bytes.saturating_mul(85) / total).min(85)) as u8)
            .unwrap_or(0);
        emit_dictionary_progress(
            app,
            DictionaryDownloadProgress {
                request_id,
                stage: "downloading".into(),
                downloaded_bytes,
                total_bytes,
                percent,
                message: "正在下载 ECDICT…".into(),
            },
        );
    }
    std::io::Write::flush(&mut output).map_err(|error| format!("完成压缩包写入失败：{error}"))?;
    output
        .sync_all()
        .map_err(|error| format!("同步压缩包失败：{error}"))?;

    emit_dictionary_progress(
        app,
        DictionaryDownloadProgress {
            request_id,
            stage: "extracting".into(),
            downloaded_bytes,
            total_bytes,
            percent: 88,
            message: "下载完成，正在解压数据库…".into(),
        },
    );
    let archive_file = std::fs::File::open(&files.archive)
        .map_err(|error| format!("无法打开已下载压缩包：{error}"))?;
    let mut archive = zip::ZipArchive::new(archive_file)
        .map_err(|error| format!("ECDICT ZIP 文件无效：{error}"))?;
    let database_index = (0..archive.len())
        .find(|index| {
            archive
                .by_index(*index)
                .map(|entry| !entry.is_dir() && entry.name().to_ascii_lowercase().ends_with(".db"))
                .unwrap_or(false)
        })
        .ok_or_else(|| "压缩包中没有找到 .db 数据库文件。".to_string())?;
    let mut database_entry = archive
        .by_index(database_index)
        .map_err(|error| format!("无法读取压缩包中的数据库：{error}"))?;
    let mut database_output = std::fs::File::create(&files.database)
        .map_err(|error| format!("无法创建临时数据库文件：{error}"))?;
    std::io::copy(&mut database_entry, &mut database_output)
        .map_err(|error| format!("解压 ECDICT 数据库失败：{error}"))?;
    database_output
        .sync_all()
        .map_err(|error| format!("同步解压数据库失败：{error}"))?;
    drop(database_entry);
    drop(archive);

    emit_dictionary_progress(
        app,
        DictionaryDownloadProgress {
            request_id,
            stage: "validating".into(),
            downloaded_bytes,
            total_bytes,
            percent: 93,
            message: "数据库已解压，正在校验表结构…".into(),
        },
    );
    let status = dictionary.import_with_validation_callback(&files.database, || {
        emit_dictionary_progress(
            app,
            DictionaryDownloadProgress {
                request_id,
                stage: "installing".into(),
                downloaded_bytes,
                total_bytes,
                percent: 98,
                message: "校验通过，正在安装词库…".into(),
            },
        );
    })?;
    emit_dictionary_progress(
        app,
        DictionaryDownloadProgress {
            request_id,
            stage: "complete".into(),
            downloaded_bytes,
            total_bytes,
            percent: 100,
            message: "ECDICT 已导入，可以开始本地查词。".into(),
        },
    );
    Ok(status)
}

#[tauri::command]
fn dictionary_lookup_local(
    query: String,
    state: State<'_, dictionary::DictionaryState>,
) -> Result<Option<String>, String> {
    state.lookup(&query)
}

fn dictionary_cache_key(
    config: &config::AppConfig,
    query: &str,
    direction: &str,
    mode: &str,
) -> String {
    let mut digest = Sha256::new();
    digest.update(b"minitrans-dictionary-explanation-v5\0");
    digest.update(format!(
        "{:?}\0{}\0{}\0{}\0{}\0{}",
        config.api_mode,
        direction.trim(),
        mode.trim(),
        config.model.trim(),
        config
            .endpoint()
            .map(|url| url.to_string())
            .unwrap_or_default(),
        query.trim().to_lowercase()
    ));
    format!("{:x}", digest.finalize())
}

fn translation_cache_key(
    config: &config::AppConfig,
    text: &str,
    force_sentence_translation: bool,
) -> (String, String) {
    let target = match config.target_language.as_str() {
        "英语" => "en",
        "日语" => "ja",
        "韩语" => "ko",
        "法语" => "fr",
        "德语" => "de",
        _ => "zh-CN",
    };
    let mode = if force_sentence_translation {
        "sentence"
    } else {
        "general"
    };
    let model = config.model.trim();
    let normalized_text = text.trim();
    let endpoint = config
        .endpoint()
        .map(|url| url.to_string())
        .unwrap_or_default();
    let configured_prompt = config.system_prompt.trim();
    let prompt = if force_sentence_translation {
        selection_sentence_prompt(&config.target_language)
    } else if configured_prompt.is_empty() {
        config::default_system_prompt().replace("{target_lang}", &config.target_language)
    } else {
        configured_prompt.replace("{target_lang}", &config.target_language)
    };

    let mut model_digest = Sha256::new();
    model_digest.update(format!("{:?}\0{}", config.api_mode, model));
    let model_hash = format!("{:x}", model_digest.finalize());
    let mut digest = Sha256::new();
    digest.update(b"minitrans-translate-v3\0auto\0");
    digest.update(target.as_bytes());
    digest.update(b"\0");
    digest.update(mode.as_bytes());
    digest.update(b"\0");
    digest.update(endpoint.as_bytes());
    digest.update(b"\0");
    digest.update(prompt.as_bytes());
    digest.update(b"\0");
    digest.update(normalized_text.as_bytes());
    let key = format!(
        "translate:v3:auto:{target}:{mode}:{model_hash}:{:x}",
        digest.finalize()
    );
    let query = format!("translate:auto:{target}:{mode}:{model}:{normalized_text}");
    (key, query)
}

fn is_single_ascii_english_word(text: &str) -> bool {
    let word = text.trim();
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn dictionary_section(response: &str, heading: &str) -> Option<Vec<String>> {
    let mut in_core_section = false;
    let mut paragraph = Vec::new();
    for line in response.lines() {
        let line = line.trim();
        if line.starts_with("### ") {
            if in_core_section {
                break;
            }
            in_core_section = line.contains(heading);
            continue;
        }
        if in_core_section && !line.is_empty() {
            paragraph.push(line.to_string());
        }
    }
    (in_core_section && !paragraph.is_empty()).then_some(paragraph)
}

fn clean_dictionary_markdown(text: &str) -> String {
    text.replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('*', "")
        .replace('_', "")
        .replace('`', "")
        .trim()
        .to_string()
}

fn structured_dictionary_word_card(explanation: &str, local_entry: Option<&str>) -> Option<String> {
    let core_lines = dictionary_section(explanation, "核心画面")?;
    let core = core_lines
        .iter()
        .map(|line| clean_dictionary_markdown(line))
        .collect::<Vec<_>>()
        .join(" ");
    if core.trim().is_empty() {
        return None;
    }

    let local_entry =
        local_entry.and_then(|entry| serde_json::from_str::<serde_json::Value>(entry).ok());
    let mut output = core;
    let definitions = local_entry
        .as_ref()
        .and_then(|entry| entry.get("definitions"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let pos = item.get("pos")?.as_str()?.trim();
                    let meaning = item.get("meaning")?.as_str()?.trim();
                    (!pos.is_empty() && !meaning.is_empty())
                        .then(|| format!("{pos} {}", meaning.replace(['\n', '\r'], " ")))
                })
                .take(4)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !definitions.is_empty() {
        output.push_str(&format!("\n\n- **词性**：{}", definitions.join("；")));
    }

    let phonetic = local_entry.as_ref().and_then(|entry| {
        let uk = entry
            .get("uk_phonetic")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim();
        let us = entry
            .get("us_phonetic")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim();
        let general = entry
            .get("phonetic")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim();
        let format = |value: &str| {
            let value = value.trim_matches('/');
            if value.is_empty() {
                String::new()
            } else {
                format!("/{value}/")
            }
        };
        let value = match (uk.is_empty(), us.is_empty()) {
            (false, false) => format!("英 {}；美 {}", format(uk), format(us)),
            (false, true) => format!("英 {}", format(uk)),
            (true, false) => format!("美 {}", format(us)),
            (true, true) => format(general),
        };
        (!value.is_empty()).then_some(value)
    });
    if let Some(phonetic) = phonetic {
        output.push_str(&format!("\n- **音标**：{phonetic}"));
    }

    let collocations = dictionary_section(explanation, "常见用法")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|line| {
            let line = line.trim().trim_start_matches(['-', '*', ' ']);
            let line = line
                .trim_start_matches(|character: char| {
                    character.is_ascii_digit() || character == '.'
                })
                .trim();
            if line.is_empty() {
                return None;
            }
            let (collocation, example) = line.split_once('—').unwrap_or((line, ""));
            let collocation = clean_dictionary_markdown(collocation);
            let example = clean_dictionary_markdown(example);
            (!collocation.is_empty()).then_some((collocation, example))
        })
        .take(3)
        .collect::<Vec<_>>();
    if !collocations.is_empty() {
        output.push_str("\n- **常见搭配**：");
        for (collocation, _) in &collocations {
            output.push_str(&format!("\n  - {collocation}"));
        }
        if let Some(example) = collocations
            .iter()
            .map(|(_, example)| example)
            .find(|example| !example.is_empty())
        {
            output.push_str(&format!("\n- **例句**：{example}"));
        }
    }
    Some(output)
}

fn cached_translation(
    dictionary: &dictionary::DictionaryState,
    cache_key: &str,
    force_refresh: bool,
) -> Result<Option<String>, String> {
    if force_refresh {
        Ok(None)
    } else {
        dictionary.cached_explanation(cache_key)
    }
}

fn strip_dictionary_internal_markers(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        output.push_str(&rest[..start]);
        let marker = &rest[start + 2..];
        if let Some(end) = marker.find("]]") {
            rest = &marker[end + 2..];
        } else {
            rest = "";
        }
    }
    output.push_str(rest);
    output
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

#[derive(Default)]
struct DictionaryExplainMetrics {
    cache_hit: Option<bool>,
    ttft_ms: Option<u128>,
}

fn dictionary_explain_status(result: &Result<DictionaryExplanationResult, String>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(error) if error.contains("超时") || error.contains("timeout") => "timeout",
        Err(error) if error.contains("取消") => "cancelled",
        Err(_) => "error",
    }
}

async fn request_dictionary_explanation(
    app: &tauri::AppHandle,
    config: &config::AppConfig,
    query: &str,
    request_id: u32,
    cancelled: Arc<AtomicBool>,
    metrics: Arc<Mutex<DictionaryExplainMetrics>>,
) -> Result<String, String> {
    let first_chunk_metrics = Arc::clone(&metrics);
    let explanation = translator::translate_to_with_first_chunk(
        app,
        config,
        query.to_string(),
        request_id,
        "settings",
        "dictionary://explanation-chunk",
        move |ttft| {
            let mut metrics = first_chunk_metrics
                .lock()
                .expect("dictionary explain metrics mutex poisoned");
            if metrics.ttft_ms.is_none() {
                metrics.ttft_ms = Some(ttft.as_millis());
            }
        },
    );
    let cancellation = wait_for_cancellation(cancelled);
    tokio::pin!(explanation);
    tokio::pin!(cancellation);
    match futures_util::future::select(explanation, cancellation).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(((), _)) => Err("AI 词典讲解已取消。".into()),
    }
}

#[tauri::command]
async fn dictionary_explain(
    app: tauri::AppHandle,
    config_state: State<'_, config::ConfigState>,
    dictionary: State<'_, dictionary::DictionaryState>,
    translation: State<'_, DictionaryAiState>,
    query: String,
    request_id: u32,
    refresh: bool,
) -> Result<DictionaryExplanationResult, String> {
    let started = std::time::Instant::now();
    let metrics = Arc::new(Mutex::new(DictionaryExplainMetrics::default()));
    let result = dictionary_explain_inner(
        app,
        config_state.get(),
        &dictionary,
        &translation,
        query,
        request_id,
        refresh,
        Arc::clone(&metrics),
    )
    .await;
    let (cache_hit, ttft_ms) = {
        let metrics = metrics
            .lock()
            .expect("dictionary explain metrics mutex poisoned");
        (metrics.cache_hit, metrics.ttft_ms)
    };
    startup_log(&format!(
        "dictionary_ai request_id={request_id} cache_hit={} ttft_ms={} total_ms={} status={}",
        cache_hit
            .map(|hit| hit.to_string())
            .unwrap_or_else(|| "unknown".into()),
        ttft_ms
            .map(|ms| ms.to_string())
            .unwrap_or_else(|| "none".into()),
        started.elapsed().as_millis(),
        dictionary_explain_status(&result),
    ));
    result
}

async fn dictionary_explain_inner(
    app: tauri::AppHandle,
    config: config::AppConfig,
    dictionary: &dictionary::DictionaryState,
    translation: &DictionaryAiState,
    query: String,
    request_id: u32,
    refresh: bool,
    metrics: Arc<Mutex<DictionaryExplainMetrics>>,
) -> Result<DictionaryExplanationResult, String> {
    if config.api_mode == config::ApiMode::Youdao {
        return Err(
            "AI 词典讲解需要大模型 API，请切换到 OpenAI 兼容、Claude 或 Gemini 服务。".into(),
        );
    }
    let cache_key = cache_word_key(&config, &query);
    let cached = if refresh {
        None
    } else {
        dictionary.cached_explanation(&cache_key)?
    };
    metrics
        .lock()
        .expect("dictionary explain metrics mutex poisoned")
        .cache_hit = Some(cached.is_some());
    if let Some(text) = cached {
        return Ok(DictionaryExplanationResult {
            text: strip_dictionary_internal_markers(&text),
            cached: true,
        });
    }

    let cancelled = translation.0.begin(request_id);
    let mut explain_config = config.clone();
    explain_config.system_prompt = dictionary::explanation_prompt(contains_chinese(&query));
    let result = request_dictionary_explanation(
        &app,
        &explain_config,
        &query,
        request_id,
        cancelled,
        Arc::clone(&metrics),
    )
    .await;
    translation.0.finish(request_id);
    let text = strip_dictionary_internal_markers(&result?);
    if text.trim().is_empty() {
        return Err("AI 词典讲解未返回有效内容，请重试。".into());
    }
    if let Err(error) = dictionary.save_explanation(&cache_key, &query, &text) {
        startup_log(&format!(
            "dictionary_ai request_id={request_id} could not save complete explanation cache: {error}"
        ));
    }
    Ok(DictionaryExplanationResult {
        text,
        cached: false,
    })
}

#[tauri::command]
fn cancel_dictionary_explanation(request_id: u32, translation: State<'_, DictionaryAiState>) {
    translation.0.cancel(request_id);
}

#[tauri::command]
async fn dictionary_lookup(
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
    translation: State<'_, TranslationState>,
    query: String,
    request_id: u32,
) -> Result<String, String> {
    let cancelled = translation.begin(request_id);
    let mut config = state.get();
    if config.api_mode == config::ApiMode::Youdao {
        translation.finish(request_id);
        return Err("词典查询需要支持大模型的 API 配置，请在“翻译服务”中选择 OpenAI 兼容、Claude 或 Gemini 服务。".into());
    }
    let source_text = query
        .rsplit_once('：')
        .map(|(_, source)| source)
        .unwrap_or(query.as_str());
    config.system_prompt = if contains_chinese(source_text) {
        dictionary_chinese_term_lookup_prompt()
    } else {
        DICTIONARY_LOOKUP_SCHEMA.into()
    };
    let lookup_future = translator::translate(&app, &config, query, request_id);
    let cancellation_future = wait_for_cancellation(cancelled);
    tokio::pin!(lookup_future);
    tokio::pin!(cancellation_future);
    let result = match futures_util::future::select(lookup_future, cancellation_future).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(((), _)) => Err("词典查询已取消。".into()),
    };
    translation.finish(request_id);
    result
}

#[tauri::command]
async fn translate_dictionary_text(
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
    translation: State<'_, DictionaryTextTranslationState>,
    text: String,
    direction: String,
    style: String,
    request_id: u32,
) -> Result<String, String> {
    let cancelled = translation.0.begin(request_id);
    let mut config = state.get();
    config.target_language = dictionary_translation_target_language(&direction, &text).into();
    let source_has_chinese = text.chars().any(
        |character| matches!(character as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF),
    );
    config.system_prompt = if source_has_chinese {
        dictionary_chinese_translation_prompt(&style, &config.system_prompt)
    } else {
        format!(
            "{}\n目标语言严格锁定为：{}。请先完成准确翻译，并严格只输出目标语言译文；不要用源语言改写、润色或复述原文。只调整译文语气，不要改变目标语言。\n\n{}",
            dictionary_translation_style_guidance(&style),
            config.target_language,
            config.system_prompt,
        )
    };
    let translate_future = translator::translate_to(
        &app,
        &config,
        text,
        request_id,
        "settings",
        "dictionary-text-translation://chunk",
    );
    let cancellation_future = wait_for_cancellation(cancelled);
    tokio::pin!(translate_future);
    tokio::pin!(cancellation_future);
    let result = match futures_util::future::select(translate_future, cancellation_future).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(((), _)) => Err("翻译已取消。".into()),
    };
    translation.0.finish(request_id);
    result
}

#[tauri::command]
fn cancel_dictionary_text_translation(
    request_id: u32,
    translation: State<'_, DictionaryTextTranslationState>,
) {
    translation.0.cancel(request_id);
}

#[tauri::command]
async fn check_english_expression(
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
    correction_state: State<'_, ExpressionCorrectionState>,
    text: String,
    request_id: u32,
) -> Result<Option<ExpressionCorrection>, String> {
    if !is_english_expression_candidate(&text) {
        return Ok(None);
    }
    let cancelled = correction_state.0.begin(request_id);
    let mut config = state.get();
    config.target_language = "中文（简体）".into();
    config.system_prompt = english_expression_correction_prompt();
    let correction = translator::translate_to(
        &app,
        &config,
        text.clone(),
        request_id,
        "settings",
        "dictionary-expression-correction://result",
    );
    let cancellation = wait_for_cancellation(cancelled);
    tokio::pin!(correction);
    tokio::pin!(cancellation);
    let translated = match futures_util::future::select(correction, cancellation).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(((), _)) => {
            correction_state.0.finish(request_id);
            return Ok(None);
        }
    };
    correction_state.0.finish(request_id);
    let result = translated?;
    Ok(parse_expression_correction(&text, &result))
}

#[tauri::command]
fn cancel_english_expression_check(
    request_id: u32,
    correction_state: State<'_, ExpressionCorrectionState>,
) {
    correction_state.0.cancel(request_id);
}

#[tauri::command]
async fn run_sentence_tool(
    app: tauri::AppHandle,
    config_state: State<'_, config::ConfigState>,
    dictionary: State<'_, dictionary::DictionaryState>,
    tool_state: State<'_, SentenceToolState>,
    text: String,
    tool: String,
    request_id: u32,
) -> Result<SentenceToolResult, String> {
    let is_english = is_english_expression_candidate(&text);
    let is_chinese = contains_chinese(&text);
    if tool == "grammar" && (!is_english || is_chinese) {
        return Err("语法拆解仅适用于英文句子。".into());
    }
    if tool == "upgrade" && !is_chinese && !is_english {
        return Err("写作升级仅适用于中文或英文句子。".into());
    }
    let config = config_state.get();
    if config.api_mode == config::ApiMode::Youdao {
        return Err(
            "句子快捷工具需要大模型 API，请切换到 OpenAI 兼容、Claude 或 Gemini 服务。".into(),
        );
    }
    let prompt = sentence_tool_prompt(&tool)?;
    let cache_query = format!("sentence-tool:{tool}:{}", text.trim());
    let cache_mode = format!("{}:{tool}", dictionary::LEGACY_CACHE_MODE);
    let cache_key = dictionary_cache_key(&config, &cache_query, "句子快捷工具", &cache_mode);
    if let Some(cached) = dictionary.cached_explanation(&cache_key)? {
        if let Ok(result) = parse_sentence_tool_result(&tool, &cached) {
            return Ok(result);
        }
    }

    let cancelled = tool_state.0.begin(request_id);
    let mut tool_config = config.clone();
    tool_config.target_language = "中文（简体）".into();
    tool_config.system_prompt = prompt;
    let response = translator::translate_to(
        &app,
        &tool_config,
        text.trim().to_string(),
        request_id,
        "settings",
        "dictionary-sentence-tool://chunk",
    );
    let cancellation = wait_for_cancellation(cancelled);
    tokio::pin!(response);
    tokio::pin!(cancellation);
    let response = match futures_util::future::select(response, cancellation).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(((), _)) => {
            tool_state.0.finish(request_id);
            return Err("句子快捷工具已取消。".into());
        }
    };
    tool_state.0.finish(request_id);
    let result = parse_sentence_tool_result(&tool, &response?)?;
    if let Ok(serialized) = serde_json::to_string(&result) {
        let cache_query = format!("sentence-tool:{tool}:{}", text.trim());
        let cache_key = dictionary_cache_key(&config, &cache_query, "句子快捷工具", &cache_mode);
        if let Err(error) = dictionary.save_explanation(&cache_key, &cache_query, &serialized) {
            startup_log(&format!("sentence_tool cache write failed: {error}"));
        }
    }
    Ok(result)
}

#[tauri::command]
fn cancel_sentence_tool(request_id: u32, tool_state: State<'_, SentenceToolState>) {
    tool_state.0.cancel(request_id);
}

#[tauri::command]
async fn synthesize_speech(
    app: tauri::AppHandle,
    config_state: State<'_, config::ConfigState>,
    text: String,
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    voice: Option<String>,
    rate: Option<f32>,
) -> Result<SynthesizedAudio, String> {
    let config = config_state.get();
    let cache_paths = cache_storage::resolve_cache_paths(&app, &config);
    let api_key = api_key.unwrap_or(config.tts_api_key);
    let mut model = model.unwrap_or(config.tts_model);
    let configured_voice = if config.tts_accent == "uk" && !config.tts_voice_uk.trim().is_empty() {
        config.tts_voice_uk.clone()
    } else {
        config.tts_voice_us.clone()
    };
    let mut voice = voice.unwrap_or(configured_voice);
    let rate = rate.unwrap_or(config.tts_rate);
    let base_url = base_url.unwrap_or(config.tts_base_url);
    let dashscope = base_url.to_ascii_lowercase().contains("aliyuncs.com");
    if dashscope {
        if model.trim().is_empty() || model.trim() == "tts-1" {
            model = "qwen-audio-3.1-tts-flash".into();
        }
        if voice.trim().is_empty() || voice.trim() == "alloy" {
            voice = "longanhuan_v3.1".into();
        }
    }
    if model.eq_ignore_ascii_case("FunAudioLLM/CosyVoice2-0.5B") && !voice.contains(':') {
        voice = format!("FunAudioLLM/CosyVoice2-0.5B:{}", voice.trim());
    }
    let endpoint = if dashscope {
        dashscope_websocket_url(&base_url)?
    } else {
        config::normalize_tts_base_url(&base_url)?
    };
    if api_key.trim().is_empty() {
        return Err("TTS API Key 未配置。".into());
    }
    if text.trim().is_empty() {
        return Err("朗读文本为空。".into());
    }
    if ![0.5_f32, 1.0, 1.5].contains(&rate) {
        return Err("发音速度选项无效。".into());
    }
    let mut digest = Sha256::new();
    digest.update(text.trim().as_bytes());
    digest.update(b"\0");
    digest.update(model.trim().as_bytes());
    digest.update(b"\0");
    digest.update(voice.trim().as_bytes());
    digest.update(b"\0");
    digest.update(format!("{rate:.1}").as_bytes());
    digest.update(b"\0");
    digest.update(endpoint.as_bytes());
    let cache_name = format!("{:x}.mp3", digest.finalize());
    let cache_dir = cache_paths.tts_dir;
    let cache_path = cache_dir.join(cache_name);
    if let Ok(audio) = tokio::fs::read(&cache_path).await {
        return Ok(SynthesizedAudio {
            bytes: audio,
            mime_type: "audio/mpeg",
        });
    }
    let audio = if dashscope {
        match dashscope_synthesize(
            &endpoint,
            api_key.trim(),
            model.trim(),
            voice.trim(),
            rate,
            text.trim(),
        )
        .await
        {
            Ok(audio) => audio,
            Err(error) => {
                startup_log(&format!("DashScope TTS synthesis failed: {error}"));
                return Err(error);
            }
        }
    } else {
        let response = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(8))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|_| "无法初始化 TTS API 连接。".to_string())?
            .post(&endpoint)
            .bearer_auth(api_key.trim())
            .json(&serde_json::json!({
                "model": model.trim(),
                "voice": voice.trim(),
                "input": text.trim(),
                "speed": rate,
                "response_format": "mp3"
            }))
            .send()
            .await
            .map_err(|_| "TTS API 连接失败。".to_string())?;
        if !response.status().is_success() {
            return Err(format!("TTS API 返回错误状态 {}。", response.status()));
        }
        response
            .bytes()
            .await
            .map_err(|_| "TTS API 音频读取失败。".to_string())?
            .to_vec()
    };
    if audio.is_empty() {
        return Err("TTS API 未返回音频数据。".into());
    }
    let _ = tokio::fs::create_dir_all(&cache_dir).await;
    let temporary_path = cache_path.with_extension("mp3.tmp");
    if tokio::fs::write(&temporary_path, &audio).await.is_ok() {
        let _ = tokio::fs::rename(&temporary_path, &cache_path).await;
    }
    Ok(SynthesizedAudio {
        bytes: audio,
        mime_type: "audio/mpeg",
    })
}

fn dashscope_websocket_url(base_url: &str) -> Result<String, String> {
    let value = base_url.trim();
    let with_scheme = if value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    };
    let parsed =
        reqwest::Url::parse(&with_scheme).map_err(|_| "阿里云 TTS API Host 无效。".to_string())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "阿里云 TTS API Host 缺少主机名。".to_string())?;
    if !host.to_ascii_lowercase().ends_with("aliyuncs.com")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("DashScope TTS 仅接受 aliyuncs.com API Host，且 Host 中不能包含凭证。".into());
    }
    let port = parsed
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    Ok(format!("wss://{host}{port}/api-ws/v1/inference"))
}

type DashScopeSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const DASHSCOPE_WS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

async fn dashscope_send_event(
    socket: &mut DashScopeSocket,
    url: &str,
    event: serde_json::Value,
) -> Result<(), String> {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;
    let message = Message::Text(event.to_string().into());
    tokio::time::timeout(DASHSCOPE_WS_TIMEOUT, socket.send(message))
        .await
        .map_err(|_| format!("DashScope WebSocket 发送超时：{url}"))?
        .map_err(|error| format!("DashScope WebSocket 发送失败：{url}：{error}"))
}

async fn dashscope_next_message(
    socket: &mut DashScopeSocket,
    url: &str,
) -> Result<tokio_tungstenite::tungstenite::Message, String> {
    use futures_util::StreamExt;
    tokio::time::timeout(DASHSCOPE_WS_TIMEOUT, socket.next())
        .await
        .map_err(|_| format!("DashScope WebSocket 读取超时：{url}"))?
        .ok_or_else(|| format!("DashScope WebSocket 已断开：{url}"))?
        .map_err(|error| format!("DashScope WebSocket 读取失败：{url}：{error}"))
}

fn dashscope_event(message: &str, url: &str) -> Result<(String, serde_json::Value), String> {
    let value: serde_json::Value = serde_json::from_str(message)
        .map_err(|error| format!("DashScope WebSocket 返回无效 JSON：{url}：{error}"))?;
    let event = value
        .get("header")
        .and_then(|header| header.get("event"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok((event, value))
}

fn dashscope_task_failure(value: &serde_json::Value, url: &str) -> String {
    let header = value.get("header");
    let payload = value.get("payload");
    let code = header
        .and_then(|item| item.get("error_code"))
        .and_then(serde_json::Value::as_str);
    let detail = header
        .and_then(|item| item.get("error_message"))
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            payload
                .and_then(|item| item.get("message"))
                .and_then(serde_json::Value::as_str)
        })
        .or_else(|| {
            payload
                .and_then(|item| item.get("output"))
                .and_then(|item| item.get("message"))
                .and_then(serde_json::Value::as_str)
        })
        .unwrap_or("服务端未提供错误详情");
    let failure = match code {
        Some(code) => {
            format!("DashScope TTS task-failed（{code}）：{detail}；WebSocket URL：{url}")
        }
        None => format!("DashScope TTS task-failed：{detail}；WebSocket URL：{url}"),
    };
    failure
}

async fn dashscope_synthesize(
    url: &str,
    api_key: &str,
    model: &str,
    voice: &str,
    rate: f32,
    text: &str,
) -> Result<Vec<u8>, String> {
    use tokio_tungstenite::tungstenite::{
        client::IntoClientRequest, http::header::AUTHORIZATION, Message,
    };

    startup_log(&format!("DashScope TTS WebSocket connecting: {url}"));
    let mut request = url
        .into_client_request()
        .map_err(|error| format!("DashScope WebSocket 请求无效：{url}：{error}"))?;
    let authorization = format!("Bearer {api_key}");
    request.headers_mut().insert(
        AUTHORIZATION,
        authorization.parse().map_err(|_| {
            format!("DashScope API Key 不能用于 WebSocket Authorization 请求头：{url}")
        })?,
    );
    let (mut socket, _) = tokio::time::timeout(
        DASHSCOPE_WS_TIMEOUT,
        tokio_tungstenite::connect_async(request),
    )
    .await
    .map_err(|_| format!("DashScope WebSocket 连接超时：{url}"))?
    .map_err(|error| format!("DashScope WebSocket 连接失败：{url}：{error}"))?;

    let task_id = uuid::Uuid::new_v4().to_string();
    dashscope_send_event(
        &mut socket,
        url,
        serde_json::json!({
            "header": { "action": "run-task", "task_id": task_id, "streaming": "duplex" },
            "payload": {
                "task_group": "audio",
                "task": "tts",
                "function": "SpeechSynthesizer",
                "model": model,
                "parameters": { "text_type": "PlainText", "voice": voice, "format": "mp3", "sample_rate": 22050, "rate": rate },
                "input": {}
            }
        }),
    )
    .await?;

    loop {
        match dashscope_next_message(&mut socket, url).await? {
            Message::Text(message) => {
                let (event, value) = dashscope_event(message.as_ref(), url)?;
                if event == "task-failed" {
                    return Err(dashscope_task_failure(&value, url));
                }
                if event == "task-started" {
                    break;
                }
            }
            Message::Close(_) => {
                return Err(format!("DashScope 在 task-started 前关闭了连接：{url}"))
            }
            Message::Ping(payload) => {
                tokio::time::timeout(DASHSCOPE_WS_TIMEOUT, socket.send(Message::Pong(payload)))
                    .await
                    .map_err(|_| format!("DashScope WebSocket Pong 发送超时：{url}"))?
                    .map_err(|error| {
                        format!("DashScope WebSocket Pong 发送失败：{url}：{error}")
                    })?;
            }
            _ => {}
        }
    }

    dashscope_send_event(
        &mut socket,
        url,
        serde_json::json!({
            "header": { "action": "continue-task", "task_id": task_id, "streaming": "duplex" },
            "payload": { "input": { "text": text } }
        }),
    )
    .await?;
    dashscope_send_event(
        &mut socket,
        url,
        serde_json::json!({
            "header": { "action": "finish-task", "task_id": task_id, "streaming": "duplex" },
            "payload": { "input": {} }
        }),
    )
    .await?;

    let mut audio = Vec::new();
    loop {
        match dashscope_next_message(&mut socket, url).await? {
            Message::Binary(frame) => audio.extend_from_slice(&frame),
            Message::Text(message) => {
                let (event, value) = dashscope_event(message.as_ref(), url)?;
                if event == "task-failed" {
                    return Err(dashscope_task_failure(&value, url));
                }
                if event == "task-finished" {
                    break;
                }
            }
            Message::Close(_) => {
                return Err(format!("DashScope 在 task-finished 前关闭了连接：{url}"))
            }
            Message::Ping(payload) => {
                tokio::time::timeout(DASHSCOPE_WS_TIMEOUT, socket.send(Message::Pong(payload)))
                    .await
                    .map_err(|_| format!("DashScope WebSocket Pong 发送超时：{url}"))?
                    .map_err(|error| {
                        format!("DashScope WebSocket Pong 发送失败：{url}：{error}")
                    })?;
            }
            _ => {}
        }
    }
    if audio.is_empty() {
        return Err(format!("DashScope task-finished 但没有返回音频帧：{url}"));
    }
    Ok(audio)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SynthesizedAudio {
    bytes: Vec<u8>,
    mime_type: &'static str,
}

pub(crate) fn clamp_window_to_work_area(window: &tauri::WebviewWindow) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .map_err(|error| error.to_string())?
        .or(window
            .primary_monitor()
            .map_err(|error| error.to_string())?)
        .ok_or_else(|| "无法获取当前显示器工作区。".to_string())?;
    let area = monitor.work_area();
    let size = window.outer_size().map_err(|error| error.to_string())?;
    let position = window.outer_position().map_err(|error| error.to_string())?;
    let margin = (12.0 * monitor.scale_factor()).round() as i32;
    let min_x = area.position.x.saturating_add(margin);
    let min_y = area.position.y.saturating_add(margin);
    let max_x = area
        .position
        .x
        .saturating_add(area.size.width as i32)
        .saturating_sub(size.width as i32)
        .saturating_sub(margin)
        .max(min_x);
    let max_y = area
        .position
        .y
        .saturating_add(area.size.height as i32)
        .saturating_sub(size.height as i32)
        .saturating_sub(margin)
        .max(min_y);
    let x = position.x.clamp(min_x, max_x);
    let y = position.y.clamp(min_y, max_y);
    if x != position.x || y != position.y {
        window
            .set_position(tauri::PhysicalPosition::new(x, y))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_loading_style(
    style: String,
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
) -> Result<(), String> {
    state.set_loading_style(style.clone())?;
    app.emit("minitrans://loading-style", style)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn show_main_window(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("translator")
        .ok_or_else(|| "translator window is unavailable".to_string())?;
    center_window_once(&window, &TRANSLATOR_CENTERED_ONCE, "translator")?;
    clamp_window_to_work_area(&window)?;
    window.show().map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())
}

#[tauri::command]
fn show_translation_window(app: tauri::AppHandle) -> Result<(), String> {
    let text = selection::current_selection()?.ok_or("没有可翻译的选中文本")?;
    let window = app
        .get_webview_window("translator")
        .ok_or_else(|| "translator window is unavailable".to_string())?;
    let new_session = !window.is_visible().unwrap_or(false);
    if let Some(toolbar) = app.get_webview_window("toolbar") {
        let position = toolbar.outer_position().ok();
        let _ = toolbar.hide();
        if let Some(position) = position {
            let _ = window.set_position(position);
        }
    }
    clamp_window_to_work_area(&window)?;
    if window.is_minimized().unwrap_or(false) {
        window.unminimize().map_err(|error| error.to_string())?;
    }
    window.show().map_err(|error| error.to_string())?;
    let _ = window.set_focus();
    app.emit_to(
        "translator",
        "minitrans://selection",
        serde_json::json!({ "text": text, "new_session": new_session }),
    )
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_toolbar_selection() -> Result<Option<String>, String> {
    selection::peek_selection()
}

#[tauri::command]
fn show_dictionary_with_selection(app: tauri::AppHandle) -> Result<(), String> {
    let text = selection::peek_selection()?
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| "没有可展开的选中文本，请重新选中后重试。".to_string())?;
    let text = text.trim();
    if text.is_empty() {
        return Err("没有可查询的选中文本".into());
    }
    *PENDING_DICTIONARY_SELECTION
        .lock()
        .map_err(|_| "主窗口选区暂存状态不可用。".to_string())? = Some(text.to_owned());
    if let Some(toolbar) = app.get_webview_window("toolbar") {
        toolbar.hide().map_err(|error| error.to_string())?;
    }
    present_dictionary_window(&app)?;
    app.emit_to("settings", "minitrans://dictionary-selection-ready", ())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn take_dictionary_selection() -> Option<String> {
    PENDING_DICTIONARY_SELECTION
        .lock()
        .ok()
        .and_then(|mut pending| pending.take())
}

#[tauri::command]
fn hide_main_window(
    app: tauri::AppHandle,
    translation: State<'_, TranslationState>,
) -> Result<(), String> {
    translation.cancel_active();
    let window = app
        .get_webview_window("translator")
        .ok_or_else(|| "translator window is unavailable".to_string())?;
    if tray::is_visible() {
        window.hide().map_err(|error| error.to_string())
    } else {
        window.show().map_err(|error| error.to_string())?;
        window
            .set_skip_taskbar(false)
            .map_err(|error| error.to_string())?;
        let _ = window.set_focus();
        Err("系统托盘当前不可用，窗口已留在任务栏。关闭按钮不能收进托盘。".into())
    }
}

#[tauri::command]
fn minimize_window(app: tauri::AppHandle, label: String) -> Result<(), String> {
    let window = app
        .get_webview_window(&label)
        .ok_or_else(|| format!("window {label} is unavailable"))?;
    window
        .set_skip_taskbar(false)
        .map_err(|error| error.to_string())?;
    window.minimize().map_err(|error| error.to_string())
}

#[tauri::command]
fn show_settings_window(app: tauri::AppHandle) -> Result<(), String> {
    present_settings_window(&app)
}

pub(crate) fn present_settings_window(app: &tauri::AppHandle) -> Result<(), String> {
    let window = get_or_create_settings_window(app)?;
    present_settings(&window)
}

fn present_settings(window: &tauri::WebviewWindow) -> Result<(), String> {
    center_window_once(window, &SETTINGS_CENTERED_ONCE, "settings")?;
    window
        .set_always_on_top(false)
        .map_err(|error| error.to_string())?;
    window
        .set_skip_taskbar(false)
        .map_err(|error| error.to_string())?;
    window.unminimize().map_err(|error| error.to_string())?;
    window.show().map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())
}

fn get_or_create_settings_window(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(window) = app.get_webview_window("settings") {
        return Ok(window);
    }
    let _guard = SETTINGS_WINDOW_CREATE_LOCK
        .lock()
        .map_err(|_| "设置窗口创建状态不可用。".to_string())?;
    if let Some(window) = app.get_webview_window("settings") {
        return Ok(window);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == "settings")
        .ok_or_else(|| "settings window configuration is unavailable".to_string())?;
    let builder =
        tauri::WebviewWindowBuilder::from_config(app, config).map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let builder =
        builder.data_directory(select_webview_data_dir(app).map_err(|error| error.to_string())?);
    let window = builder
        .icon(tray::app_icon().map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?
        .build()
        .map_err(|error| error.to_string())?;
    if let Err(error) = window.set_zoom(1.0) {
        startup_log(&format!("could not reset settings zoom: {error}"));
    }
    // Settings uses the native decorated frame from tauri.conf.json. Applying a
    // custom window region here can make Windows recreate its non-client frame
    // with the legacy caption/border after this on-demand window is rebuilt.
    Ok(window)
}

fn center_window_once(
    window: &tauri::WebviewWindow,
    centered: &std::sync::atomic::AtomicBool,
    label: &str,
) -> Result<(), String> {
    if centered
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .is_ok()
    {
        if let Err(error) = window.center() {
            centered.store(false, std::sync::atomic::Ordering::Release);
            return Err(format!("无法首次居中 {label} 窗口：{error}"));
        }
        startup_log(&format!("centered {label} window on first presentation"));
    }
    Ok(())
}

pub(crate) fn present_dictionary_window(app: &tauri::AppHandle) -> Result<(), String> {
    let window = get_or_create_settings_window(app)?;
    window.unminimize().map_err(|error| error.to_string())?;
    center_window_once(&window, &SETTINGS_CENTERED_ONCE, "settings")?;
    window.show().map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())?;
    app.emit_to("settings", "minitrans://navigate-to", "dictionary")
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn hide_window(app: tauri::AppHandle, label: String) -> Result<(), String> {
    if label == "translator" {
        app.state::<TranslationState>().cancel_active();
    }
    let window = app
        .get_webview_window(&label)
        .ok_or_else(|| format!("window {label} is unavailable"))?;
    if tray::is_visible() {
        window.hide().map_err(|error| error.to_string())
    } else {
        window.show().map_err(|error| error.to_string())?;
        window
            .set_skip_taskbar(false)
            .map_err(|error| error.to_string())?;
        let _ = window.set_focus();
        Err("系统托盘当前不可用，窗口已留在任务栏。".into())
    }
}

#[tauri::command]
async fn translate(
    app: tauri::AppHandle,
    state: State<'_, config::ConfigState>,
    dictionary: State<'_, dictionary::DictionaryState>,
    translation: State<'_, TranslationState>,
    text: String,
    request_id: u32,
    target_language: Option<String>,
    force_sentence_translation: Option<bool>,
    force_refresh: Option<bool>,
) -> Result<TranslationResult, String> {
    let cancelled = translation.begin(request_id);
    let mut config = state.get();
    if let Some(target) = target_language.filter(|target| {
        matches!(
            target.as_str(),
            "中文（简体）" | "英语" | "日语" | "韩语" | "法语" | "德语"
        )
    }) {
        config.target_language = target;
    }
    if force_sentence_translation.unwrap_or(false) {
        config.system_prompt = selection_sentence_prompt(&config.target_language);
    }
    let force_sentence = force_sentence_translation.unwrap_or(false);
    let force_refresh = force_refresh.unwrap_or(false);
    let (cache_key, cache_query) = translation_cache_key(&config, &text, force_sentence);
    if let Some(cached) = cached_translation(&dictionary, &cache_key, force_refresh)? {
        translation.finish(request_id);
        return Ok(TranslationResult {
            text: cached,
            cached: true,
        });
    }
    if !force_refresh
        && !force_sentence
        && config.target_language == "中文（简体）"
        && is_single_ascii_english_word(&text)
    {
        let explanation_key = cache_word_key(&config, text.trim());
        if let Some(explanation) = dictionary.cached_explanation(&explanation_key)? {
            let local_entry = dictionary.lookup(text.trim())?;
            if let Some(translated) =
                structured_dictionary_word_card(&explanation, local_entry.as_deref())
            {
                if let Err(error) =
                    dictionary.save_explanation(&cache_key, &cache_query, &translated)
                {
                    startup_log(&format!(
                        "translation cache write failed after dictionary cache reuse: {error}"
                    ));
                }
                translation.finish(request_id);
                return Ok(TranslationResult {
                    text: translated,
                    cached: true,
                });
            }
        }
    }
    let translation_future = translator::translate(&app, &config, text, request_id);
    let cancellation_future = wait_for_cancellation(cancelled);
    tokio::pin!(translation_future);
    tokio::pin!(cancellation_future);
    let result = match futures_util::future::select(translation_future, cancellation_future).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(((), _)) => Err("翻译请求已取消。".into()),
    };
    translation.finish(request_id);
    if let Ok(translated) = &result {
        if !translated.trim().is_empty() {
            if let Err(error) = dictionary.save_explanation(&cache_key, &cache_query, translated) {
                startup_log(&format!("translation cache write failed: {error}"));
            }
        }
    }
    result.map(|text| TranslationResult {
        text,
        cached: false,
    })
}

#[tauri::command]
fn cancel_translation(request_id: u32, translation: State<'_, TranslationState>) {
    translation.cancel(request_id);
}

#[tauri::command]
async fn fetch_models(
    mut config: config::AppConfig,
    state: State<'_, config::ConfigState>,
) -> Result<Vec<String>, String> {
    if config.api_key.trim().is_empty() {
        let saved = state.get();
        if saved.api_mode == config.api_mode {
            config.api_key = saved.api_key;
        } else {
            let mode = serde_json::to_value(config.api_mode)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default();
            config.api_key = saved
                .api_profiles
                .get(&mode)
                .map(|profile| profile.api_key.clone())
                .unwrap_or_default();
        }
    }
    translator::fetch_models(&config).await
}

#[tauri::command]
fn set_translation_pinned(app: tauri::AppHandle, pinned: bool) -> Result<(), String> {
    TRANSLATION_PINNED.store(pinned, std::sync::atomic::Ordering::Release);
    let window = app
        .get_webview_window("translator")
        .ok_or_else(|| "translator window is unavailable".to_string())?;
    window
        .set_always_on_top(pinned)
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
fn resize_translation_window(app: tauri::AppHandle, height: f64) -> Result<(), String> {
    if !height.is_finite() {
        return Err("invalid window height".into());
    }
    let window = app
        .get_webview_window("translator")
        .ok_or_else(|| "translator window is unavailable".to_string())?;
    let monitor = window
        .current_monitor()
        .map_err(|error| error.to_string())?
        .or(window
            .primary_monitor()
            .map_err(|error| error.to_string())?)
        .ok_or_else(|| "无法获取翻译弹窗所在显示器的工作区。".to_string())?;
    let scale = monitor.scale_factor();
    let work_area = monitor.work_area();
    let max_width = (work_area.size.width as f64 / scale - 24.0)
        .min(384.0)
        .max(1.0);
    let max_height = (work_area.size.height as f64 / scale - 24.0)
        .min(560.0)
        .max(1.0);
    let minimum_height = 140.0_f64.min(max_height);
    let target = height.clamp(minimum_height, max_height);
    window
        .set_size(tauri::LogicalSize::new(max_width, target))
        .map_err(|error| error.to_string())?;
    clamp_window_to_work_area(&window)
}

pub fn startup_log(message: &str) {
    use std::io::Write;
    static LOG_LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOG_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("MiniTrans");
    if std::fs::create_dir_all(&dir).is_ok() {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("startup.log"))
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            let seconds = now.as_secs();
            let millis = now.subsec_millis();
            let _ = writeln!(
                file,
                "[{seconds}.{millis:03} UTC] [pid={}] {message}",
                std::process::id()
            );
        }
    }
}

#[cfg(windows)]
fn prepare_webview_data_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;

    startup_log(&format!(
        "attempting WebView2 data directory: {}",
        dir.display()
    ));
    std::fs::create_dir_all(dir).map_err(|error| {
        startup_log(&format!(
            "WebView2 data directory create failed at {}: {error}",
            dir.display()
        ));
        error
    })?;

    let probe = dir.join(format!("startup-write-{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?;
        file.write_all(b"MiniTrans WebView2 profile write check")?;
        file.sync_all()?;
        Ok::<(), std::io::Error>(())
    })();
    let _ = std::fs::remove_file(&probe);
    result.map_err(|error| {
        startup_log(&format!(
            "WebView2 data directory write test failed at {}: {error}",
            dir.display()
        ));
        error
    })?;

    startup_log(&format!("WebView2 data directory ready: {}", dir.display()));
    Ok(())
}

#[cfg(windows)]
fn select_webview_data_dir(app: &tauri::AppHandle) -> std::io::Result<std::path::PathBuf> {
    let preferred = match app.path().app_local_data_dir() {
        Ok(path) => Some(path.join("webview2")),
        Err(error) => {
            startup_log(&format!(
                "WebView2 preferred directory lookup failed: {error}"
            ));
            None
        }
    };

    let fallback_exe_dir = match std::env::current_exe().and_then(|path| {
        path.parent()
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| std::io::Error::other("当前 exe 路径没有父目录"))
    }) {
        Ok(path) => Some(path.join("data").join("webview2")),
        Err(error) => {
            startup_log(&format!(
                "WebView2 exe-directory fallback unavailable: {error}"
            ));
            None
        }
    };

    let mut candidates = Vec::new();
    if let Some(path) = preferred {
        candidates.push(path);
    }
    candidates.push(std::env::temp_dir().join("MiniTrans-WebView2"));
    if let Some(path) = fallback_exe_dir {
        candidates.push(path);
    }

    let mut failures = Vec::new();
    for candidate in candidates {
        match prepare_webview_data_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) => failures.push(format!("{}: {error}", candidate.display())),
        }
    }

    Err(std::io::Error::other(format!(
        "所有 WebView2 数据目录均不可用：{}",
        failures.join("；")
    )))
}

#[cfg(windows)]
fn round_window(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    let (Ok(hwnd), Ok(size), Ok(scale)) =
        (window.hwnd(), window.outer_size(), window.scale_factor())
    else {
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    let radius = if window.label() == "toolbar" {
        10.0
    } else {
        13.0
    };
    let diameter = (radius * 2.0 * scale).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(
            0,
            0,
            size.width as i32 + 1,
            size.height as i32 + 1,
            diameter,
            diameter,
        );
        if !region.is_null() && SetWindowRgn(hwnd.0, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

pub fn run() -> tauri::Result<()> {
    startup_log("stage=single_instance.plugin_registration.begin");
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Err(error) = present_dictionary_window(app) {
                startup_log(&format!(
                    "single-instance dictionary presentation failed: {error}"
                ));
            }
        }))
        .plugin(tauri_plugin_dialog::init());
    startup_log("stage=single_instance.plugin_registration.complete");
    startup_log("stage=config.load.begin");
    let config = config::load();
    startup_log("stage=config.load.complete");
    builder
        .manage(config::ConfigState::new(config))
        .manage(TranslationState::default())
        .manage(DictionaryAiState::default())
        .manage(DictionaryTextTranslationState::default())
        .manage(ExpressionCorrectionState::default())
        .manage(SentenceToolState::default())
        .manage(DictionaryDownloadState::default())
        .manage(CacheGenerationManager::default())
        .invoke_handler(tauri::generate_handler![
            get_config,
            cache_storage_info,
            set_cache_directory,
            open_cache_directory,
            get_reading_engine,
            save_config,
            set_motion_level,
            set_loading_style,
            set_text_reveal_style,
            set_reading_typography,
            dictionary_lookup,
            dictionary_status,
            cache_management_stats,
            export_word_cache,
            import_word_cache,
            clear_word_cache,
            preview_word_list,
            preview_ecdict_word_list,
            cache_generation_status,
            cache_generation_control,
            start_cache_generation,
            import_dictionary_db,
            download_import_dictionary,
            cancel_dictionary_download,
            dictionary_lookup_local,
            dictionary_explain,
            cancel_dictionary_explanation,
            translate_dictionary_text,
            cancel_dictionary_text_translation,
            check_english_expression,
            cancel_english_expression_check,
            run_sentence_tool,
            cancel_sentence_tool,
            synthesize_speech,
            get_toolbar_selection,
            show_dictionary_with_selection,
            take_dictionary_selection,
            show_main_window,
            show_translation_window,
            hide_main_window,
            minimize_window,
            show_settings_window,
            hide_window,
            translate,
            cancel_translation,
            fetch_models,
            set_translation_pinned,
            resize_translation_window
        ])
        .setup(|app| {
            startup_log("stage=single_instance.check.passed; setup.entered");
            startup_log("stage=dictionary_state.prepare.begin");
            let startup_config = app.state::<config::ConfigState>().get();
            let cache_paths = cache_storage::resolve_cache_paths(&app.handle(), &startup_config);
            if let Err(error) =
                cache_storage::migrate_legacy_cache_on_first_portable_launch(&app.handle(), &cache_paths)
            {
                startup_log(&format!("portable cache migration deferred: {error}"));
            }
            startup_log(&format!(
                "cache root selected source={:?} path={}",
                cache_paths.source,
                cache_paths.root.display()
            ));
            app.manage(dictionary::DictionaryState::new_deferred(
                cache_paths.dictionary_dir,
            ));
            startup_log("stage=dictionary_state.prepare.complete; SQLite deferred to worker");
            #[cfg(windows)]
            let webview_data = {
                startup_log("stage=webview_data_directory.select.begin");
                let selected = select_webview_data_dir(&app.handle())?;
                startup_log("stage=webview_data_directory.select.complete");
                selected
            };
            for config in app.config().app.windows.clone() {
                if config.label == "settings" {
                    startup_log("stage=window.create.skipped label=settings reason=on-demand");
                    continue;
                }
                startup_log(&format!("stage=window.create.begin label={}", config.label));
                let result = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)
                    .and_then(|builder| {
                        #[cfg(windows)]
                        let builder = builder.data_directory(webview_data.clone());
                        builder.icon(tray::app_icon()?)?.build()
                    });
                let window = result.map_err(|error| {
                    let message = format!("could not create {} window: {error}", config.label);
                    startup_log(&message);
                    std::io::Error::other(message)
                })?;
                startup_log(&format!("stage=window.create.complete label={}", config.label));
                if let Err(error) = window.set_zoom(1.0) {
                    startup_log(&format!("could not reset {} zoom: {error}", config.label));
                }
                #[cfg(windows)]
                if config.label != "settings" {
                    round_window(&window);
                } else {
                    startup_log("settings uses the native decorated Windows frame");
                }
            }
            startup_log("stage=tray.create.begin");
            let tray_result = tray::install(&app.handle());
            if let Err(error) = &tray_result {
                startup_log(&format!("system tray creation failed; continuing with visible window: {error}"));
            } else {
                startup_log("stage=tray.create.complete");
            }
            if tray_result.is_err() {
                for label in ["settings", "translator"] {
                    if let Some(window) = app.get_webview_window(label) {
                        window.set_skip_taskbar(false)?;
                        startup_log(&format!("{label} window will remain available in the taskbar without a tray icon"));
                    }
                }
            }
            startup_log("stage=main_window.show.begin label=settings");
            present_dictionary_window(&app.handle()).map_err(std::io::Error::other)?;
            startup_log("stage=main_window.show.complete label=settings");
            let dictionary_app = app.handle().clone();
            std::thread::spawn(move || {
                startup_log("stage=sqlite.initialize.begin worker=1");
                dictionary_app
                    .state::<dictionary::DictionaryState>()
                    .initialize();
                let status = dictionary_app
                    .state::<dictionary::DictionaryState>()
                    .status();
                startup_log(&format!(
                    "stage=sqlite.initialize.complete ecdict={} cache={}",
                    status.available, status.cache_available
                ));
                if let Err(error) = dictionary_app.emit("dictionary://status", status) {
                    startup_log(&format!("stage=sqlite.status_event.failed error={error}"));
                }
            });
            startup_log("stage=setup.complete");
            if tray_result.is_err() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    for attempt in 1..=5 {
                        std::thread::sleep(std::time::Duration::from_secs(attempt));
                        match tray::install(&handle) {
                            Ok(()) => {
                                startup_log(&format!("system tray retry succeeded on attempt {attempt}"));
                                return;
                            }
                            Err(error) => startup_log(&format!("system tray retry {attempt} failed: {error}")),
                        }
                    }
                    startup_log("system tray retries exhausted; visible application window remains available");
                });
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || match selection::install(&handle) {
                Ok(()) => startup_log("selection listener initialized"),
                Err(error) => startup_log(&format!("selection listener unavailable: {error}")),
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "settings"
                && matches!(event, tauri::WindowEvent::Destroyed)
            {
                SETTINGS_CENTERED_ONCE.store(false, Ordering::Release);
            }
            #[cfg(windows)]
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. }
            ) {
                if window.label() != "settings" {
                    if let Some(webview) = window.get_webview_window(window.label()) {
                    round_window(&webview);
                    }
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                match window.label() {
                    "settings" => {
                        // Destroy settings on close. The Rust application state and background
                        // cache task outlive this window and are restored when it is recreated.
                    }
                    "translator" | "toolbar" => {
                        api.prevent_close();
                        if window.label() == "translator" {
                            window
                                .app_handle()
                                .state::<TranslationState>()
                                .cancel_active();
                        }
                        if tray::is_visible() {
                            let _ = window.hide();
                        } else {
                            let _ = window.set_skip_taskbar(false);
                            let _ = window.show();
                        }
                    }
                    _ => {}
                }
            }
            if window.label() == "translator"
                && matches!(event, tauri::WindowEvent::Focused(true))
                && window.is_visible().unwrap_or(false)
                && tray::is_visible()
            {
                let _ = window.set_skip_taskbar(true);
            }
            if tray::is_visible()
                && !TRANSLATION_PINNED.load(std::sync::atomic::Ordering::Acquire)
                && matches!(event, tauri::WindowEvent::Focused(false))
                && window.label() == "translator"
            {
                // The toolbar stays available while the translator loses focus.
                window
                    .app_handle()
                    .state::<TranslationState>()
                    .cancel_active();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
}

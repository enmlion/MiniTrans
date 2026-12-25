use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

const DICTIONARY_FILE: &str = "ecdict.db";
const CACHE_FILE: &str = "minitrans-cache.sqlite";

// Keep the existing cache namespace so previously generated entries still match.
pub(crate) const LEGACY_CACHE_MODE: &str = "high";

pub(crate) fn explanation_prompt(chinese_source: bool) -> String {
    let subject = if chinese_source {
        "输入是中文单词或短语。先点明最自然的英文对应词，再围绕该英文表达讲解。"
    } else {
        "围绕用户输入的英文词条或短语讲解。"
    };
    format!(
        "你是一名善于把词义讲透的英语词典老师。{subject}请用自然、准确、具体的中文写成层次清楚的 Markdown，让读者既记住核心画面，也能在真实交流、阅读和工作中判断怎样用。不要输出 JSON、内部标记、年级或考试标签，不写客套开场白和总结废话。\n\n篇幅建议为 450 至 800 个中文字符；即使是短小常用词，也尽量写到 350 字以上。通过解释真实义项、语境和差别充实内容，不得重复灌水或编造不存在的用法。\n\n### 核心画面 / 一句话释义与词义脉络\n用具体场景说明母语者听到这个词首先想到的画面，并用 `==...==` 标出核心意思。覆盖该词最常见的主要义项，说明每个义项通常出现在什么对象或语境中。若几个意思相关，用一至两句话讲清它们从同一核心画面如何延伸；若彼此无关，就明确分开，不要强行串联。通过对比例子解释看似相近的译法为什么不同，不能漏掉高频义项，也不展开罕见义项。\n\n### 考试解析\n用少量、直击重点的条目提炼与该词真实相关的常见考查点，不要为了凑齐角度硬写。优先检查：词性转换、常见词形以及现在分词/过去分词作定语时的区别；完形和语法填空常见固定介词搭配、句型与易错结构；容易看错或选错的形近词、易混词，并用一句话说明区分方法；阅读中常见的熟词生义及其典型上下文。若基础或高频表达确有实用的书面替换，可补充一个并说明适合的写作语境。各条用简短说明讲清为什么会错或如何判断；没有明显考点的角度直接省略，不写空泛套话。\n\n### 常见用法与搭配 / 地道例句\n给出 4 至 5 个贴近生活、阅读或工作的自然英文例句，尽量覆盖主要常见义项、句型或不同词性。每句后立即附流畅准确的中文翻译，并在括号中点出有帮助的语气或场景，例如日常交流、文章叙述或偏正式表达。例句要自然完整，词义和语法都正确，不能为凑数量编造生硬语境。\n\n### 高频搭配与避坑提示\n列出 4 至 5 个最常用且容易理解偏或用错的固定搭配、短语动词或句型。每条先给英文和中文，再解释它真正强调什么、语气有何不同、适合放在哪种场景，或为什么不能按字面硬翻。指出常见误用时给出正确结构或替代表达，禁止只列“英文 + 中文意思”。\n\n### 词性变化、语域与近义词对比\n说明该词常用的词性和句法结构。列出真实常见的名词、动词、形容词或副词派生形式，并给出各自的典型搭配和中文例句；某种形式并不常用时明确省略，不要为凑齐词性而造词。说明口语、书面、正式程度及褒贬色彩中真正有辨析价值的部分。选取 2 至 3 个最容易混淆的近义词或相关表达，结合具体句子、对象或场合说明各自侧重点、语气和最适用的情境，必要时各附半句英文例子及中文。若没有贴切的近义词，就说明主要区别来自语境或搭配，不要硬凑。\n\n用小标题、重点加粗和合理分段展开讲解。完整度优先于刻意压缩。所有英文例句、搭配和派生词示例都必须附中文翻译，内容要有信息量且避免同义反复。"
    )
}

struct Connections {
    ecdict: Option<Connection>,
    cache: Option<Connection>,
}

pub struct DictionaryState {
    root: PathBuf,
    status: Mutex<String>,
    connections: Mutex<Connections>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryStatus {
    pub available: bool,
    pub path: String,
    pub message: String,
    pub cache_available: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AiCacheRecord {
    pub cache_key: String,
    pub query: String,
    pub response: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCacheStats {
    pub entries: u64,
    pub estimated_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCacheImportStats {
    pub inserted: u64,
    pub updated: u64,
    pub skipped: u64,
}

impl DictionaryState {
    #[cfg(test)]
    pub fn new(root: PathBuf) -> Self {
        let state = Self::new_deferred(root);
        state.initialize();
        state
    }

    pub fn new_deferred(root: PathBuf) -> Self {
        Self {
            root,
            status: Mutex::new("正在初始化本地词库…".to_string()),
            connections: Mutex::new(Connections {
                ecdict: None,
                cache: None,
            }),
        }
    }

    pub fn initialize(&self) {
        let ecdict_path = self.root.join(DICTIONARY_FILE);
        let mut status = "未导入词库".to_string();
        let ecdict = if ecdict_path.is_file() {
            match open_ecdict(&ecdict_path) {
                Ok(connection) => {
                    status = "已导入".into();
                    Some(connection)
                }
                Err(error) => {
                    status = format!("本地词库不可用：{error}");
                    None
                }
            }
        } else {
            None
        };
        let cache = fs::create_dir_all(&self.root)
            .and_then(|_| {
                Connection::open(self.root.join(CACHE_FILE)).map_err(std::io::Error::other)
            })
            .and_then(|connection| {
                connection
                    .execute_batch(
                        "PRAGMA journal_mode=WAL;
                         CREATE TABLE IF NOT EXISTS ai_explanations (
                           cache_key TEXT PRIMARY KEY,
                           query TEXT NOT NULL,
                           response TEXT NOT NULL,
                           created_at INTEGER NOT NULL DEFAULT (unixepoch())
                         );
                         ",
                    )
                    .map_err(std::io::Error::other)?;
                Ok(connection)
            })
            .ok();
        let mut connections = self
            .connections
            .lock()
            .expect("dictionary mutex poisoned during initialization");
        connections.ecdict = ecdict;
        connections.cache = cache;
        *self
            .status
            .lock()
            .expect("dictionary status mutex poisoned during initialization") = status;
    }

    pub fn status(&self) -> DictionaryStatus {
        let connections = self.connections.lock().expect("dictionary mutex poisoned");
        DictionaryStatus {
            available: connections.ecdict.is_some(),
            path: self
                .root
                .join(DICTIONARY_FILE)
                .to_string_lossy()
                .into_owned(),
            message: self
                .status
                .lock()
                .expect("dictionary status mutex poisoned")
                .clone(),
            cache_available: connections.cache.is_some(),
        }
    }

    pub fn import(&self, source: &Path) -> Result<DictionaryStatus, String> {
        self.import_with_validation_callback(source, || {})
    }

    pub fn import_with_validation_callback<F>(
        &self,
        source: &Path,
        on_validated: F,
    ) -> Result<DictionaryStatus, String>
    where
        F: FnOnce(),
    {
        if !source.is_file() {
            return Err("找不到指定的数据库文件。".into());
        }
        if !source
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                extension.eq_ignore_ascii_case("db") || extension.eq_ignore_ascii_case("sqlite")
            })
        {
            return Err("请选择 .db 或 .sqlite 格式的 ECDICT 数据库。".into());
        }
        let destination = self.root.join(DICTIONARY_FILE);
        fs::create_dir_all(&self.root).map_err(|error| format!("无法创建词库目录：{error}"))?;
        let temporary = self.root.join("ecdict.db.importing");
        fs::copy(source, &temporary).map_err(|error| format!("复制词库失败：{error}"))?;
        let validation = match open_ecdict(&temporary) {
            Ok(connection) => connection,
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
        };
        drop(validation);
        on_validated();

        let mut connections = self
            .connections
            .lock()
            .map_err(|_| "词库状态暂不可用。".to_string())?;
        connections.ecdict.take();
        replace_database_file(&temporary, &destination)
            .map_err(|error| format!("原子替换词库失败：{error}"))?;
        match open_ecdict(&destination) {
            Ok(connection) => {
                connections.ecdict = Some(connection);
                *self
                    .status
                    .lock()
                    .map_err(|_| "词库状态暂不可用。".to_string())? = "已导入".into();
                Ok(DictionaryStatus {
                    available: true,
                    path: destination.to_string_lossy().into_owned(),
                    message: "已导入 · 本地查询已启用".into(),
                    cache_available: connections.cache.is_some(),
                })
            }
            Err(error) => Err(format!("新词库已复制，但重新打开失败：{error}")),
        }
    }

    pub fn lookup(&self, input: &str) -> Result<Option<String>, String> {
        let query = input
            .rsplit_once('：')
            .map(|(_, term)| term.trim())
            .unwrap_or(input.trim());
        if query.is_empty()
            || query.chars().count() > 64
            || !query.chars().all(|ch| {
                ch.is_ascii_alphabetic() || ch.is_ascii_whitespace() || ch == '-' || ch == '\''
            })
        {
            return Ok(None);
        }
        let connections = self
            .connections
            .lock()
            .map_err(|_| "词库状态暂不可用。".to_string())?;
        let Some(database) = connections.ecdict.as_ref() else {
            return Ok(None);
        };
        let row = database
            .query_row(
                "SELECT word, phonetic, translation, pos, exchange, tag
                 FROM stardict WHERE word = ?1 COLLATE NOCASE LIMIT 1",
                [query],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    ))
                },
            )
            .optional()
            .map_err(|error| format!("本地词库查询失败：{error}"))?;
        let Some((word, phonetic, translation, pos, exchange, tag)) = row else {
            return Ok(None);
        };
        let meaning = translation
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim();
        let short_def = short_definition(&pos, meaning);
        let definitions = parse_part_of_speech_definitions(&translation, &pos);
        let json = json!({
            "word": word,
            "shortDef": short_def,
            "definitions": definitions.iter().map(|(pos, meaning)| json!({"pos": pos, "meaning": meaning})).collect::<Vec<_>>(),
            "phonetic": phonetic.trim_matches('/'),
            "uk_phonetic": "",
            "us_phonetic": "",
            "tags": map_tags(&tag),
            "word_forms": map_exchange(&exchange),
            "summary": "",
            "summary_highlight": "",
            "context_tips": [],
            "collocations": [],
            "phrases": [],
            "synonyms": [],
            "etymology": ""
        });
        Ok(Some(json.to_string()))
    }

    pub fn cached_explanation(&self, cache_key: &str) -> Result<Option<String>, String> {
        let connections = self
            .connections
            .lock()
            .map_err(|_| "词典缓存暂不可用。".to_string())?;
        let Some(cache) = connections.cache.as_ref() else {
            return Ok(None);
        };
        cache
            .query_row(
                "SELECT response FROM ai_explanations WHERE cache_key = ?1",
                [cache_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| format!("读取 AI 讲解缓存失败：{error}"))
    }

    pub fn save_explanation(
        &self,
        cache_key: &str,
        query: &str,
        response: &str,
    ) -> Result<(), String> {
        let connections = self
            .connections
            .lock()
            .map_err(|_| "词典缓存暂不可用。".to_string())?;
        let Some(cache) = connections.cache.as_ref() else {
            return Ok(());
        };
        cache.execute(
            "INSERT INTO ai_explanations(cache_key, query, response) VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET response=excluded.response, created_at=unixepoch()",
            params![cache_key, query, response],
        ).map(|_| ()).map_err(|error| format!("保存 AI 讲解缓存失败：{error}"))
    }

    pub fn ai_cache_stats(&self) -> Result<AiCacheStats, String> {
        let connections = self
            .connections
            .lock()
            .map_err(|_| "词典缓存暂不可用。".to_string())?;
        let Some(cache) = connections.cache.as_ref() else {
            return Err("AI 缓存数据库不可用。".into());
        };
        cache.query_row(
            "SELECT COUNT(*), COALESCE(SUM(length(CAST(cache_key AS BLOB)) + length(CAST(query AS BLOB)) + length(CAST(response AS BLOB)) + 8), 0) FROM ai_explanations",
            [],
            |row| Ok(AiCacheStats { entries: row.get::<_, i64>(0)?.max(0) as u64, estimated_bytes: row.get::<_, i64>(1)?.max(0) as u64 }),
        ).map_err(|error| format!("统计 AI 缓存失败：{error}"))
    }

    pub fn export_ai_cache(&self) -> Result<Vec<AiCacheRecord>, String> {
        let connections = self
            .connections
            .lock()
            .map_err(|_| "词典缓存暂不可用。".to_string())?;
        let Some(cache) = connections.cache.as_ref() else {
            return Err("AI 缓存数据库不可用。".into());
        };
        let mut statement = cache.prepare("SELECT cache_key, query, response, created_at FROM ai_explanations ORDER BY cache_key")
            .map_err(|error| format!("准备 AI 缓存导出失败：{error}"))?;
        let mapped = statement
            .query_map([], |row| {
                Ok(AiCacheRecord {
                    cache_key: row.get(0)?,
                    query: row.get(1)?,
                    response: row.get(2)?,
                    created_at: row.get(3)?,
                })
            })
            .map_err(|error| format!("读取 AI 缓存导出失败：{error}"))?;
        let records = mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("读取 AI 缓存记录失败：{error}"))?;
        Ok(records)
    }

    pub fn import_ai_cache(&self, records: &[AiCacheRecord]) -> Result<AiCacheImportStats, String> {
        if records.len() > 100_000 {
            return Err("缓存文件超过 100,000 条记录限制。".into());
        }
        for record in records {
            if record.cache_key.trim().is_empty()
                || record.cache_key.len() > 1024
                || !record
                    .cache_key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'-'))
                || record.query.len() > 256 * 1024
                || record.response.len() > 2 * 1024 * 1024
                || record.created_at < 0
                || record.query.trim().is_empty()
                || record.response.trim().is_empty()
            {
                return Err("缓存文件包含无效或超大记录，未导入任何数据。".into());
            }
        }
        let mut connections = self
            .connections
            .lock()
            .map_err(|_| "词典缓存暂不可用。".to_string())?;
        let Some(cache) = connections.cache.as_mut() else {
            return Err("AI 缓存数据库不可用。".into());
        };
        let transaction = cache
            .transaction()
            .map_err(|error| format!("无法开始缓存导入事务：{error}"))?;
        let mut stats = AiCacheImportStats {
            inserted: 0,
            updated: 0,
            skipped: 0,
        };
        for record in records {
            let existing = transaction
                .query_row(
                    "SELECT query, response, created_at FROM ai_explanations WHERE cache_key = ?1",
                    [&record.cache_key],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i64>(2)?,
                        ))
                    },
                )
                .optional()
                .map_err(|error| format!("检查已有缓存记录失败：{error}"))?;
            match existing {
                None => {
                    transaction.execute("INSERT INTO ai_explanations(cache_key, query, response, created_at) VALUES (?1, ?2, ?3, ?4)",
                        params![record.cache_key, record.query, record.response, record.created_at])
                        .map_err(|error| format!("写入缓存记录失败：{error}"))?;
                    stats.inserted += 1;
                }
                Some((query, response, _))
                    if query == record.query && response == record.response =>
                {
                    stats.skipped += 1
                }
                Some((_, _, created_at)) if record.created_at > created_at => {
                    transaction.execute("UPDATE ai_explanations SET query = ?2, response = ?3, created_at = ?4 WHERE cache_key = ?1",
                        params![record.cache_key, record.query, record.response, record.created_at])
                        .map_err(|error| format!("更新缓存记录失败：{error}"))?;
                    stats.updated += 1;
                }
                Some(_) => stats.skipped += 1,
            }
        }
        transaction
            .commit()
            .map_err(|error| format!("提交缓存导入事务失败：{error}"))?;
        Ok(stats)
    }

    pub fn clear_ai_cache(&self) -> Result<(), String> {
        let mut connections = self
            .connections
            .lock()
            .map_err(|_| "词典缓存暂不可用。".to_string())?;
        let Some(cache) = connections.cache.as_mut() else {
            return Err("AI 缓存数据库不可用。".into());
        };
        let transaction = cache
            .transaction()
            .map_err(|error| format!("无法开始清空缓存事务：{error}"))?;
        transaction
            .execute("DELETE FROM ai_explanations", [])
            .map_err(|error| format!("清空 AI 缓存失败：{error}"))?;
        transaction
            .commit()
            .map_err(|error| format!("提交清空缓存事务失败：{error}"))
    }

    pub fn gk_words(&self) -> Result<Vec<String>, String> {
        let connections = self
            .connections
            .lock()
            .map_err(|_| "词典状态暂不可用。".to_string())?;
        let Some(ecdict) = connections.ecdict.as_ref() else {
            return Err("本地 ECDICT 尚未导入。".into());
        };
        let mut statement = ecdict.prepare("SELECT word FROM stardict WHERE lower(COALESCE(tag, '')) LIKE '%gk%' ORDER BY word COLLATE NOCASE")
            .map_err(|error| format!("查询 ECDICT 高考标签失败：{error}"))?;
        let words = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| format!("读取 ECDICT 高考词条失败：{error}"))?
            .filter_map(Result::ok)
            .map(|word| word.trim().to_string())
            .filter(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'-' | b'\''))
            })
            .collect();
        Ok(words)
    }
}

#[cfg(windows)]
fn replace_database_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let source = source
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let destination = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_database_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

fn open_ecdict(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("无法打开 SQLite 词库：{error}"))?;
    connection
        .busy_timeout(Duration::from_millis(500))
        .map_err(|error| error.to_string())?;
    let has_table: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='stardict')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if !has_table {
        return Err("数据库中没有 ECDICT 所需的 stardict 表。".into());
    }
    for column in ["word", "phonetic", "translation", "pos", "exchange", "tag"] {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('stardict') WHERE name = ?1)",
                [column],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        if !exists {
            return Err(format!("ECDICT stardict 表缺少 {column} 字段。"));
        }
    }
    Ok(connection)
}

fn short_definition(pos: &str, translation: &str) -> String {
    let meaning = translation
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("；");
    let normalized_pos = pos
        .split_whitespace()
        .next()
        .map(|part| part.split_once(':').map(|(kind, _)| kind).unwrap_or(part))
        .map(str::trim)
        .map(|kind| kind.trim_end_matches('.'))
        .filter(|kind| {
            matches!(
                kind.to_ascii_lowercase().as_str(),
                "n" | "v"
                    | "vt"
                    | "vi"
                    | "adj"
                    | "adv"
                    | "pron"
                    | "prep"
                    | "conj"
                    | "interj"
                    | "int"
                    | "aux"
                    | "art"
                    | "num"
            )
        })
        .map(|kind| format!("{}.", kind.to_ascii_lowercase()));
    let starts_with_part_of_speech = meaning.split_whitespace().next().is_some_and(|first| {
        matches!(
            first.to_ascii_lowercase().as_str(),
            "n." | "v."
                | "vt."
                | "vi."
                | "adj."
                | "adv."
                | "pron."
                | "prep."
                | "conj."
                | "interj."
                | "int."
                | "aux."
                | "art."
                | "num."
        )
    });
    let combined = if meaning.is_empty() || starts_with_part_of_speech || normalized_pos.is_none() {
        meaning.to_string()
    } else {
        format!("{} {}", normalized_pos.unwrap_or_default(), meaning)
    };
    combined
}

fn parse_part_of_speech_definitions(
    translation: &str,
    pos_metadata: &str,
) -> Vec<(String, String)> {
    fn normalized_pos(value: &str) -> Option<&'static str> {
        match value.trim_end_matches('.').to_ascii_lowercase().as_str() {
            "v" | "vt" | "vi" => Some("v."),
            "n" => Some("n."),
            "adj" | "a" | "j" => Some("adj."),
            "adv" | "ad" | "r" => Some("adv."),
            "prep" => Some("prep."),
            "conj" => Some("conj."),
            "pron" => Some("pron."),
            _ => None,
        }
    }

    let order = ["v.", "n.", "adj.", "adv.", "prep.", "conj.", "pron."];
    let mut weights = std::collections::HashMap::new();
    for item in pos_metadata.split('/') {
        let Some((raw_pos, raw_weight)) = item.split_once(':') else {
            continue;
        };
        let Ok(weight) = raw_weight.parse::<u8>() else {
            continue;
        };
        if let Some(normalized) = normalized_pos(raw_pos) {
            weights
                .entry(normalized)
                .and_modify(|existing: &mut u8| *existing = (*existing).max(weight))
                .or_insert(weight);
        }
    }
    let mut grouped: std::collections::HashMap<&'static str, Vec<String>> =
        std::collections::HashMap::new();
    for line in translation
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Some((label, meaning)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Some(pos) = normalized_pos(label) else {
            continue;
        };
        let meanings = grouped.entry(pos).or_default();
        for item in meaning.split([',', '，', ';', '；', '/', '、']) {
            let item = item.trim().trim_matches(['。', ' ']);
            if item.is_empty() {
                continue;
            }
            let is_redundant_run_word =
                matches!(item, "奔跑" | "跑步") && meanings.iter().any(|existing| existing == "跑");
            if !is_redundant_run_word && !meanings.iter().any(|existing| existing == item) {
                meanings.push(item.to_string());
            }
        }
    }
    let mut positions: Vec<(&str, u8, usize)> = grouped
        .iter()
        .filter_map(|(pos, meanings)| {
            let weight = weights.get(pos).copied()?;
            (!meanings.is_empty()).then(|| {
                (
                    *pos,
                    weight,
                    order
                        .iter()
                        .position(|candidate| candidate == pos)
                        .unwrap_or(usize::MAX),
                )
            })
        })
        .collect();
    positions.sort_by_key(|(_, weight, rank)| (std::cmp::Reverse(*weight), *rank));
    positions
        .into_iter()
        .take(3)
        .map(|(pos, _, _)| {
            let mut meanings = grouped.remove(pos).unwrap_or_default();
            meanings.truncate(5);
            (pos.to_string(), meanings.join("，"))
        })
        .collect()
}

fn map_tags(tags: &str) -> Vec<&'static str> {
    let mut mapped = Vec::new();
    let normalized = tags.to_ascii_lowercase();
    if normalized
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|tag| tag == "zk" || tag == "junior")
    {
        mapped.push("初中");
    }
    let is_high_school = normalized
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|tag| tag == "gk" || tag == "senior");
    if is_high_school {
        mapped.push("高中");
    }
    if normalized
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|tag| tag == "gk")
    {
        if is_high_school {
            mapped.push("高考");
        }
    }
    mapped
}

fn map_exchange(exchange: &str) -> String {
    let mut entries = exchange
        .split('/')
        .filter_map(|part| {
            let (kind, form) = part.split_once(':')?;
            let label = match kind.trim() {
                "p" => "过去式",
                "d" => "过去分词",
                "i" => "现在分词",
                "3" => "第三人称单数",
                "r" => "比较级",
                "t" => "最高级",
                "s" => "名词复数",
                _ => return None,
            };
            let form = form.trim();
            (!form.is_empty()).then(|| format!("{label} {form}"))
        })
        .collect::<Vec<_>>();
    let preferred_order = [
        "过去式 ",
        "过去分词 ",
        "现在分词 ",
        "第三人称单数 ",
        "名词复数 ",
        "比较级 ",
        "最高级 ",
    ];
    entries.sort_by_key(|entry| {
        preferred_order
            .iter()
            .position(|prefix| entry.starts_with(prefix))
            .unwrap_or(usize::MAX)
    });
    let mut seen_forms = std::collections::HashSet::new();
    entries
        .into_iter()
        .filter(|entry| {
            let Some((_, form)) = entry.split_once(' ') else {
                return false;
            };
            seen_forms.insert(form.to_lowercase())
        })
        .collect::<Vec<_>>()
        .join("；")
}

#[cfg(test)]
mod tests {
    use super::{
        map_exchange, map_tags, parse_part_of_speech_definitions, short_definition, DictionaryState,
    };
    use rusqlite::Connection;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn formats_local_entry_fields() {
        assert_eq!(
            short_definition("v.", "吃；进食；消耗"),
            "v. 吃；进食；消耗"
        );
        assert_eq!(short_definition("v:100", "v. 吃, 腐蚀"), "v. 吃, 腐蚀");
        assert_eq!(short_definition("n:100", "苹果"), "n. 苹果");
        assert_eq!(
            short_definition("n:100", "工具；器具；方法；手段；工具软件"),
            "n. 工具；器具；方法；手段；工具软件"
        );
        assert_eq!(
            short_definition("n:100", "n. 工具/器具\n手段；方法"),
            "n. 工具/器具；手段；方法"
        );
        assert_eq!(
            map_exchange("i:eating/s:eats/p:ate/0:eat/1:1/d:eaten/3:eats/p:ate/x:ignored"),
            "过去式 ate；过去分词 eaten；现在分词 eating；第三人称单数 eats"
        );
        assert_eq!(map_tags("zk gk cet4"), vec!["初中", "高中", "高考"]);
    }

    #[test]
    fn opens_and_queries_a_local_ecdict_database() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("test-temp")
            .join(format!(
                "minitrans-dictionary-test-{}-{unique}",
                std::process::id()
            ));
        fs::create_dir_all(&root).unwrap();
        let database_path = root.join("ecdict.db");
        let database = Connection::open(&database_path).unwrap();
        database.execute_batch(
            "CREATE TABLE stardict(word TEXT PRIMARY KEY, phonetic TEXT, translation TEXT, pos TEXT, exchange TEXT, tag TEXT);
             INSERT INTO stardict VALUES('eat', 'i:t', 'v. 吃, 进食, 消耗\nn. 食物', 'v:80/n:20', 'p:ate/d:eaten/i:eating/3:eats/s:eats', 'zk gk');",
        ).unwrap();
        drop(database);

        let state = DictionaryState::new(root.clone());
        let result = state.lookup("英汉互译：EAT").unwrap().unwrap();
        let result: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(result["word"], "eat");
        assert_eq!(result["shortDef"], "v. 吃, 进食, 消耗");
        assert_eq!(
            result["definitions"],
            serde_json::json!([
                {"pos": "v.", "meaning": "吃，进食，消耗"},
                {"pos": "n.", "meaning": "食物"}
            ])
        );
        assert_eq!(result["phonetic"], "i:t");
        assert_eq!(result["tags"], serde_json::json!(["初中", "高中", "高考"]));
        assert_eq!(
            result["word_forms"],
            "过去式 ate；过去分词 eaten；现在分词 eating；第三人称单数 eats"
        );
        assert!(state.lookup("汉译英：吃").unwrap().is_none());
        drop(state);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn compact_definitions_merge_verbs_filter_rare_pos_and_limit_meanings() {
        let definitions = parse_part_of_speech_definitions(
            "vt. 跑, 奔跑, 跑步, 运行, 经营, 行驶, 持续\nvi. 跑, 运转, 连续\nn. 跑, 赛跑, 运转, 连续\nadj. 熔化的, 融化的, 浇铸的\nadv. 快速地, 迅速地\nprep. 越过",
            "v:100/n:80/adv:10/prep:1",
        );
        assert_eq!(
            definitions,
            vec![
                ("v.".to_string(), "跑，运行，经营，行驶，持续".to_string()),
                ("n.".to_string(), "跑，赛跑，运转，连续".to_string()),
                ("adv.".to_string(), "快速地，迅速地".to_string()),
            ]
        );
        assert!(!definitions
            .iter()
            .any(|(pos, _)| pos == "vt." || pos == "vi." || pos == "adj."));
    }

    #[test]
    fn deferred_initialization_keeps_database_work_out_of_the_constructor() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("test-temp")
            .join(format!(
                "minitrans-deferred-dictionary-test-{}-{unique}",
                std::process::id()
            ));
        let state = DictionaryState::new_deferred(root.clone());
        assert_eq!(state.status().message, "正在初始化本地词库…");
        state.initialize();
        let status = state.status();
        assert!(!status.available);
        assert!(status.cache_available);
        drop(state);
        let _ = fs::remove_dir_all(root);
    }
}

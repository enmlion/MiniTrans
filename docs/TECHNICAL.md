# MiniTrans 技术文档

本文说明 MiniTrans 当前代码结构、窗口职责、前后端接口、主要请求流程、缓存位置、配置保存和 Windows 构建方式。文件路径均以仓库根目录为起点。

## 项目概览

MiniTrans 是 Windows 桌面词典与翻译程序。前端使用 React 和 TypeScript，构建工具为 Vite。桌面窗口、系统集成和网络请求由 Tauri v2 与 Rust 实现。前后端通过 Tauri command 和事件通信。

当前版本为 `1.8.1`，版本号在根目录 `package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 中保持一致。第一位由用户决定，第二位在新增功能时由维护者递增，第三位在修复问题或其他维护调整时由维护者递增。

```mermaid
flowchart LR
  U[用户输入或系统选区] --> W[React WebView 窗口]
  W -->|invoke command| T[Tauri Rust 层]
  T --> R[路由与业务状态]
  R -->|HTTP SSE / WebSocket| P[翻译与 TTS 服务]
  R --> D[本地 ECDICT 与 SQLite 缓存]
  T -->|事件与结果| W
  S[Windows 鼠标钩子 / UI Automation] --> T
  T --> X[工具条、翻译弹窗、词典窗口]
```

## 代码目录

| 路径 | 职责 |
| --- | --- |
| `index.html` → `src/main.tsx` | Vite 页面入口，挂载 React 并载入全局样式 |
| `src/App.tsx` | 根据 Tauri 窗口 label 选择工具条、翻译弹窗或词典设置界面，维护应用配置和划词翻译状态 |
| `src/components/DictionaryTranslation.tsx` | 词典查询、单词与短语结果、中文和英文句子翻译、纠错以及句子快捷工具 |
| `src/components/ReadAloudButton.tsx` | 系统语音与 TTS API 的统一朗读入口、停止、错误提示和悬停触发 |
| `src/components/AnimatedMarkdown.tsx` | 译文 Markdown 展示与文字出现效果 |
| `src/views/SettingsView.tsx` | API、词典、朗读、常规偏好、外观和缓存管理设置界面 |
| `src/views/ToolbarView.tsx` | 划词后显示的轻量操作条，提供翻译、复制、展开到词典窗口 |
| `src/styles.css` | 三类窗口的基础样式、布局、滚动、动画与窗口特定样式 |
| `src/types.ts` | 前端共享配置类型、默认值、API 预设、窗口 label |
| `src-tauri/src/main.rs` | Rust 可执行程序入口，初始化启动日志并调用 `minitrans_lib::run` |
| `src-tauri/src/lib.rs` | Tauri command 注册、应用启动、窗口操作、翻译、词典工具和 TTS 命令 |
| `src-tauri/src/config.rs` | Rust 配置结构、默认值、验证、迁移和本机 JSON 保存 |
| `src-tauri/src/secrets.rs` | 通过 Windows 凭据管理器读取、保存和删除密钥 |
| `src-tauri/src/cache_storage.rs` | 解析缓存目录优先级，验证目录并迁移缓存文件 |
| `src-tauri/src/translator.rs` | API 请求构造、认证、SSE 解码、服务错误处理和 Youdao 翻译适配 |
| `src-tauri/src/dictionary.rs` | ECDICT SQLite 读写、导入校验、状态维护以及持久缓存表 |
| `src-tauri/src/selection.rs` | Windows 鼠标钩子、选区读取、UI Automation 与剪贴板兜底 |
| `src-tauri/src/tray.rs` | 系统托盘、启停划词、设置入口和退出动作 |
| `src-tauri/tauri.conf.json` | 应用标识、窗口定义、CSP、安全 capability 和 bundle 配置 |
| `src-tauri/capabilities/default.json` | 三类窗口可调用的 Tauri 窗口权限 |

## 窗口与启动

### 窗口职责

Tauri 配置中有三个窗口 label。划词工具条和翻译窗在启动阶段创建，设置主窗口由 Rust 在首次需要时创建。

| Label | 前端职责 | 行为 |
| --- | --- | --- |
| `settings` | 词典主界面和设置页 | 应用启动时显示。词典页和设置页共享此窗口，通过设置侧栏切换 |
| `translator` | 划词翻译弹窗 | 默认隐藏，收到选区后显示译文并按结果高度调整窗口 |
| `toolbar` | 划词操作工具条 | 默认隐藏、透明、置顶且不可抢焦点，贴近所选文本显示 |

`translator` 和 `toolbar` 在应用启动时创建并隐藏常驻，保证划词操作不需要等待 WebView 启动。`settings` 主窗口在启动时由 `setup` 调用 `present_dictionary_window` 首次打开，实际创建由 `get_or_create_settings_window` 完成。设置窗正常关闭时销毁，`Destroyed` 事件重置首次居中状态。之后从单实例回调、托盘或命令再次打开时，仍通过同一个函数按需创建。创建过程使用互斥锁并在锁内二次查询，避免托盘与单实例回调并发创建重复窗口。窗口销毁会卸载 React 树并清理其监听器。

所有窗口隐藏时 CSS 动画通过 `visibilitychange` 暂停播放。后台缓存预生成任务由 Rust `CacheGenerationManager` 持有，不依赖设置窗或 React 组件存活。设置窗重新创建后查询任务状态并恢复进度展示。缓存页统计按进入页面和任务完成事件刷新，不使用持续轮询。

`src/App.tsx` 通过 `getCurrentWindow().label` 解析当前视图。`settings` 是词典工作区和设置工作区所在窗口，`translator` 是轻量划词翻译卡片，`toolbar` 是按钮工具条。

### 启动顺序

`src-tauri/src/lib.rs::run` 负责注册单实例插件、读取配置、管理 Rust 状态并注册 command。setup 阶段创建窗口、应用图标和系统托盘，展示词典主窗口，然后在后台线程初始化 ECDICT 和 SQLite 连接。划词 hook 在另一个后台线程启动。

托盘创建失败时会记录到启动日志，并让主窗口保留任务栏入口。托盘成功时，托盘菜单可启停划词、打开设置和退出应用。

应用名称、窗口标题和托盘悬停提示统一使用 `MiniTrans`。Tauri 安装包和 Rust 创建的窗口使用 `src-tauri/icons/icon.ico`。系统托盘使用 `src-tauri/icons/tray-icon.png`。

### 窗口边界

翻译弹窗根据结果 DOM 高度调整窗口，并读取显示器工作区和缩放比例限制尺寸。Rust 的 `clamp_window_to_work_area` 负责最终位置边界修正，避免窗口进入屏幕外或任务栏区域。划词工具条也在显示前按工作区夹取坐标。

## 前后端通信

前端通过 `@tauri-apps/api/core` 的 `invoke` 调用 Rust command，通过 `@tauri-apps/api/event` 监听异步流和窗口事件。长请求使用 `requestId` 识别当前请求，取消 command 会让旧请求退出，前端只接收当前 id 的事件。

### 主要事件

| 事件名 | 发送方 | 接收方 | 用途 |
| --- | --- | --- | --- |
| `translation://chunk` | Rust translator | `translator` 窗口 | 划词翻译弹窗流式译文片段 |
| `minitrans://selection` | Rust 窗口命令 | `translator` 窗口 | 传入选中文本和新会话标记 |
| `minitrans://toolbar-selection` | Windows selection worker | `toolbar` 窗口 | 新划词到达时重置工具条状态 |
| `minitrans://dictionary-selection-ready` | Rust 窗口命令 | `settings` 窗口 | 通知词典窗口读取待处理选区 |
| `dictionary://explanation-chunk` | Rust translator | `settings` 窗口 | AI 词典讲解流式片段 |
| `dictionary-text-translation://chunk` | Rust translator | `settings` 窗口 | 句子译文流式片段 |
| `dictionary-expression-correction://result` | Rust command | `settings` 窗口 | 表达纠错结构化结果 |
| `dictionary-sentence-tool://chunk` | Rust translator | `settings` 窗口 | 语法拆解或写作升级流式片段 |
| `dictionary://download-progress` | Rust downloader | `settings` 窗口 | ECDICT 下载、校验和安装进度 |
| `dictionary://status` | Rust 初始化 worker | `settings` 窗口 | ECDICT 与缓存可用状态 |
| `minitrans://motion-level` | Rust settings command | 前端窗口 | 动效强度即时同步 |
| `minitrans://loading-style` | Rust settings command | 前端窗口 | 加载动画即时同步 |
| `minitrans://text-reveal-style` | Rust settings command | 前端窗口 | 译文出现效果即时同步 |
| `minitrans://reading-typography` | Rust settings command | 前端窗口 | 字体和字号即时同步 |

### Command 分类

全部 command 的注册位置在 `src-tauri/src/lib.rs::run` 的 `generate_handler!`。调用参数以对应 Rust 函数签名为准。

| 分类 | Command |
| --- | --- |
| 配置与外观 | `get_config`、`get_reading_engine`、`save_config`、`set_motion_level`、`set_loading_style`、`set_text_reveal_style`、`set_reading_typography` |
| 词典与下载 | `dictionary_status`、`import_dictionary_db`、`download_import_dictionary`、`cancel_dictionary_download`、`dictionary_lookup_local`、`dictionary_random_words`、`dictionary_lookup`、`dictionary_explain`、`cancel_dictionary_explanation` |
| 缓存存储位置 | `cache_storage_info`、`set_cache_directory`、`open_cache_directory` |
| 缓存管理 | `cache_management_stats`、`export_word_cache`、`import_word_cache`、`clear_word_cache`、`preview_word_list`、`preview_ecdict_word_list`、`start_cache_generation`、`cache_generation_status`、`cache_generation_control` |
| 句子功能 | `translate_dictionary_text`、`cancel_dictionary_text_translation`、`check_english_expression`、`cancel_english_expression_check`、`run_sentence_tool`、`cancel_sentence_tool` |
| TTS | `synthesize_speech` |
| 划词与窗口 | `get_toolbar_selection`、`show_dictionary_with_selection`、`take_dictionary_selection`、`show_main_window`、`show_translation_window`、`hide_main_window`、`minimize_window`、`show_settings_window`、`hide_window`、`set_translation_pinned`、`resize_translation_window` |
| 通用翻译 | `translate`、`cancel_translation`、`fetch_models` |

## 划词流程

Windows 版本在 `selection.rs` 启动 `WH_MOUSE_LL` 低级鼠标 hook。hook 回调只记录按下和抬起的位置、时间、窗口归属、手势序号及明显的非文本操作光标状态，耗时读取交给 worker 线程。

worker 先判断拖选位移是否达到 6px，或两次点击是否符合系统双击间隔和范围。它会跳过 MiniTrans 自身窗口、非客户区、截图和窗口操作光标，并在真正读取前确认目标窗口仍处于前台。

选区读取按以下顺序进行：

1. 后台线程初始化 COM 多线程单元和 UI Automation。
2. 通过 focused element 的 `TextPattern.GetSelection()` 读取目标应用的选区。
3. UI Automation 不支持或没有选区时，才尝试模拟 `Ctrl+C`。
4. Ctrl+C 兜底先以短重试打开剪贴板，再枚举格式。图片格式优先只备份 PNG，其次 DIBV5、DIB、Bitmap，避免重复复制多个大型等价图像表示；单个全局内存格式最多复制 64 MiB，总量最多 256 MiB。不可读或超限格式会记诊断并继续抓词，备份不完整时跳过恢复，避免用不完整快照清空原有内容。目标进程黑名单会跳过模拟键盘输入，覆盖 Windows Terminal、cmd、PowerShell 和系统截图工具。
5. 记录 Ctrl+C 前的剪贴板序列号，最多等待 250ms 轮询变化，再读取文本并核对序列号。读取格式时使用明确的 Win32 常量：`CF_UNICODETEXT` 为 13，仅此格式按有界的 UTF-16 code unit 序列解码；只有该格式不可用时才尝试 `CF_TEXT`（1），并通过 `MultiByteToWideChar(CP_ACP, ...)` 按当前 Windows ANSI 代码页转换，绝不把单字节数据当作 UTF-16。长度分别按字节和 `u16` code unit 计算，并以 NUL 终止符截断。抓词成功后，RAII guard 将剪贴板恢复交给后台线程重试，避免等待恢复期间拖慢工具条弹出；恢复前再次校验剪贴板序列号与所有者，避免覆盖用户后续复制操作。剪贴板读取失败、序列号未变和文本为空都会记入启动诊断日志。

选中文本保存在 Rust pending selection 状态中。worker 通知 `toolbar` 窗口刷新并显示工具条。工具条的「翻译」调用 `show_translation_window`，Rust 隐藏工具条、显示翻译弹窗并发出 `minitrans://selection`。工具条的「展开」调用 `show_dictionary_with_selection`，Rust 将文本交给词典主窗口处理。

## 翻译与词典路由

### 翻译服务适配

`config::ApiMode` 当前包含 OpenAI Chat Completions、OpenAI Responses、Claude Messages、Gemini 和 Youdao。前三类模型协议使用 SSE 流，Gemini 也由统一的 SSE 读取器处理。Youdao 使用独立的非流式签名请求。

`translator.rs` 负责请求体和认证方式：

| 模式 | 请求认证 | 译文解析 |
| --- | --- | --- |
| OpenAI Chat | Bearer API Key | `choices[0].delta.content` |
| OpenAI Responses | Bearer API Key | `response.output_text.delta` |
| Claude Messages | `x-api-key` 和 `anthropic-version` | text content block 事件 |
| Gemini | `x-goog-api-key` | candidate content parts，过滤 thought 内容 |
| Youdao | 应用 ID、应用密钥和签名 | 独立 JSON 响应 |

SSE 解码器处理分块 UTF-8、多个 `data:` 行和结束标记。网络错误不会输出密钥。接口返回的结构化错误会先提取有限长度的错误文本，并将保存的密钥替换为隐藏标记。

### 词典页路由

`DictionaryTranslation.tsx` 根据文本字符、长度和句子结构选择结果类型：

- 英文单词和英文短语使用 ECDICT 本地查询，并可按配置显示 AI 讲解。
- 中文短词或短语使用中译英核心词卡和 AI 讲解结构，不拼接 ECDICT 的英文词形。
- 英文句子进入翻译卡，提供风格切换、表达纠错、语法拆解和写作升级入口。
- 中文句子进入纯翻译卡，不渲染英文词典音标和词形信息。

单词和短语使用通用词典讲解，目标篇幅为 280～450 个汉字，分为核心画面、考试解析、3 个常见搭配和可选的近义词/词性辨析。考试解析最多 2～3 条，并按词条实际情况覆盖词形、固定搭配、易混词或熟词生义，不强行填充无关考点。词义或词形不存在时不强行编造。旧配置中的难度字段在读取时忽略。纠错只对英文表达候选执行。语法拆解仅接受英文句子，写作升级接受中英文句子。句子翻译仍按所选风格生成。

句子翻译风格有通用、口语化、专业的和友好的。切换风格会重新计算译文。语法拆解和写作升级由用户手动触发，不随普通翻译自动调用。

### 通用划词翻译

`translate` command 接收原文、请求 id、目标语言、是否强制句子翻译以及是否强制刷新。默认先查持久缓存，命中时直接返回 `{ text, cached: true }`。未命中则经 `translator::translate` 请求远程服务，成功得到非空译文后写入缓存，并返回 `cached: false`。强制刷新跳过读取并覆盖写入缓存。

## 本地词库与缓存

ECDICT 数据库和缓存数据库分别管理。ECDICT 以只读方式打开，MiniTrans 将查询结果解析成前端所需词头、释义、音标、词形和标签字段。通过设置页可以导入本地 `.db` / `.sqlite` 文件，也可以下载 ECDICT ZIP，解压后验证数据库并替换安装。

缓存位置由 `cache_storage.rs` 统一解析。优先使用配置 `customCacheDir` 指定的可写目录，其次使用 exe 同级 `cache/`，两者都不可写时回退到旧的系统目录。便携目录首次启用时会复制旧 AI SQLite、ECDICT 和 TTS 文件，保留原文件。设置页可切换目录，AI 缓存合并到目标数据库，ECDICT 在目标缺失时复制，TTS 目录迁移采用目录副本且原目录保留。系统兜底时词典仍在 `app_local_data_dir()/dictionary/`，TTS 仍在 `app_cache_dir()/tts/`。

SQLite 缓存文件名为 `minitrans-cache.sqlite`，保存于实际缓存位置的 `dictionary/` 中。表 `ai_explanations` 保存缓存 key、查询文本、响应文本和更新时间。当前写入此表的请求包括：

- AI 词典讲解。key 包含 API 模式、目标语言、固定标识 `high`、模型、endpoint 和规范化查询。保留 `high` 是为了直接复用历史高中档缓存，已有内容会保留，重新讲解才会按通用提示词刷新。
- 划词翻译。key 使用 `translate:v3:auto:` 前缀，并纳入目标语言、请求模式、provider/model、endpoint、提示词和 trim 后原文的摘要。
- 语法拆解和写作升级。两种工具各用独立标识，并保留历史默认档位的 key。

词典讲解 key 与划词翻译 key 不同，不能直接等同。简体中文普通翻译请求在自身翻译缓存未命中时，若输入是单个 ASCII 英文单词，会使用同一 provider/model/endpoint 配置对应的词典 key 查找已有讲解，不发起额外 AI 请求。命中后本地组装紧凑词卡，保留完整「核心画面 / 一句话释义」正文和 `==...==` 核心标记，从 ECDICT 提取词性、音标，并从讲解缓存提取最多三条搭配和一条例句。划词窗口只在单词词卡的 Markdown 段落中将 `==...==` 渲染为浅蓝圆角高亮。句子翻译、其他目标语言、强制刷新和不符合词典输出结构的旧缓存不会走该复用路径。缓存命名空间升级至 v3 后，旧版纯文本译文不再参与查询，原记录仍保留在数据库中。

词典基本查询来自 ECDICT 数据库，不通过上述 AI 缓存保存。词典页句子译文另有前端内存缓存，按原文、方向、目标语言、风格和模型区分，最多保留 100 项，应用退出后不保留。

TTS 音频缓存是独立的 MP3 文件，放在实际缓存位置的 `tts/`。缓存摘要纳入文本、模型、音色、语速和 endpoint。它与 SQLite AI 缓存分开。

### 缓存管理页

设置侧栏的「缓存管理」页仅管理 `minitrans-cache.sqlite` 中的 `ai_explanations` 表。统计通过记录数和 key/query/response 的 UTF-8 字节长度估算，不代表 SQLite 页面或 WAL 文件的实际磁盘占用。清空操作只执行该表的 `DELETE`，不操作只读 ECDICT 文件，也不访问 TTS 文件目录。

清空 AI 缓存前，前端在 `SettingsView.tsx` 显示应用内确认弹窗，列出当前条目数和估算大小，并说明涉及词典讲解、划词翻译与句子工具缓存。取消按钮默认获得焦点；Esc 或点击遮罩会取消确认。确认期间按钮禁用并显示处理中状态，避免重复调用。缓存计数为 0 或统计尚未就绪时，入口按钮禁用。清空成功后关闭弹窗并立即刷新统计，失败时在弹窗中显示错误。此交互复用既有 `clear_word_cache` command，没有改变后端删除范围或数据库逻辑。

导出 JSON envelope 包含 `version`、`exported_at`、`type` 和 `items`。每个 item 只包含 `cache_key`、`query`、`response` 和 `created_at`。导入在 JSON 类型、版本、字段和尺寸校验后使用单一 SQLite 事务，以 `cache_key` 合并。内容一致的记录跳过，内容不同但导入时间较新的记录覆盖，其余记录跳过。导入文件不会应用到配置或 TTS 缓存。

批量预生成支持 UTF-8 `.txt` 词表和 ECDICT 的日常常用词、高考、四级、六级预设。高考、四级和六级分别匹配 `tag` 中的 `gk`、`cet4`、`cet6`。日常常用词按 `frq` 升序选取前 2500 个 `frq > 0` 的词条，词库缺少 `frq` 字段时按 `oxford = 1` 筛选。内置词表只保留由英文字母、连字符和撇号组成的词条。

前端展示预览和缓存命中数，Rust worker 以 1 至 5 个并发任务生成通用词典讲解。批量与单次查询使用同一缓存键，已有记录自动跳过。暂停或停止后重新载入相同词表即可续跑未缓存词。请求遇到 429 或超时/连接错误最多重试两次，并逐项报告失败。当前任务进度存于内存，应用退出后不持久化任务队列。

## 朗读与 TTS

所有喇叭入口复用 `ReadAloudButton.tsx`。系统离线模式使用 WebView `speechSynthesis`，等待可用音色列表，按英音或美音选择语言相符的语音，并将全局速度映射到 utterance rate。中文文本优先选中文系统语音。

TTS API 模式由 Rust 后端代理，不让前端直接向 TTS 服务发送 API Key。后端按 Base URL 识别协议：

- 普通兼容服务使用 HTTP POST `/v1/audio/speech`，以 MP3 字节返回。
- `aliyuncs.com` Host 使用 DashScope WebSocket `/api-ws/v1/inference`，按 run-task、task-started、continue-task、finish-task 和 task-finished 的顺序执行。文本和音频 Binary 帧由 Rust 处理，连接和读取设置 15 秒超时。

音频字节在前端转为 Blob URL 播放，播放结束或失败时释放 URL。开始新朗读或再次点击停止时会停止当前 Audio 和系统语音队列。TTS 请求失败会显示提示，不会将 TTS API 错误静默切到系统语音。

常规偏好保存美音音色 ID、英音音色 ID、发音偏好、速度、自动发音和悬停发音。英音 ID 为空时回退到美音 ID。悬停发音在指针停留超过 200ms 后触发，离开按钮时清理等待定时器。

## 配置与本机数据

`AppConfig` 在 Rust 和前端 `TranslationConfig` 中各有一份序列化契约。Rust 通过 `serde(rename_all = "camelCase")` 与前端字段名对齐。新字段应同步更新 Rust 结构、前端类型、默认配置、加载映射和保存 payload。

Windows 配置文件路径为 `%LOCALAPPDATA%\MiniTrans\config.json`。普通 API 地址、模型和用户偏好继续保存在 JSON。主翻译 API Key 按 API 模式分别存入 Windows 凭据管理器，TTS API Key 使用独立凭据项。`get_config` 只向前端返回密钥是否已配置，不返回密钥内容。API Key 字段在 JSON 序列化时被跳过，设置保存不会把密钥写回配置文件。

启动时会迁移旧 `config.json` 中的主 API Key、各 API profile 的密钥和 TTS API Key。迁移先写入 Windows 凭据管理器，全部成功后再保存去除密钥字段的 JSON。密钥替换和清除使用同一凭据项。模型列表请求和 TTS 播放在 Rust 后端读取凭据；用户正在输入的新密钥只在本次设置保存或测试调用中由前端提交给后端。缓存导出仍只包含缓存表数据。

其他本机数据路径如下。缓存按自定义目录、exe 同级 `cache/`、系统目录的顺序选择可写位置。

| 数据 | 自定义目录或便携缓存根目录下的路径 | 系统兜底或独立路径 |
| --- | --- | --- |
| ECDICT 本地词库 | `dictionary/ecdict.db` | `app_local_data_dir()/dictionary/ecdict.db` |
| SQLite AI 缓存 | `dictionary/minitrans-cache.sqlite` | `app_local_data_dir()/dictionary/minitrans-cache.sqlite` |
| TTS MP3 缓存 | `tts/` | `app_cache_dir()/tts/` |
| 启动诊断日志 | — | `%LOCALAPPDATA%\MiniTrans\startup.log` |
| WebView2 用户数据 | — | 启动时选出的可写 WebView2 数据目录 |

WebView2 路径会尝试应用本地数据、系统临时目录和 exe 同级目录等候选位置。启动日志记录阶段、窗口创建、hook 和托盘初始化结果，不应写入 API Key。

## 安全与权限

前端 invoke 仅来自 MiniTrans 自己创建的 Tauri WebView。`capabilities/default.json` 只匹配 `translator`、`toolbar` 和 `settings` 窗口，并开放所需窗口操作权限。CSP 允许本地 IPC 和 Blob 音频播放。

远程主 API 地址要求 HTTPS，本机回环地址允许 HTTP。URL 中不允许用户名、密码、片段或常见密钥 query 参数。API Key 放入独立配置字段，不拼入 API URL。TTS API Key 也经 Rust 后端使用。调试和提交前不要把本机 `config.json` 或数据库文件加入版本控制。

Windows 选区的模拟 Ctrl+C 仅用于 UI Automation 无法取到文本时的兜底。系统终端、命令行 shell 和截图工具位于兜底黑名单中。剪贴板快照包括可复制的全局内存格式和位图，恢复时检查序列号和所有者，尽量避免覆盖用户后续复制操作。

## 开发与构建

### 前端

仓库根目录运行：

```powershell
npm install
npm run build
```

`npm run build` 先执行 `tsc -b`，再执行 Vite production build，输出到 `dist/`。

### Rust 检查

```powershell
cd src-tauri
cargo fmt --check
cargo check --locked
```

Windows Release 示例：

```powershell
cd D:\MiniTrans
npm run build
cd src-tauri
cargo build --release --locked
```

Rust 构建使用项目默认输出目录 `D:\MiniTrans\src-tauri\target`，不需要额外设置 `CARGO_TARGET_DIR`。exe 位于 `src-tauri\target\release\minitrans.exe`。发布安装包需要使用 Tauri CLI，以及相应 NSIS 或 WiX 工具。若构建临时文件需要指定 `TEMP` 或 `TMP`，应在单条命令中将其指向 D 盘。

### 测试

Rust 单元测试位于各模块的 `#[cfg(test)]` 部分。可在 `src-tauri` 目录运行 `cargo test --locked`。测试覆盖配置迁移、API 响应解码、缓存 key、词典解析和 TTS/窗口辅助逻辑。前端构建包含 TypeScript 项目检查。

## 排查建议

| 现象 | 先检查 |
| --- | --- |
| 没有显示划词工具条 | 设置中的「显示划词工具条」、托盘暂停状态、目标窗口是否在剪贴板兜底黑名单，以及 UI Automation 是否能读到选区 |
| 翻译请求失败 | API 模式、API Host、API Path、模型、密钥和 endpoint HTTPS 校验。可查看 `%LOCALAPPDATA%\MiniTrans\startup.log` 的无密钥诊断记录 |
| 词典单词没有本地结果 | 设置页 ECDICT 状态、`ecdict.db` 是否成功导入以及数据库表结构 |
| TTS 没有声音 | 朗读引擎、TTS Base URL、模型、音色、API Key、系统语音语言包以及 WebView2 可用语音列表 |
| 窗口内容或边界异常 | 浏览器缩放、显示器 DPI、工作区尺寸和 `resize_translation_window` / `clamp_window_to_work_area` 相关逻辑 |

## 关键实现入口

- 应用初始化和 command 注册：`src-tauri/src/lib.rs::run`
- 配置读写和校验：`src-tauri/src/config.rs::load`、`ConfigState::save`
- provider HTTP/SSE 适配：`src-tauri/src/translator.rs::translate_to_inner`
- 划词 hook 和工作线程：`src-tauri/src/selection.rs::mouse_hook`、`selection_worker`
- ECDICT 与 SQLite 缓存：`src-tauri/src/dictionary.rs::DictionaryState`
- 划词翻译弹窗请求由 `src/App.tsx::translate` 发起
- 词典查询、路由和句子工具：`src/components/DictionaryTranslation.tsx::search`
- 朗读控制器：`src/components/ReadAloudButton.tsx`

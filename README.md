# MiniTrans

MiniTrans 是一款面向 Windows 的桌面词典与划词翻译工具。选中文本即可打开小窗查看译文，也可以在主界面查单词、阅读 AI 词条讲解、翻译句子和练习英文表达。

本文对应 **MiniTrans 1.8.0**。更新记录见 [CHANGELOG.md](CHANGELOG.md)。

- [安装与首次使用](#安装与首次使用)
- [查词、翻译与划词](#查词翻译与划词)
- [朗读与发音](#朗读与发音)
- [缓存与隐私](#缓存与隐私)
- [常见问题](#常见问题)
- [源码构建](#源码构建)
- [界面截图](#界面截图)

## 安装与首次使用

### 获取程序

MiniTrans 依赖 Microsoft Edge WebView2 Runtime。可先查看 [GitHub Releases](https://github.com/enmlion/MiniTrans/releases) 是否有 Windows 构建产物。如果没有可用附件，可以按下文的[源码构建](#源码构建)生成 `minitrans.exe`。

### 先配置哪些功能

| 想使用的功能 | 需要准备什么 |
| --- | --- |
| 离线查英文释义、音标和词形 | 下载或导入 ECDICT 词库。查已收录的词条无需 API Key |
| 在线翻译、AI 讲解、表达纠错、语法拆解和写作升级 | 配置支持相应功能的翻译服务。AI 讲解和句子工具需要大模型接口 |
| 系统离线朗读 | Windows 已安装相应语言的语音包，且 WebView2 能使用该音色 |
| 在线朗读 | 单独配置 TTS 服务、密钥、模型和音色 |

1. 打开 MiniTrans。若左侧菜单已收起，点击主界面左上角的侧栏按钮展开。也可以右击系统托盘中的 MiniTrans 图标，选择「设置」。
2. 在「词典翻译」页的「本地词库（ECDICT）」区域点击「下载并导入 ECDICT（约 207 MB）」。已有词库时，可以粘贴 `ecdict.db` 的完整路径并点击「导入词库」。导入成功后，尝试查询 `run`。
3. 如需在线功能，进入「翻译服务」配置接口。保存后可输入 `I like cats.` 验证句子翻译，或在其他应用中选中一段英文验证浮窗。

### 配置翻译服务

| API 模式 | 需要填写 | 接口路径示例 |
| --- | --- | --- |
| OpenAI Chat Completions 兼容 | API 主机、路径、模型名、API Key | `/chat/completions` |
| OpenAI Responses API 兼容 | API 主机、路径、模型名、API Key | `/responses` |
| Claude Messages API 兼容 | API 主机、路径、模型名、API Key | `/messages` |
| Google Gemini API 兼容 | API 主机、路径、模型名、API Key | `/models/{model}:streamGenerateContent?alt=sse` |
| 有道智云翻译 API | 应用 ID 和应用密钥 | 使用内置的有道翻译接口 |

- 以服务商给出的地址和模型名为准。以 OpenAI 兼容 Chat 接口为例，若完整地址是 `https://example.com/v1/chat/completions`，主机可填 `https://example.com/v1`，路径填 `/chat/completions`。
- 核对页面显示的完整地址预览后点击「保存设置」。远程接口需使用 HTTPS。本机回环地址允许 HTTP。密钥请填在独立输入框中。
- 支持模型列表的服务可尝试点击「获取」。如果服务不提供模型列表，也可以直接填写模型名。有道模式适用于翻译，不提供模型列表和大模型词典讲解。
- 「提示词」页可自定义通用翻译的系统提示词。可用 `{target_lang}` 引用目标语言。词典 AI 讲解和句子工具使用各自的内置提示词。

## 查词、翻译与划词

### 在主界面输入文字

**Enter** 提交查询，**Shift+Enter** 换行。可以使用「英汉互译」，也可以在输入区选择翻译方向。

| 输入示例 | 可以查看的结果 |
| --- | --- |
| `run` 或 `run into` | 在词库有匹配时查看词头、释义和音标等本地信息，并可按设置自动或手动加载 AI 讲解 |
| `随机应变` | 查看英文核心表达与中文讲解 |
| `He go to school yesterday.` | 查看句子译文。识别到明显问题时会显示「表达纠错」，给出改写建议和中文说明 |
| `The book that you lent me was surprisingly useful.` | 查看译文，按需打开「语法拆解」，分析句子主干、修饰成分并对照直译与意译 |
| `这次合作让我们学到了很多。` | 查看英文译文，按需打开「写作升级」，获取两种英语表达和改写说明 |

通用词典讲解包含核心画面、考试解析与常见搭配，适合时会补充近义词与词性辨析。可在「常规偏好 → AI 词典讲解」选择自动讲解或手动触发。

单个英文单词以简体中文为目标语言时，划词翻译会优先检查当前服务配置下的词典讲解缓存。命中后使用缓存讲解和本地 ECDICT 组装紧凑词卡，显示核心释义、词性、音标、常见搭配和例句，不会为此额外请求 AI。

支持风格切换的句子结果可在「通用」「口语化」「专业的」「友好的」之间切换。表达纠错针对英文表达，未检测到明显错误时面板不显示。语法拆解适用于英文句子，写作升级支持中英文句子，均由用户点击触发。

### 在其他应用中划词

1. 在浏览器、文档或其他支持文本选择的应用中拖选文字，也可以双击选中英文单词。
2. 使用选区附近的工具条。**翻译**打开小窗，**复制**将选中的原文写入剪贴板，**在主窗口展开**将选区交给主界面继续查询。
3. 在翻译小窗可以选择目标语言、朗读原文、复制译文和置顶。底部的「已缓存」表示命中本地结果，「在线」表示此次由服务生成。点击「重新翻译」会跳过读取缓存并在成功后更新该条结果。

可在「常规偏好」关闭划词工具条，也可以通过托盘菜单临时暂停划词。部分应用不开放文本选区，终端和截图工具也会跳过模拟复制的兜底流程。

在「外观与动效」页可以调整字体、字号、动效强度、加载动画和译文出现方式。

## 朗读与发音

在「常规偏好 → 朗读引擎」选择模式，并点击「试听」播放测试句。

| 朗读引擎 | 配置方式 |
| --- | --- |
| 系统离线语音（默认） | 使用 WebView2 能访问的系统语音。无需填写 TTS 密钥 |
| TTS API | 填写 API Base / Host、TTS API Key、模型名和音色 ID。支持 OpenAI 兼容的 `/v1/audio/speech` 和阿里云百炼 DashScope WebSocket |

「常规偏好」还可以设置默认美音或英音，以及 `0.5x`、`1.0x`、`1.5x` 语速。TTS 英音 ID 留空时使用美音 ID。可分别开启「自动发音」和「鼠标悬停发音」。启用悬停发音后，指针停留在喇叭按钮约 200 ms 会触发一次朗读。

划词工具条和翻译窗启动时预创建并隐藏常驻，以保持快速响应。主词典/设置窗口按需创建，关闭后销毁；批量缓存任务由 Rust 后端继续管理，重新打开设置可以恢复查看进度。

## 缓存与隐私

### 缓存保存在哪里

MiniTrans 优先使用自定义的可写目录，其次使用 `minitrans.exe` 同级的 `cache\`。两者都不可写时，会回到应用的系统数据目录和系统缓存目录。

| 数据 | 自定义目录或便携目录下的位置 |
| --- | --- |
| ECDICT 本地词库 | `dictionary\ecdict.db` |
| AI 讲解、划词译文和句子工具缓存 | `dictionary\minitrans-cache.sqlite` |
| 在线 TTS 音频 | `tts\` |

打开「缓存管理 → 存储位置」可确认实际路径和来源，也可更改目录、恢复默认或在资源管理器中打开。迁移会复制缓存，原目录文件会保留。应用内更新 ECDICT 或清空 AI 缓存分别作用于不同的文件或数据表。

主界面的句子译文还有临时内存缓存，退出 MiniTrans 后会清空，也不会加入导出的 JSON。

### 备份与批量预生成

- 「导出 JSON」备份持久 AI 缓存。「导入并合并」按缓存键去重，发生冲突时可用较新的记录更新。导出文件保留查询文本和模型响应，分享前请检查其中是否包含私人内容。
- 「清空 AI 缓存」仅清理持久 AI 缓存表。它会保留 ECDICT 词库和 TTS 音频。
- 「批量预生成缓存」接受 UTF-8 的 `.txt` 英文词表，可用换行、英文逗号或中文逗号分隔。已导入 ECDICT 时，可在内置词表下拉框中选择日常常用单词、高考单词、四级或六级，再点击「载入词表」。日常常用词优先按 ECDICT 词频筛选。
- 预览词条与命中数后再开始。默认并发为 3，可在 1～5 之间调整。支持暂停、继续、停止与重试失败项。重新载入相同词表时会跳过当前配置下已命中的词条。批量请求会消耗所选 AI 服务的额度，建议先从小词表开始。

### 密钥与联网边界

- 普通配置仍保存在 `%LOCALAPPDATA%\MiniTrans\config.json`。自 1.5.0 起，大模型 API Key 按模式存入当前 Windows 用户的凭据管理器，TTS API Key 单独保存。有道应用凭据沿用原有配置方式。
- 从旧版升级时，MiniTrans 会尝试迁移旧密钥，成功后清除配置文件中的对应明文字段。保存过的密钥在设置页只显示状态，保持输入框未编辑即可保留。输入新值或点击「清除」后，点击「保存设置」生效。
- AI 缓存导出不会附带应用设置、API 地址字段或凭据。在线功能会将待处理的文本发送给你配置的服务。处理私人文本时，请先确认服务商的数据政策。

## 常见问题

| 现象 | 建议检查 |
| --- | --- |
| 有词条释义，却没有 AI 讲解 | 确认已配置大模型服务，并检查是否选择了手动讲解 |
| 看不到划词工具条 | 确认应用仍在运行，划词未暂停，且「显示划词工具条」已开启。也可在其他应用中试一次 |
| 译文报错或无法获取模型 | 核对 API 模式、地址预览、模型名与密钥。确认接口可达且服务有可用额度 |
| 设置页的密钥输入框为空 | 若显示「已安全保存」，应用会继续使用本机凭据。输入框不会回显已保存的密钥 |
| 试听没有声音 | 系统模式下检查 Windows 语音包和音频输出。API 模式下，按试听错误提示核对 Base / Host、密钥、模型和音色 |
| 更换 API 或模型后没有命中旧缓存 | 缓存键包含相关服务信息。回到之前的配置，或让新服务生成结果 |
| 打开程序没有窗口 | 检查系统托盘与 WebView2 Runtime。可查看 `%LOCALAPPDATA%\MiniTrans\startup.log` 的启动诊断 |

## 源码构建

MiniTrans 使用 Tauri v2、Rust、React、TypeScript、Vite、Tailwind CSS 和 SQLite。

构建 Windows 桌面程序需要 Node.js 和 npm、Rust 的 MSVC 工具链、Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载，以及 WebView2 Runtime。环境安装步骤见 [Tauri Windows 构建先决条件](https://v2.tauri.app/start/prerequisites/#windows)。

在 PowerShell 中运行以下命令。

```powershell
git clone https://github.com/enmlion/MiniTrans.git
Set-Location MiniTrans
npm ci
npm run build
Set-Location src-tauri
cargo check --locked
cargo build --release --locked
```

- `npm run build` 执行 TypeScript 检查并输出 `dist/`。先完成这一步，Tauri 才能嵌入前端资源。
- 默认 Release 产物为 `src-tauri\target\release\minitrans.exe`。若设置了 `CARGO_TARGET_DIR`，产物生成在该目录的 `release\` 下。
- 仅构建 Windows NSIS 安装包可运行 `npm exec --yes --package @tauri-apps/cli@2 -- tauri build --bundles nsis`。默认输出到 `src-tauri\target\release\bundle\nsis\`。
- `npm run dev` 启动 Vite。单独在浏览器打开开发页面时，无法调用 Tauri 后端、托盘和划词钩子。
- 可在 `src-tauri` 目录运行 `cargo fmt --check` 和 `cargo test --locked`。

更多细节见 [技术文档](docs/TECHNICAL.md)、[源码目录](SOURCE_TREE.md)和[更新日志](CHANGELOG.md)。

## 界面截图

以下为仓库已有的旧版截图，当前界面和功能入口以本文及应用为准。

<img width="800" height="600" alt="MiniTrans 词典主界面" src="https://github.com/user-attachments/assets/d8eb5377-a72e-4ce6-ac41-497e36821b43" />

<details>
<summary>查看翻译服务、提示词、常规偏好与外观设置截图</summary>

### 翻译服务

<img width="800" height="675" alt="翻译服务设置" src="https://github.com/user-attachments/assets/ef02deb8-5ec7-41ee-b9b7-e26f268b4843" />

### 提示词

<img width="800" height="600" alt="系统提示词设置" src="https://github.com/user-attachments/assets/31346499-d373-4aca-a839-701b23c2d838" />

### 常规偏好

<img width="800" height="1361" alt="常规偏好设置" src="https://github.com/user-attachments/assets/21dd1fbf-7d3a-4474-b472-1934185ae4b2" />

### 外观与动效

<img width="800" height="600" alt="外观与动效设置" src="https://github.com/user-attachments/assets/2392f9c8-b738-46ee-bf59-daf25fe83152" />

</details>

## 致谢

本地英文词库由 [ECDICT](https://github.com/skywind3000/ECDICT) 提供。应用的桌面层使用 [Tauri](https://tauri.app/)。

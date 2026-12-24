# 更新日志

本记录按实际开发与用户复测时间整理。日期采用本机时区 Asia/Shanghai；截图反馈对应的日期按会话日期记载。

## 2026-12-21

### 项目创建与桌面骨架
- 从零建立 MiniTrans：Rust + Tauri v2、React、TypeScript、Vite、Tailwind CSS。
- 增加 translator、toolbar、settings 三个窗口，使用独立 label 选择前端视图；主窗口启动时隐藏，首次未配置密钥时显示设置窗口。
- 增加系统托盘菜单：启用/暂停划词、设置、退出；增加 Tauri v2 capability 权限和窗口配置。
- 建立 Rust 模块：配置、翻译、托盘、划词监听；配置写入应用配置目录。

### 划词与翻译
- 增加 Windows `WH_MOUSE_LL` 鼠标钩子与独立 channel/worker；处理拖选释放和双击，尝试通过 Ctrl+C 读取选区并恢复原剪贴板文本。
- 增加选区附近的无边框浮动翻译工具条；加入边缘位置限制。
- 增加 OpenAI Chat Completions SSE 后端转发、前端流式译文更新、朗读、复制和重新翻译。
- 将接口设置拆为 API 模式、密钥、主机、路径、模型；增加 OpenAI Chat、OpenAI Responses、Claude Messages、Gemini API 的请求与流式解析适配。
- 增加按当前 API 模式获取模型列表的按钮；保留手动输入模型名称。切换 API 模式时填入对应默认项并清空当前编辑的密钥。
- 配置读取兼容旧版保存的完整 API URL。

### 窗口界面与启动排查
- 按参考样式调整划词工具条为白底单按钮，点击时才打开翻译卡片；翻译卡片显示原文、流式译文及朗读、复制、重译操作。
- 修复工具条与设置页的尺寸溢出；为无边框设置和翻译窗口增加可拖动标题区域。
- 去除内层卡片的重复阴影和外层矩形透明边缘；为 Windows 窗口应用圆角裁剪。
- 发现并修复首轮 Rust 类型错误、前端命令与事件不匹配、配置字段映射缺失、SSE UTF-8 跨块损坏、流尾数据处理等问题。
- 增加 API 地址校验、模型列表解析保护、翻译超时与较明确的服务错误提示。

### WebView2 目录与普通权限启动
- 移除按 Admin/User 分支选择 `WebView2-Admin` / `WebView2-User` 的逻辑。
- WebView2 数据目录改为依次尝试：应用本地数据目录 `webview2`、系统临时目录 `MiniTrans-WebView2`、exe 同级 `data\\webview2`；每次尝试记录路径及创建/写入错误。
- 针对普通权限运行时的 `os error 5` 增加启动诊断，隔离启动确认前两个候选失败时能回退到 exe 同级目录并创建窗口。

### 托盘失败时的可见回退
- 普通权限启动日志显示 WebView2 初始化已成功，但 Windows 拒绝创建托盘图标（`os error 5`）。
- 增加明确的 RGBA fallback 托盘图标，尝试显式设为可见，并记录托盘创建结果。
- 托盘创建失败时不再让 Tauri setup 直接失败：首次运行或托盘不可用时显示设置窗口，后台按递增间隔重试托盘创建，并在日志中记录结果。
- 隔离启动确认：托盘失败时设置窗口仍可显示，程序不会只留在后台；普通权限下托盘注册本身仍可能被系统拒绝。

### 窗口控制
- 设置窗口和翻译卡片标题栏右侧增加最小化、最大化/还原、关闭三个窗口按钮，并配置对应 Tauri v2 窗口 capability。
- 按 Windows 标题栏 46 × 54 px 控件格统一设置页与翻译卡片的按钮宽度、高度、垂直居中和右边距。
- 明确托盘可用性对窗口行为的影响：托盘创建成功时关闭/隐藏进入托盘；托盘创建失败时窗口保留任务栏入口，关闭执行最小化而非隐藏，失焦不再自动隐藏。
- 窗口可调整大小；关闭设置窗口在无托盘模式下同样最小化到任务栏，避免只剩无法找回的后台进程。

### 验证与构建
- 前端 `npm run build` 通过。
- Rust `cargo check --locked` 通过（使用 Visual Studio Developer 环境；该环境的 MSVC `ring` C 编译需要 `CARGO_PROFILE_DEV_DEBUG=none`）。
- Rust 本地单元测试 5 项通过，覆盖旧配置兼容、模型端点拼接、API 模式 SSE 事件解码、UTF-8/SSE 分块处理与模型发现路径。
- Windows MSVC Release 构建成功；最终构建产物部署至 `src-tauri/target/release/minitrans.exe`。
- 2026-12-21 20:07：完成统一标题栏和无托盘回退行为；前端 Vite 构建、Windows MSVC Release 构建通过，并部署到指定 exe 路径。

## 2026-12-22

### 设置页与视觉细节
- 更新 Windows 应用图标资源 `src-tauri/icons/icon.ico`。
- API 密钥和有道密钥输入框增加显示/隐藏按钮；设置页长字段按可用宽度换行，避免控件挤出卡片。
- 调整设置窗口任务栏入口与窗口呈现逻辑；配置文件先写临时文件，替换失败时保留原配置。

### 全局动效与翻译反馈
- 新增全局动效强度“关闭、弱、标准、强”，通过 `data-motion` 和 CSS 变量控制工具条、翻译弹窗、按钮和流式状态，并在 Tauri 窗口间即时同步。
- 新增加载动画样式“字符解码、跨语滑翔、扫光骨架、灵动气泡”，首字到达前显示固定高度的加载区域；按动效强度调整或关闭动画。
- 新增译文出现样式“墨水对焦、乱码解码、光斑揭开、字幕上推、气泡微弹”，设置页提供重播预览。仅包装新到达的 Markdown 文本节点，复制仍使用原始译文内容。
- 为流式状态加入译文末尾光标反馈，收敛加载区和译文切换时的视觉变化。

### 翻译窗口布局与屏幕边界
- 原文区限制为 60px 并允许内部滚动；标题、语言栏和底栏保持固定，译文区占据剩余空间并独立滚动。
- 自动撑高按受限后的原文区高度计算，Translator 最小高度调整为 240px，最大高度按当前显示器工作区动态限制。
- 翻译弹窗显示及调整大小后、划词悬浮条显示时，按当前显示器工作区进行边界夹取，预留 12 个逻辑像素的安全边距并考虑 DPI 缩放。
- 划词复制等待设置 500ms 上限，超时后记录诊断信息，避免等待无期限延长。

### 兼容性与构建验证
- 新增动效配置字段均提供旧配置默认值，保存时校验可选值；设置变更通过 Tauri 事件同步到其他窗口。
- 前端 `npm run build` 通过；Rust `cargo fmt --check` 和 `cargo check --release` 通过。
- Windows MSVC Release 构建通过，产物为 `src-tauri/target/release/minitrans.exe`（2026-12-22 03:54 构建）。

### 设置页分栏与选择器样式
- 设置窗口调整为 800 × 600，并重构为 macOS 风格左侧分类导航和右侧滚动内容，分类包括翻译服务、提示词、常规偏好、外观与动效。
- 设置分类切换继续共用同一份表单配置，底部状态和保存操作固定在内容区下方。
- 默认目标语言、译文动效、加载动画选择框统一为 150px 宽度；译文动效预览按钮与下拉框分离，选项文字保持静态中文。

### Translator 卡片与动效节奏调整
- Translator 卡片和 WebView 内容区铺满窗口，译文区负责内部滚动，底部操作栏固定并增加上下内边距，减少底部露白和译文裁切。
- 放慢译文动效：标准档模糊约 570ms、乱码解码约 480ms、光斑揭开约 700ms、字幕上推约 500ms、气泡微弹约 450ms；预览复用同一组动效节奏，低档稍快，高档幅度更明显。
- 前端 `npm run build`、Rust `cargo fmt --check` 和 `cargo check --release` 通过。
- Windows MSVC Release exe 已重新构建，产物为 `src-tauri/target/release/minitrans.exe`（2026-12-22 04:16 构建）。

### 阅读字体与词典状态保留
- 外观与动效设置新增字体选择，包含鸿蒙字体、系统默认、微软雅黑、苹方 / 思源黑体、衬线体和等宽字体；新增 14px、15px、16px、18px、20px 字号选项，默认 16px。
- 字体和字号通过 CSS 变量应用于词典结果区与 Translator 译文区，修改后即时同步到其他 Tauri 窗口；配置字段为旧配置提供默认值，并随设置保存到本机。
- 词典页面在切换左侧设置分类时保持挂载，保留查询内容、查询结果、加载状态、结果标签和滚动位置。
- 前端 TypeScript 检查与 Vite production build、Rust `cargo fmt --check` 和 `cargo check --release` 通过。
- Windows MSVC Release exe 已重新构建，产物为 `src-tauri/target/release/minitrans.exe`（2026-12-22 21:25 构建）。
- 按确认将字体族范围扩展为全应用，覆盖设置界面、工具条、词典页与 Translator 窗口；字号仍只作用于词典结果区和译文区。
- TypeScript 检查、Vite production build 与 Windows Release exe 构建通过；exe 于 2026-12-22 22:02 更新。
- 词典单词卡新增 `shortDef` 简明释义，AI Prompt 限制为 15 字以内的词性与核心义项；解析层也限制长度，兼容 `brief`、旧 `brief_meaning` 字段，并在缺失时从核心释义首段兜底。
- 单词、简明释义和音标改为可换行的基线 Flex 排布，简明释义省略过长文本且不压缩音标；核心释义蓝底区域专用于高考考点与固定搭配，正文聚焦基本义和熟词生义。
- 前端 TypeScript 检查、Vite production build、Rust `cargo fmt --check` 和 `cargo check --release` 通过；Release exe 于 2026-12-22 22:15 更新。

### 启动显示与托盘唤起
- 启动时显示设置主窗口，默认进入词典翻译页；移除启动后仅驻留托盘而无可见窗口的路径。
- 托盘左键释放或左键双击会还原并聚焦设置窗口，再通知前端切换到词典翻译；右键菜单保持原行为。
- 关闭窗口仍按托盘可用性隐藏到托盘，或保留任务栏入口。
- 排查 Windows `build_script_build.exe` 的 `0xc0000142`：在 D 盘项目 `target` 目录启动失败，同一程序放在 C 盘临时目录可启动。将 Cargo target 输出移至 C 盘 Codex 工作区后，Rust release 检查和构建均通过；最终 exe 已复制回 `src-tauri/target/release/minitrans.exe`（2026-12-22 22:49）。
- 前端 TypeScript 检查与 Vite build、Rust `cargo fmt --check`、`cargo check --release` 和 release build 通过。

### 本地词库秒查与 AI 深度讲解
- 新增 ECDICT SQLite 只读查询和导入检测，默认位置为应用本地数据目录下的 `dictionary/ecdict.db`；单词音标按 ECDICT 单字段显示，不标注英音或美音。
- 本地词条优先显示，短释义由词性和 translation 组合，exchange 转成词形，zk/gk 标签映射到初中、高中和高考。
- 新增 AI 自动后台讲解/手动触发设置，讲解走独立 SSE 事件；未命中本地词库则继续现有 AI 词典查询。
- AI 讲解按查询、接口和模型摘要缓存到独立 `minitrans-cache.sqlite`，不写入 ECDICT 文件。
- 前端 TypeScript 检查、Vite production build、Rust 格式检查和 Cargo manifest metadata 检查通过。随后 crates.io 依赖解析成功，`cargo check` 完成（dev profile，2026-12-22）；新增 `rusqlite`（bundled）及其依赖通过编译。
- 从 `D:\MiniTrans` 完成 Windows MSVC Release 构建，并部署至 `src-tauri\target\release\minitrans.exe`（2026-12-22 23:32）；构建输出使用 C 盘 Cargo target 目录，避开此前 D 盘构建脚本启动异常。

## 2026-12-23

### ECDICT 管理与下载
- 本地词库管理集中到「常规偏好」中的 ECDICT 卡片；词典查询页顶部只保留方向、搜索框和搜索按钮。
- 新增 ECDICT ZIP 流式下载、下载百分比与大小显示、取消及临时文件清理；解压后校验 `stardict` 表字段，再原子替换应用数据目录里的词库。
- 保留手动数据库导入入口；词库状态、唯一一处安装路径和 AI 缓存可用性在常规偏好中显示，失败提示引导手动导入。
- 新增 `zip`（deflate）依赖并更新 Cargo.lock。前端 TypeScript 检查、Vite production build、`cargo fmt --check` 和 `cargo check --release --locked` 通过。
- Windows MSVC Release exe 已重建并部署至 `src-tauri\target\release\minitrans.exe`（2026-12-23 00:24）；部署文件与构建产物 SHA-256 一致。
- 修复 ECDICT `pos` 占比字段直接显示的问题；词形按 `p/d/i/3/s/r/t` 标准映射，忽略 `0/1` 和未知项，并按优先顺序过滤重复形式。
- 本地词条没有结构化词组、同义词或词源时隐藏对应标签，三个标签都为空时隐藏整张卡片。Rust Release 单元测试 12 项通过，前端 TypeScript 与 Vite build 通过；Release exe 于 2026-12-23 00:39 重建并部署。
- 词典卡片中的词形变化字号调整为 13px，文字使用更深灰色，英文变形加粗并增加标签间距，行高设为 1.6。前端 TypeScript 与 Vite build 通过；Windows Release exe 于 2026-12-23 00:47 重建并部署。
- AI 深度讲解的 Markdown 三大板块增加标题竖条、分隔线和留白；正文行高、列表间距和英文重点词组样式调整，并高亮最常见义、熟词生义、固定搭配、易错点等行首标签。
- AI 讲解提示词保留原三大板块，要求 4 至 5 个搭配逐条列出、易错点最多 3 条、语境线索 2 至 3 条。纯文本和 Markdown 加粗的行首标签采用统一样式，旧缓存继续使用。TypeScript、Vite build、Rust 12 项 Release 测试通过；最终 Release exe 于 2026-12-23 00:59 重建并部署。
- 设置页左侧导航新增收起/展开按钮，状态保存在 localStorage；收起后词典标题栏和其他设置分类标题提供展开入口，主内容区随之扩宽。
- AI 讲解行首标签匹配支持“基本义”“熟词生义”“词形变化”“固定搭配”“易错点”等冒号形式，并统一粗体与普通文本的胶囊样式。前端 TypeScript、Vite build、`cargo fmt --check` 通过；Release exe 于 2026-12-23 01:17 重建并部署。
- 设置页外观与动效卡片移除重复标题和档位说明，译文预览按钮调整到右对齐下拉框左侧；ECDICT 管理与常规偏好拆分为独立卡片并增加间距，已导入时的更新按钮改为次要样式。
- 翻译服务模型选择器改为两行布局，列表选择铺满可用宽度，输入框与获取按钮另占一行；明确 API 密钥后的分隔线尺寸，避免边缘裁切。
- AI 讲解行首标签扩展支持“词形：”，与“熟词生义：”等使用一致胶囊样式；提示词编辑框默认高度增加至 300px。前端 TypeScript 与 Vite production build 通过，Windows Release exe 已重建。
- 词典查询结果按查询长度及标点识别句子模式，长句原文使用 17px 换行标题，并优先展示响应中的完整译文字段；兼容旧响应时以 summary 作为译文区内容。句子模式隐藏短词义及无效音标占位，结果卡片限制横向溢出，单词模式样式和本地 ECDICT 查询流程保持原样。
- 前端 TypeScript 检查与 Vite production build 通过；Windows Release exe 已重建并部署。
- 词典页查询框改为自动增高的多行输入框，Enter 翻译、Shift+Enter 换行；底部仅保留复制原文、清空和翻译操作。
- 长文本查询改为独立译文卡片，含通用、口语化、专业、友好四种风格标签，并按原文、方向和风格缓存译文；单词和短词组仍使用原有 ECDICT + AI 词典流程。
- 新增独立于 Translator 窗口取消状态的词典长文本翻译命令，保留流式事件和请求取消；方向决定目标语言，互译模式按原文中的中文字符自动选择中英方向。
- 修复长文本句子模式仍显示查词空状态占位的问题；空状态现在仅在无词条、无句子译文、未加载且无错误时出现。输入框聚焦改为单层边框反馈，去掉额外外发光边框。
- AI 深度讲解 Markdown 渲染前会将内嵌的行首标签拆成独立段落，并把“固定搭配 / 易错点”标签设为独立块，使对应列表从下一行开始显示。
- 词典长文本译文接入全局动效强度、译文出现样式和加载动画设置；流式追加仅标记新文本，缓存风格切换重新播放所选动效，快速切换时取消旧请求并隔离旧分块。
- 常规偏好新增“词典讲解模式”并默认高中，支持普通、小学、初中、高中和大学模式；模式保存到配置，词典标题与副标题同步更新。
- AI 词典讲解缓存新增共享基础层和模式专属层 SQLite 表。基础层按单词、方向和 base 复用，模式层按单词、方向和难度隔离；基础层命中时只请求缺失的模式内容，两层命中则直接合并展示。
- 兼容旧版 ai_explanations 缓存，旧记录仅作为高中模式回退；“重新讲解”会刷新当前模式层。未保存的难度设置不会提前影响词典页标题或缓存查询。
- 单词词典查询、AI 深度讲解和长文本翻译提示会读取难度模式，长文本与 AI 讲解缓存键加入模式隔离，旧配置缺失字段时自动回退到高中。
- 翻译服务模型输入行调整为输入框占满剩余宽度，“获取”按钮按文字自适应并保持不收缩。前端 TypeScript、Vite build、Rust 格式检查和 Release 检查通过。
- 前端 TypeScript 检查与 Vite production build 通过；Windows Release exe 已重新构建并部署。

### 窗口首次居中与划词工具条可靠性
- 设置窗口改为启动时隐藏，在首次呈现时由统一的一次性居中逻辑居中；托盘重复唤起保留用户拖动后的位置。Translator 的显式主窗口打开也只在会话中首次居中，选区触发仍贴近鼠标。
- 划词过滤改用低级鼠标事件时捕获的目标顶层 HWND，不再根据窗口当前可见状态和处理时坐标误判；移除排队后 250ms 的静默丢弃条件，鼠标事件队列增大并记录丢失计数。
- 每次显示工具条都重新设置置顶，并记录位置、夹取、置顶和显示失败；模拟复制检查 SendInput 完整性，异常时释放按键并恢复剪贴板。Rust Release 测试 12 项通过，`cargo fmt --check` 通过；exe 于 2026-12-23 01:36 重建部署。

### 词典讲解模式隔离与分层缓存强化
- 共享基础层提示词收紧为中性事实信息，只允许核心词义、词形变化和基础搭配，明确禁止高考、熟词生义、语境判断及其它模式专属术语进入基础层。
- 为普通、小学、初中、高中、大学分别定义独立的模式板块和输出约束。非高中模式禁止套用高考、完形等高中模板，模式层命中后直接复用，不重复生成相同内容。
- 分层缓存键升级为 v2，继续按 `word|direction|base` 与 `word|direction|mode` 逻辑隔离，并保留 API 地址和模型维度，避免旧混合缓存误命中。
- 词典页加载文案、标题副标题和核心高亮文案按已保存模式动态显示；设置页切换分类时，未保存的难度草稿自动归位到已保存配置。
- 前端 TypeScript 检查、Vite production build、Rust `cargo check --release --locked` 和 Windows Release 构建通过。新 exe 于 2026-12-23 04:12:16 部署。

### 词典页面空间与模式文案修复
- 本地词条简明释义取消单行省略和隐藏，长释义允许自然换行，同时压缩设置侧栏、词典标题区和查询卡片的空间占用，将更多空间留给词条与 AI 讲解滚动区域。
- 所有 AI 加载文案按已保存的普通、小学、初中、高中和大学模式动态显示，移除非高中模式下可能出现的高考硬编码文案。
- 共享基础层和五种模式层的提示词统一要求英文短语、固定搭配和例句附带中文翻译，并使用逐条无序列表，禁止纯英文、分号拼接和长段落堆叠。
- 设置侧边栏每次切换分类时立即用已保存配置重置未保存草稿，词典页面标题、加载文案和缓存查询继续只读取已保存模式。
- 前端 TypeScript、Vite production build、`cargo check --release --locked` 和 Windows Release 构建通过。最终 exe 于 2026-12-23 04:44:43 部署。
- 复核发现词典搜索卡后置规则覆盖了前一轮紧凑尺寸，导致视觉变化偏小。追加最终优先级布局规则，将搜索卡、方向框、单词输入高度和操作行进一步压缩；重新完成前端 build 与 Release exe 部署（2026-12-23 05:03:55）。
- 按界面反馈将设置左侧导航展开宽度从 176px 收窄到 148px；窄窗口下调整为 136px 和 128px，并压缩品牌行及导航项内边距。前端检查、Vite production build 和 Release 构建通过，exe 于 2026-12-23 05:14:16 更新。
- AI 讲解分层缓存升级到 v3，读取旧 legacy 缓存时过滤高中模板、内部标记和纯英文分号拼接内容；分层拆分、缓存写入、返回组合和前端展示均清理 `[[...]]` 内部标记。
- 行首标签解析改为最长标签优先，并只处理行首、列表项或空白边界；合并被拆开的“高频基础搭配”，避免从括号内的“语境判断”截断。
- ECDICT 和 AI 简明释义移除 15 字截断，完整显示；模式讲解 Prompt 强调列表项逐条中英对应，并要求解释性句子及词形/易错点使用自然中文括号说明。
- 新增缓存标记/旧记录过滤测试；ECDICT 简明释义保留所有非空释义行并完整换行显示。Rust 14 项测试、格式检查、TypeScript 检查、Vite production build 和 Release 构建通过；exe 于 2026-12-23 05:47:42 部署。

## 2026-12-24

### 词典标题与紧凑输入条细节
- 置顶按钮移入「高中英语词典」标题行，并靠右对齐；结果态紧凑输入条保持在标题行下方，避免与图钉重叠。
- 统一紧凑输入框的内边距和行高，移除基于 `scrollHeight` 的单行样式切换，并关闭输入框高度动画，修复单词垂直对齐变化及删字时跳动的问题。
- 根据复测截图进一步将结果态输入框设为 36px 行高、上下无内边距，使文字视觉中心与翻译方向和操作按钮的中心线对齐。
- 空状态首次挂载时立即应用欢迎区和输入框的测量位置，关闭首次布局的下移动画；后续清空查询仍保留平滑回中效果。
- 清空查询后欢迎区改为固定在测量后的中心位置并仅淡入，移除由隐藏态位移及延迟产生的下滑；输入框回中动效保留。
- 结果态翻译方向选择框宽度收窄至 116px，高度继续保持 30px。
- 保留图一的主界面布局，撤回单词输入时自动切换到图二紧凑双行样式；句子模式继续使用可按文本行数自动收缩的多行编辑区。
- 设置侧栏展开宽度调整为 168px（窄窗口为 156px），收窄侧栏并保留完整品牌文字与导航标签。
- 调整侧栏标题行字号、图标和折叠按钮尺寸，避免折叠按钮越过侧栏边界。
- 句子输入框及其外层网格按实际换行数自动增高和收缩，删除内容后卡片随文本行数收窄。
- TypeScript 检查、Vite production build 和 Windows Rust Release 构建通过；更新 `src-tauri/target/release/minitrans.exe`。

### 查询分流与结果区修复
- 增加无标点中文短句的句法识别。带主谓/否定等结构的中文句子直接进入纯翻译流程，中文单词与四字成语继续走词典查询。
- 结果区按紧凑输入条高度保留 16px 间距，并给滚动内容增加顶部内边距；每次新查询先将结果滚动位置重置到顶部，保证首张词头卡圆角和顶边框完整可见。
- 移除侧栏导航滑动背景层，改为当前导航项自身显示底色，避免动画层残影；清理侧栏导航溢出区域。
- TypeScript 检查、Vite production build 和 Windows Rust Release 构建通过；更新 `src-tauri/target/release/minitrans.exe`。

### 设置窗口滚动与底栏布局
- 为非词典设置页补齐受视口约束的 Flex 高度链，让右侧内容区独立纵向滚动并显示细滚动条。
- 设置保存底栏保持正常流中的固定高度行，滚动内容底部增加留白，避免「本地词库 (ECDICT)」等卡片末尾被遮住。
- 词典页原有空状态与结果区滚动规则保持不变。
- TypeScript 检查与 Vite production build 通过；Windows Release exe 使用 C 盘 Cargo target 构建并部署到 `src-tauri/target/release/minitrans.exe`（2026-12-24 13:18）。

## 已知限制

- Windows 全局划词仍依赖目标应用接受模拟 Ctrl+C；剪贴板恢复仅保留文本，不保留其他剪贴板格式。
- 普通权限下，WebView2 目录回退已验证；托盘 `TrayIcon` 创建仍观察到 Windows `os error 5`。当前程序会显示设置窗口并重试，因此窗口可用性与托盘可见性应分别判断。
- 模型发现按服务的标准模型列表端点实现；自定义网关若未实现对应模型列表 API，仍需手动填写模型名称。
- 四类 API 适配通过本地解析/配置测试；尚未使用真实服务密钥逐一验证网络端到端响应。



### 全局划词三级漏斗
- 增加鼠标位移、客户区命中、I 型光标和注入事件过滤，降低 Windows Terminal 标题栏及截图框选误触发。
- 增加 UI Automation 文本选择主通道，成功读取时不触碰剪贴板。
- Ctrl+C 兜底改为序列号校验和 150ms 轮询，禁止预清空剪贴板，并阻止终端与截图工具进程兜底。
- Windows Rust `cargo check --release --locked --offline --target x86_64-pc-windows-msvc` 和 Release 构建通过；exe 已部署到 `src-tauri/target/release/minitrans.exe`。

### 中文输入全局中译英路由
- 所有学习档位中，只要输入含中文字符，即统一绕过 ECDICT 与英文词典查询，进入中译英翻译卡片；中文短词、短语不再显示音标、词性或词形变化。
- 中译英系统提示词优先保证第一行是英文译文，并按难度控制是否追加至多一句中文学习提示；英文单词仍保留现有词典卡，英文句子沿用句子翻译路径。
- TypeScript 检查与 Vite production build 通过；Windows Rust Release 测试（23 项）、`cargo check` 与 exe 构建均通过；新 exe 已部署到 `src-tauri/target/release/minitrans.exe`。

### 中文短词与短语双卡片展示
- 中文单词或短语（未被现有句子规则识别）改用英文核心词卡加 AI 深度讲解卡，核心卡按词条或短语区分音标和词形展示。
- 为中文词条增加单独的核心译文 JSON 提示词和三段式讲解提示词，并按普通、小学、初中、高中、大学档位调整讲解深度。
- 中文句子继续沿用原纯翻译卡片，英文查询继续使用原词典流程。
- Vite production build、Rust Release `cargo check`、`cargo test`（24 项）与 `cargo build` 均通过；exe 已部署到 `src-tauri/target/release/minitrans.exe`。

### 设置侧边栏默认收起
- 侧边栏状态改用 `sidebarExpanded` 表示，首次打开默认 `false`，收起状态下现有展开按钮仍可打开导航。
- 更新本地状态键版本，使已有展开记录不会覆盖新的默认收起状态；用户之后的切换仍会保存。
- 收起样式继续将侧栏宽度设为 0，右侧工作区通过 Flex 填满窗口。
- Vite TypeScript 检查与 production build 通过。

### 默认收起侧边栏部署更新
- 重新构建并部署 Windows Release exe，确保桌面程序包含设置页侧边栏默认收起逻辑。
- `npm run build` 与 Windows Release `cargo build` 通过；构建与部署 exe 的 SHA-256 一致。

### 最终布局与日志收尾检查
- 中文词卡来源标签采用弹性占位并留出音标间距，长文本可换行；未改变英文词卡和句子卡排版。
- 清理划词正常点击、UIA 成功和工具条显示路径的高频日志，保留启动、拦截与错误诊断信息。
- 敏感信息扫描未发现疑似凭证；`git diff --check`、Vite production build、Windows Rust Release `cargo check` 和 `cargo build` 均通过。
- Release exe 已部署，构建产物与部署文件 SHA-256 一致。

### 英文句子按需表达纠错
- 英文句子翻译请求并行发起独立纠错检测，中文输入和单词输入不会触发；原译文与风格标签页流程不变。
- 仅在模型确认存在明显错误时显示纠错卡，包含原句问题片段、建议句复制按钮和简短中文说明；无错误或检测失败时不显示占位。
- 增加可取消的纠错请求和 `I like cat`、`He go to school yesterday.`、`I like cats.` 的解析/显示条件用例测试。
- Vite TypeScript 检查与 production build、Rust Release `cargo test`（25 项）、`cargo check` 和 `cargo build` 均通过；exe 已部署到 `src-tauri/target/release/minitrans.exe`。

### 表达纠错卡片留白
- 为英文翻译结果下方的「表达纠错」卡片增加 12px 顶部间距，与译文卡片拉开视觉距离。
- `npm run build` 与 Windows Release 构建通过；新 exe 已部署到 `src-tauri/target/release/minitrans.exe`。

### 句子阶段三快捷工具
- 为句子翻译结果卡按需添加「语法拆解」与「写作升级」入口，默认翻译不请求这两项服务。
- 后端新增 `run_sentence_tool` 与 `cancel_sentence_tool` 命令，按功能类型和难度档位使用本地 SQLite 讲解缓存。
- 语法拆解返回句子主干、修饰成分及直译/意译，写作升级返回两个可复制版本和中文说明。
- 输入变化、清空和重新查询会取消未完成请求并关闭旧面板。
- Vite TypeScript 检查与 production build、Rust Release `cargo test`（26 项）、`cargo check` 和 `cargo build` 均通过；exe 已部署到 `src-tauri/target/release/minitrans.exe`。

### 朗读引擎与划词工具条操作
- 常规偏好新增系统离线语音（默认）和 OpenAI 兼容 TTS API 配置；TTS 密钥保存在本机配置，由 Rust 后端代理请求。
- TTS 音频按文本、模型、音色和规范化接口地址计算 SHA-256 并缓存到应用缓存目录；API 缺失或失败时前端回退系统语音。
- 统一朗读按钮用于主窗口译文、词典词头、句子译文、纠错建议和 TTS 试听，切换朗读时停止已有 API 音频与系统语音。
- 划词悬浮窗增加复制当前选中文本及展开主窗口操作，展开继续调用现有主窗口翻译流程。
- Vite TypeScript 检查与 production build、Rust Release `cargo test`（27 项）、`cargo check` 和 `cargo build` 均通过；exe 已部署至 `src-tauri/target/release/minitrans.exe`。

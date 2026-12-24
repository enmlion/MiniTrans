# MiniTrans

Windows 桌面端划词翻译与本地词典工具，基于 **Tauri v2 + Rust + React / TypeScript** 构建。

## 核心功能

- **全局划词与悬浮工具条**：基于 Windows 低级鼠标钩子捕获选区，弹出贴近鼠标的轻量工具条，支持多显示器 DPI 边界夹取。
- **本地词典秒查 + AI 深度讲解**：集成 ECDICT SQLite（只读查询 + 应用内流式下载导入），搭配分层缓存（`minitrans-cache.sqlite`）隔离共享基础层与难度模式层（普通 / 小学 / 初中 / 高中 / 大学）。
- **多 API 协议流式适配**：支持 OpenAI Chat、OpenAI Responses、Claude Messages、Gemini API，支持获取模型列表与流式 SSE 译文输出。
- **长短文本分流**：单词与短语走词典模式，整句与长段落走纯翻译模式，并支持自动中英互译。
- **外观与动效定制**：支持全局动效强度、多种加载动画与译文出现样式、全应用字体与结果区字号调整。

## 技术栈

- **桌面端 / 后端**：Tauri v2、Rust、`rusqlite`、`zip`
- **前端**：React、TypeScript、Vite、Tailwind CSS

## 软件截图

### 主界面

<img width="800" height="600" alt="image" src="https://github.com/user-attachments/assets/d8eb5377-a72e-4ce6-ac41-497e36821b43" />


### 翻译服务
<img width="800" height="675" alt="image" src="https://github.com/user-attachments/assets/ef02deb8-5ec7-41ee-b9b7-e26f268b4843" />



### 提示词

<img width="800" height="600" alt="image" src="https://github.com/user-attachments/assets/31346499-d373-4aca-a839-701b23c2d838" />


### 常规偏好

<img width="800" height="1361" alt="image" src="https://github.com/user-attachments/assets/21dd1fbf-7d3a-4474-b472-1934185ae4b2" />


### 外观与动效

<img width="800" height="600" alt="image" src="https://github.com/user-attachments/assets/2392f9c8-b738-46ee-bf59-daf25fe83152" />

## 开发与构建

```bash
npm install
npm run build
```

详细的模块结构、前后端接口、划词与翻译流程、缓存和 Windows 构建说明见 [技术文档](docs/TECHNICAL.md)。

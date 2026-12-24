# MiniTrans 源码目录

以下目录树列出项目源码和关键配置文件。依赖、构建输出、数据库和运行缓存不在此清单中。

当前共 **47 个文件**，其中项目根目录 13 个、`src/` 17 个、`src-tauri/` 17 个。

```text
MiniTrans/
├── .gitignore
├── CHANGELOG.md
├── components.json
├── index.html
├── package-lock.json
├── package.json
├── pnpm-workspace.yaml
├── postcss.config.js
├── README.md
├── SOURCE_TREE.md
├── tailwind.config.js
├── tsconfig.json
├── vite.config.ts
├── src/
│   ├── App.tsx
│   ├── main.tsx
│   ├── styles.css
│   ├── types.ts
│   ├── components/
│   │   ├── AnimatedMarkdown.tsx
│   │   ├── DictionaryTranslation.tsx
│   │   ├── ReadAloudButton.tsx
│   │   ├── TranslationLoading.tsx
│   │   └── ui/
│   │       ├── button.tsx
│   │       ├── card.tsx
│   │       ├── input.tsx
│   │       ├── select.tsx
│   │       ├── separator.tsx
│   │       └── switch.tsx
│   ├── lib/
│   │   └── utils.ts
│   └── views/
│       ├── SettingsView.tsx
│       └── ToolbarView.tsx
└── src-tauri/
    ├── Cargo.lock
    ├── Cargo.toml
    ├── build.rs
    ├── tauri.conf.json
    ├── capabilities/
    │   └── default.json
    ├── gen/
    │   └── schemas/
    │       ├── acl-manifests.json
    │       ├── capabilities.json
    │       ├── desktop-schema.json
    │       └── windows-schema.json
    ├── icons/
    │   └── icon.ico
    └── src/
        ├── config.rs
        ├── dictionary.rs
        ├── lib.rs
        ├── main.rs
        ├── selection.rs
        ├── translator.rs
        └── tray.rs
```

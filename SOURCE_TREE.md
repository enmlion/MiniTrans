# MiniTrans 源码目录

以下目录树列出项目源码、文档、配置和图标资源。依赖、构建输出、数据库和运行缓存不在此清单中。

清单共 **104 个文件**，其中项目根目录 14 个、`docs/` 1 个、`src/` 17 个、`src-tauri/` 72 个。

```text
MiniTrans/
├── .gitignore
├── AGENTS.md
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
├── docs/
│   └── TECHNICAL.md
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
    ├── build.rs
    ├── Cargo.lock
    ├── Cargo.toml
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
    │   ├── 128x128.png
    │   ├── 128x128@2x.png
    │   ├── 32x32.png
    │   ├── 64x64.png
    │   ├── icon.icns
    │   ├── icon.ico
    │   ├── icon.png
    │   ├── Square107x107Logo.png
    │   ├── Square142x142Logo.png
    │   ├── Square150x150Logo.png
    │   ├── Square284x284Logo.png
    │   ├── Square30x30Logo.png
    │   ├── Square310x310Logo.png
    │   ├── Square44x44Logo.png
    │   ├── Square71x71Logo.png
    │   ├── Square89x89Logo.png
    │   ├── StoreLogo.png
    │   ├── tray-icon-16.png
    │   ├── tray-icon.png
    │   ├── android/
    │   │   ├── mipmap-anydpi-v26/
    │   │   │   └── ic_launcher.xml
    │   │   ├── mipmap-hdpi/
    │   │   │   ├── ic_launcher_foreground.png
    │   │   │   ├── ic_launcher_round.png
    │   │   │   └── ic_launcher.png
    │   │   ├── mipmap-mdpi/
    │   │   │   ├── ic_launcher_foreground.png
    │   │   │   ├── ic_launcher_round.png
    │   │   │   └── ic_launcher.png
    │   │   ├── mipmap-xhdpi/
    │   │   │   ├── ic_launcher_foreground.png
    │   │   │   ├── ic_launcher_round.png
    │   │   │   └── ic_launcher.png
    │   │   ├── mipmap-xxhdpi/
    │   │   │   ├── ic_launcher_foreground.png
    │   │   │   ├── ic_launcher_round.png
    │   │   │   └── ic_launcher.png
    │   │   ├── mipmap-xxxhdpi/
    │   │   │   ├── ic_launcher_foreground.png
    │   │   │   ├── ic_launcher_round.png
    │   │   │   └── ic_launcher.png
    │   │   └── values/
    │   │       └── ic_launcher_background.xml
    │   └── ios/
    │       ├── AppIcon-20x20@1x.png
    │       ├── AppIcon-20x20@2x-1.png
    │       ├── AppIcon-20x20@2x.png
    │       ├── AppIcon-20x20@3x.png
    │       ├── AppIcon-29x29@1x.png
    │       ├── AppIcon-29x29@2x-1.png
    │       ├── AppIcon-29x29@2x.png
    │       ├── AppIcon-29x29@3x.png
    │       ├── AppIcon-40x40@1x.png
    │       ├── AppIcon-40x40@2x-1.png
    │       ├── AppIcon-40x40@2x.png
    │       ├── AppIcon-40x40@3x.png
    │       ├── AppIcon-512@2x.png
    │       ├── AppIcon-60x60@2x.png
    │       ├── AppIcon-60x60@3x.png
    │       ├── AppIcon-76x76@1x.png
    │       ├── AppIcon-76x76@2x.png
    │       └── AppIcon-83.5x83.5@2x.png
    └── src/
        ├── cache_storage.rs
        ├── config.rs
        ├── dictionary.rs
        ├── lib.rs
        ├── main.rs
        ├── secrets.rs
        ├── selection.rs
        ├── translator.rs
        └── tray.rs
```

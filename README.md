<div align="center">
  <img src="ui/assets/music-icon.png" alt="AeroMusic Logo" width="96" height="96" />
  <h1>AeroMusic</h1>
  <p><strong>轻量化液态玻璃拟态跨平台酷狗概念版音乐播放器（Rust + Tauri 2.0）</strong></p>
  <p>无 Electron / Node.js 运行时边车 · 纯 Rust 协议核心 · 支持 Windows (x64) 与 Android (ARM64)</p>
</div>

---

## ✨ 核心特性

### 1. 纯 Rust 酷狗概念版协议核心（`kugou-core`）
- **零 Node.js 边车**：完整使用 Rust (`reqwest` + `aes` + `rsa` + `md5` + `flate2`) 实现酷狗概念版（`platform=lite`, `appid=3116`）加密、签名与接口协议。
- **多方式登录 & 30 天本地免登**：
  - **扫码登录**：本地零依赖 SVG 二维码渲染，手机酷狗 / 酷狗概念版扫码即登。
  - **手机号验证码登录**：支持多账号选择与设备指纹自动注册（`/risk/v3/r_register_dev`）。
  - **跨端「口令同步」 & 二维码远程授权**：已登录的 Windows 端可一键导出 `AERO1:...` 同步口令或直接授权手机端二维码，方便微信扫码主号在 Android 端无缝登录。
  - 本地凭证自动保留 30 天并每 5 天自动续期（`/v5/login_by_token`）。
- **概念版每日 VIP 领取**：支持只读状态查询与每日自动/手动领取（`receive_vip_listen_song` → `upgrade_vip_reward`）。
- **音质自动降级播放链**：支持 `蝰蛇超清 / 蝰蛇全景声 / Hi-Res / FLAC / 320k / 128k` 逐级降级，主节点异常时自动切换备用音频节点。
- **完整云端曲库、歌手主页与深度歌单管理**：
  - **歌单深度管理**：自建歌单创建 / 重命名 / 编辑简介与标签 / 歌单内歌曲自定义排序（原生 `cloudlist.service.kugou.com` AES+RSA 加密通道）/ 外部平台链接导入并轮询进度 / 歌单内即时搜索筛选 / 90 项动态分类标签筛选 / 相似歌单推荐。
  - **歌手详情主页 & 关注新歌**：点击任意歌手名直达歌手主页（热门单曲 / 最新单曲 / 专辑 / 一键关注取关），并在「探索发现 → 关注新歌」浏览已关注歌手头像条与新歌动态。
  - **评论互动 & 歌曲弹幕**：三合一互动面板（热门评论 / 最新评论 / 歌曲弹幕），支持展开楼层回复、回复评论、删除自己的评论/回复，以及沉浸舞台 4 轨道实时歌曲弹幕与快捷发弹幕。
  - **每日推荐 & 探索发现**：多阶段无限下滑续载（日推更多 → 风格推荐 → 双路私人 FM → 新歌速递）、排行榜、新歌速递、热搜词条、云端播放历史、相关版本（Live / 翻唱 / 环绕）与官方副歌高潮定位。

### 2. 液态玻璃拟态 UI、双端桌面歌词与沉浸交互
- **主界面 & Windows 系统托盘**：
  - Windows 无边框 22px 透明大圆角毛玻璃窗口（最大化自动贴边），浅色液态玻璃 / 暮光暗色玻璃双主题无缝切换，毛玻璃侧栏滑动药丸、Hero 每日推荐 + 红心 Radio 3D 倾斜反光卡片、单击歌名直接播放、Folia 风格倒计时环状态气泡与玻璃确认弹窗。
  - **关闭最小化到系统托盘**：点击关闭按钮可选择「最小化到托盘 / 直接退出」并支持记住选择（设置中随时修改）；系统托盘支持一键恢复主窗口、切歌、播放暂停、开关桌面歌词与解锁穿透。
- **Windows / Android 双端桌面歌词**：
  - **Windows 桌面歌词**：参考 `folia-major` 柔光透明悬浮字幕风格，支持 60fps KRC 逐字扫光、次行轻虚化预告、悬停浮出毛玻璃工具条、整窗拖动、单双行切换、字号/4 套扫光配色切换及鼠标穿透锁定（后台缩到托盘仍持续推进）。
  - **Android 原生系统悬浮歌词**：基于 `SYSTEM_ALERT_WINDOW` 悬浮于系统桌面与其他 App 之上，支持逐字高亮、单双行切换、上下拖动定位记忆、轻触唤出微型控制栏与触摸穿透锁定。
- **暗场电影级沉浸歌词舞台**：
  - **60fps 逐字 KRC 卡拉 OK 扫光同步**（支持点击任意歌词行跳转）与可开关的**实时歌曲弹幕浮层**。
  - 动态星尘粒子 Canvas 背景、右键/按钮唤起 **3D 歌单架**、独立固定底部的控制浮坞。
  - 手机端极简顶栏（右上角仅保留单一 `⋯` 按钮，桌面歌词/弹幕/热评/3D 歌单架等统一收纳其中），支持 **左滑 / 右滑 / 下滑** 跟手返回，以及播放条左右滑切歌、上滑开舞台。
- **交互式音浪波形滑块 & 液态音浪音量滑块**：
  - 每首歌按音频 Hash 生成独特的动态波形进度滑块（双层 `clip-path` 合成裁剪），播放时带柔和呼吸律动。
  - 结合酷狗 `song_climax` 接口在音浪轨道上以**金色高亮带与起点亮针**标注官方副歌高潮段，拖动/悬停实时显示毛玻璃时间气泡（经过高潮段提示 `高潮`）。
  - 桌面端 12 柱递增式液态音浪音量滑块，支持点击、拖拽与鼠标滚轮微调。
- **手机端专属优化**：
  - 底部悬浮液态玻璃 **「伸缩标签」导航栏**，以及全底部弹窗/队列抽屉 **原生跟手下滑关闭**。
  - 播放条底缘微光进度线 + 最右端 **`⋯` 悬浮操作按钮**：一键呼出当前歌曲操作面板（一键加入我喜欢、收藏歌单、跳到高潮、相关版本、查看专辑、歌曲热评、搜该歌手、播放队列、循环模式、倍速播放 `0.75x–1.5x`、定时关闭、复制分享）。
  - Android 原生 **MediaSession 通知栏 / 锁屏媒体控制**（封面、上一首 / 播放暂停 / 下一首）、物理返回键智能退后台继续播放，以及 **可配置的自动缓存上限清理**（50M / 100M / 200M，清理时保留登录态）。

---

## 📦 下载安装

请直接前往本仓库 **[Releases](https://github.com/HuahuoVO/AeroMusic/releases)** 下载预编译成品：

| 平台 | 文件 | 说明 |
| :--- | :--- | :--- |
| **Windows (x64)** | `AeroMusic-v0.3.0-windows-x64.exe` | 独立单文件绿色便携版（已静态内嵌 `WebView2Loader.dll`），双击即用 |
| **Android (ARM64)** | `AeroMusic-v0.3.0-android-arm64.apk` | 已签名 APK（支持 Android 7.0 / API 24 及以上 ARM64 设备） |

> **跨端登录提示（微信扫码主号）**：在 Windows 端扫码登录后，点击左上角头像打开 **个人中心 → 跨端同步口令 → 复制口令**，在 Android 端登录页切换到 **「口令同步」** 粘贴即可一键登录同一主号。

---

## 🏗️ 项目架构

```text
AeroMusic/
├── Cargo.toml                         # Cargo Workspace
├── crates/kugou-core/                 # 纯 Rust 酷狗概念版协议核心库（零 UI 依赖）
│   ├── src/
│   │   ├── config.rs                  # 概念版常量 (appid=3116, clientver=11440)、密钥与 RSA 公钥
│   │   ├── crypto.rs                  # MD5 / AES-128/256-CBC / Raw & PKCS1 RSA / KRC 歌词解码
│   │   ├── sign.rs                    # Android / Web / Register / PlayKey 签名算法
│   │   ├── client.rs                  # reqwest 底层封装、指纹注入、错误码识别、图床 HTTPS 规范化
│   │   ├── auth.rs                    # 设备注册、扫码登录、跨端授权、短信登录、Token 续期、口令同步
│   │   ├── vip.rs                     # 概念版 VIP 状态查询与每日领取/升级
│   │   ├── song.rs                    # 搜索、privilege/lite、/v5/url 音质降级链、KRC/LRC 逐字解析
│   │   ├── playlist.rs                # 用户歌单 CRUD、云歌单加密更新/排序、外部导入、标签分类与相似歌单
│   │   ├── artist.rs                  # 歌手搜索/详情/单曲/专辑、关注/取关与关注歌手新歌动态
│   │   ├── comment.rs                 # 热门/最新歌曲评论、楼层回复、发表/删评与歌曲弹幕池
│   │   └── discover.rs                # 日推/日推更多/风格推荐、私人 FM、榜单、新歌、高潮、相关版本
│   └── tests/live_smoke.rs            # 加密对拍测试与实盘接口冒烟测试
├── src-tauri/                         # Tauri 2.0 跨平台宿主（Windows + Android）
│   ├── src/                           # Tauri Commands、Windows 系统托盘、桌面歌词窗与持久化状态
│   └── gen/android/app/src/main/      # Android 原生 MainActivity、MusicMediaService 与 DesktopLyricOverlay（系统悬浮歌词）
├── ui/                                # 零构建依赖原生 ES Module + 液态玻璃拟态前端
│   ├── index.html & desktop-lyric.html # 主界面与 folia-major 风格透明桌面歌词窗
│   ├── styles/                        # tokens.css / glass.css / stage.css
│   └── src/                           # main.js / api.js / icons.js / qrcode.js / stage.js
└── scripts/                           # 本地便携工具链与构建脚本
```

---

## 🛠️ 从源码构建

### 环境要求
- **Rust**（稳定版，Windows 需 `x86_64-pc-windows-gnu` 或 `msvc`，Android 需 `aarch64-linux-android`）
- **Tauri CLI v2**（`@tauri-apps/cli` 或 `cargo-tauri`）
- **构建 Android 额外需要**：OpenJDK 17、Android SDK（Build-Tools 35）、Android NDK 27

### 运行测试
```bash
# 运行本地加密对拍与工具单元测试（离线可用）
cargo test -p kugou-core crypto_roundtrip_and_rsa_parse
```

### 编译 Windows
```bash
tauri build --no-bundle
# 成品路径：target/release/aero-music.exe
```

### 编译 Android ARM64 APK
```bash
tauri android build --apk --target aarch64
# 使用 Android Build-Tools 的 zipalign 与 apksigner 签名即可安装
```

### 零依赖浏览器 UI 预览
无需编译 Rust，直接对 `ui/` 目录起任意静态 HTTP 服务即可预览完整玻璃拟态 UI 与交互（预览模式自带 Mock 数据）。

---

## 🙏 致谢与灵感参考

- **界面与动效灵感**：
  - [KugouMusic.NET](https://github.com/Linsxyx/KugouMusic.NET) — 浅色/深色液态玻璃拟态与桌面播放栏布局
  - [Mineradio-paused](https://github.com/XxHuberrr/Mineradio-paused) — 暗场电影级沉浸歌词舞台与 3D 歌单架
  - [folia-major](https://github.com/chthollyphile/folia-major) — 3D 倾斜反光卡片、倒计时环状态气泡与副歌进度标记交互
- **协议与接口参考**：
  - [MakcRe/KuGouMusicApi](https://github.com/MakcRe/KuGouMusicApi)
  - [MoeKoeMusic](https://github.com/MoeKoeMusic/MoeKoeMusic)

---

## ⚠️ 免责声明

本项目仅供学习 Rust、Tauri 2.0 跨平台开发及音频界面交互设计交流使用，不提供任何音频文件托管或破解服务，所有音乐版权归酷狗音乐及相关版权方所有。请支持正版音乐，勿将本项目用于任何商业或侵权用途。

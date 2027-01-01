# TimeTrace

**纯本地、零云端、极低后台内存占用的 Windows 电脑使用时间记录工具（附局域网直连 Android 伴侣端）。**

TimeTrace 基于 [Tauri v2](https://v2.tauri.app/) 与 Rust 构建，仅采集应用级活跃时长，不记录窗口标题、不抓取浏览器网址、不上传任何数据至云端。关闭主窗口时自动销毁 WebView，仅保留轻量 Rust 核心常驻系统托盘；可选配合 Android 伴侣端在局域网内直连汇总手机使用时长与听歌记录。

---

## 核心特性

- **纯本地与隐私优先**：
  - 数据全部保存在本地 SQLite（WAL 模式，读写连接分离），零云端、零外网遥测；仅记录应用级维度，不采集窗口标题与网页 URL。
  - 多设备同步严格限定局域网私网或回环地址，使用密码学安全随机 Bearer Token（`BCryptGenRandom`）鉴权，手机端使用 `AndroidKeyStore` 加密存储配对密钥。
- **极低后台开销**：事件驱动（`SetWinEventHook`）配合 1 秒轻量心跳；关闭窗口即销毁 WebView 释放内存，点击托盘图标秒开界面。
- **精准活跃判定**：
  - 支持 UWP / Packaged 应用穿透识别（自动穿透 `ApplicationFrameHost.exe`）并自动提取应用名称与图标。
  - 自定义无操作（挂机）超时阈值（1–60 分钟，默认 5 分钟），触发时自动回滚至最后一次活跃时间。
  - **前台音频保活（WASAPI）**与**游戏手柄保活（XInput）**：看视频、听音乐或用手柄玩游戏时不会被误判为挂机；支持多屏手柄与隐藏前台场景下的全屏应用纠偏。
  - 锁屏、息屏、睡眠或休眠时立即切段停止计时。
  - 跨日记录按本地自然日 `00:00–24:00` 精准截断统计。
- **多维度统计、时间轴与补录编辑**：
  - **使用概览**：支持日 / 周 / 月 / 自定义区间切换，多设备筛选与叠加时长明细（「全部设备」模式下按同名合并分类），ECharts 环形图与右侧排行榜联动。
  - **24 小时时间轴**：支持 PC + Android 单/双轨展示、缩放、平移、框选统计局部区间，并可快速发起改归属或区间清理，支持单条记录编辑、删除与备注。
  - **手动补录与自定义项目**：支持「仅填充空白」与「覆盖已有记录」两种冲突处理模式，支持选择本地 `.exe` 自动提取图标与名称。
  - **双端分类隔离（PC 单一真源）**：分类按 `windows` / `android` 平台独立管理，手机端同步时单向只读镜像；支持批量归类、自定义别名与排除指定应用不计入统计。
- **轻量沙箱插件系统与官方内置插件**：
  - 插件运行于 `<iframe sandbox="allow-scripts">` 隔离沙箱（不授予 `allow-same-origin`），基于 `DOMParser` 与每次加载随机 `nonce` 构造严格 CSP；按权限白名单门控（如 `media:read`、`media:write`、可选 `network`），支持免编译热刷新与独立 JSON 存储。
  - 内置 **游戏时间统计（`game-stats`）**：统计游戏总时长、占比、24 小时游玩分布、自定义本地标签与单游戏下钻详情。
  - 内置 **音乐时间统计（`music-stats`）**：按需启用后台音频时长记录，结合 Windows SMTC 与已配对手机实时推送展示「正在播放」、专辑封面墙、热门歌曲/歌手与伴随前台活动分析；支持单次曲目自动清理与跨设备封面哈希去重。
- **多设备局域网同步与 Android 伴侣端**：
  - 独立 Jetpack Compose 伴侣应用（`android/`，`minSdk 29 / targetSdk 35`），基于 `UsageStatsManager` 重建使用时长，通过 `NotificationListenerService` 采集白名单播放器听歌记录与封面，并提供 MIUI 保活体检向导。
  - 支持 UDP `47833` 局域网自动发现、离线二维码扫码配对、封面哈希预检秒传、实时正在播放推送，以及 `.ttsync` 离线同步包导出/导入兜底。
- **完善的数据管理与自动备份**：
  - 支持自由暂停记录（含 30 分钟 / 1 小时定时自动恢复）。
  - 支持物理删除或批量改归属指定时间段（自动对跨边界片段进行拆分/裁剪，操作前预览确认，保留原备注与来源标记）。
  - 支持自定义数据目录与一键安全迁移（同步迁移 `backups/`、`media_covers/`、`plugins/` 与 `plugin_data/`）。
  - 支持定时自动备份、版本升级前自动快照与完整性校验（`PRAGMA integrity_check`），支持一键恢复快照（自动创建恢复前保护备份），以及手动 SQLite 备份与 UTF-8 BOM CSV 导出（含「设备」列）。
  - 支持从 **Patina** 导出的 SQLite 文件导入历史记录（自动去重与分类映射）。
  - 支持通过 Windows 任务计划程序配置高权限开机静默自启（`--autostart`）。

---

## 下载与安装

前往本仓库右侧的 **[Releases](../../releases)** 页面下载对应安装包：

- **Windows 桌面端**：`TimeTrace_*_x64-setup.exe`（NSIS 安装包）
- **Android 伴侣端**：`TimeTrace_Companion_*.apk`（当前为调试签名侧载 APK，直接覆盖安装可保留本地数据与配对状态）

> **关于 Windows SmartScreen、UAC 与覆盖升级提示**
> - 本软件为个人开源项目，安装包未使用商业代码签名证书。首次运行时 Windows Defender SmartScreen 可能会提示「未知发布者」，点击「更多信息 → 仍要运行」即可；如不放心，欢迎直接审阅源码并自行编译。
> - 为准确识别管理员权限运行的前台程序，应用请求管理员权限（UAC）运行，并可通过任务计划程序免弹窗开机自启。
> - **覆盖升级前**，关闭主窗口只会销毁界面并隐藏至后台；请先右键系统托盘选择「退出」，或在设置页点击「退出程序」彻底结束旧进程后再运行新版安装包（历史数据位于 `%APPDATA%\TimeTrace\`，升级不会丢失）。

---

## 数据存储位置

- 默认数据目录：`%APPDATA%\TimeTrace\`
  - `timetrace.db`：SQLite 主数据库（WAL 模式）
  - `backups\`：定时自动备份、升级前快照、手动快照与恢复前保护备份
  - `media_covers\`：按内容哈希去重的专辑封面缓存
  - `plugins\` / `plugin_data\`：已安装插件源码与独立插件配置
- 引导配置：`%APPDATA%\TimeTrace\bootstrap.json`（可在「设置 → 数据目录」中安全迁移到其他磁盘路径）

---

## 从源码构建

### Windows 桌面端

#### 环境要求

- **操作系统**：Windows 10 / 11 (x64)
- **Node.js**：>= 20（推荐使用 `pnpm`）
- **Rust**：最新稳定版（MSVC 或 GNU 工具链均可）
- **WebView2 Runtime**：Windows 11 默认内置，Windows 10 如缺失请安装 Microsoft Edge WebView2

#### 本地开发、打包与测试

```bash
# 安装前端依赖
pnpm install

# 启动开发环境
pnpm tauri dev

# 构建前端并打包 Windows NSIS 安装包
pnpm tauri build --bundles nsis

# 运行后端集成测试
cd src-tauri
cargo test --test db_tests
cargo test --test tracker_tests
```

### Android 伴侣端

#### 环境要求

- **JDK**：17
- **Android SDK**：`compileSdk / targetSdk 35`（`minSdk 29`）

#### 单元测试与构建调试安装包

```bash
cd android
./gradlew testDebugUnitTest assembleDebug
```

---

## 技术栈

- **桌面端框架**：Tauri v2
- **桌面端后端**：Rust、`rusqlite`（SQLite WAL 读写分离）、`windows`（Win32 / WASAPI / SMTC / XInput / WTS / Power API）
- **桌面端前端**：React 19、TypeScript、Vite、Tailwind CSS v4、ECharts、Lucide Icons
- **Android 伴侣端**：Kotlin、Jetpack Compose（Material 3）、Room、WorkManager、OkHttp、Gson、ZXing

---

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。

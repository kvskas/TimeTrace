# TimeTrace

**纯本地、零联网、极低后台内存占用的 Windows 电脑使用时间记录工具。**

TimeTrace 基于 [Tauri v2](https://v2.tauri.app/) 与 Rust 构建，仅采集应用级前台活跃时长，不记录窗口标题、不抓取浏览器网址、不上传任何数据。关闭主窗口时自动销毁 WebView，仅保留轻量 Rust 核心常驻系统托盘。

---

## 核心特性

- **纯本地与隐私优先**：数据全部保存在本地 SQLite（WAL 模式），零网络请求、无遥测；仅记录可执行程序维度，不采集窗口标题与网页 URL。
- **极低后台开销**：事件驱动（`SetWinEventHook`）配合 1 秒轻量心跳；关闭窗口即销毁 WebView 释放内存，点击托盘图标秒开界面。
- **精准活跃判定**：
  - 支持 UWP / Packaged 应用穿透识别（自动穿透 `ApplicationFrameHost.exe`）并自动提取应用名称与图标。
  - 自定义无操作（挂机）超时阈值（1–60 分钟，默认 5 分钟），触发时自动回滚至最后一次输入时间。
  - **前台音频保活（WASAPI）**与**游戏手柄保活（XInput）**：看视频、听音乐或用手柄玩游戏时不会被误判为挂机。
  - 锁屏、息屏、睡眠或休眠时立即切段停止计时。
  - 跨日记录按自然日 `00:00–24:00` 精准截断统计。
- **多维度统计与可视化**：
  - **使用概览**：支持日 / 周 / 月 / 自定义区间切换，环形图支持按分类或按应用展示，并与右侧排行榜联动。
  - **24 小时时间轴**：支持缩放、平移、框选统计局部区间，并可快速跳转至区间清理。
  - **应用分类与排除统计**：支持自定义扁平互斥分类、批量归类、自定义别名，以及一键排除指定应用不计入统计。
- **完善的数据管理**：
  - 支持自由暂停记录（含 30 分钟 / 1 小时定时自动恢复）。
  - 支持物理删除指定时间段内的记录（自动对跨边界片段进行拆分/裁剪，删除前预览确认）。
  - 支持自定义数据目录及一键迁移、SQLite 完整备份、UTF-8 BOM CSV 导出。
  - 支持从 **Patina** 导出的 SQLite 文件导入历史记录（自动去重与分类映射）。
  - 支持通过 Windows 任务计划程序配置高权限开机静默自启（`--autostart`）。

---

## 下载与安装

前往本仓库右侧的 **[Releases](../../releases)** 页面下载最新的 Windows 安装包（`TimeTrace_*_x64-setup.exe`）并运行即可。

> **关于 Windows SmartScreen 与 UAC 提示**
> - 本软件为个人开源项目，安装包未使用商业代码签名证书。首次运行时 Windows Defender SmartScreen 可能会提示「未知发布者」，点击「更多信息 → 仍要运行」即可；如不放心，欢迎直接审阅源码并自行编译。
> - 为准确识别管理员权限运行的前台程序，应用请求管理员权限（UAC）运行，并可通过任务计划程序免弹窗开机自启。

---

## 数据存储位置

- 默认数据目录：`%APPDATA%\TimeTrace\`
- 引导配置：`%APPDATA%\TimeTrace\bootstrap.json`（可在「设置 → 数据目录」中安全迁移到其他磁盘路径）

---

## 从源码构建

### 环境要求

- **操作系统**：Windows 10 / 11 (x64)
- **Node.js**：>= 20（推荐使用 `pnpm`）
- **Rust**：最新稳定版（MSVC 或 GNU 工具链均可）
- **WebView2 Runtime**：Windows 11 默认内置，Windows 10 如缺失请安装 Microsoft Edge WebView2

### 本地开发与打包

```bash
# 安装前端依赖
pnpm install

# 启动开发环境
pnpm tauri dev

# 构建前端并打包 Windows NSIS 安装包
pnpm tauri build --bundles nsis
```

### 运行后端测试

```bash
cd src-tauri
cargo test
```

---

## 技术栈

- **桌面端框架**：Tauri v2
- **后端**：Rust、`rusqlite` (SQLite WAL)、`windows` (Win32 / WASAPI / XInput / WTS / Power API)
- **前端**：React 19、TypeScript、Vite、Tailwind CSS v4、ECharts、Lucide Icons

---

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。

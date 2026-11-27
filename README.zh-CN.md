# `agy-line`

[English](README.md) | 简体中文

专为 **Antigravity CLI (`agy`)** 打造的极速、零运行时依赖 Rust 状态栏（`statusLine`），原生支持 **Windows**、**Linux** 与 **macOS**。

---

## 效果预览

### 渲染风格（`powerline` / `capsule` / `unicode` / `plain`）

![渲染风格预览](docs/images/styles-preview.png)

### 内置配色主题（`default` / `nord` / `gruvbox` / `catppuccin` / `tokyo-night` / `minimal`）

![主题配色展示](docs/images/themes-gallery.png)

### 全屏交互式 TUI 配置器（`agy-line tui`）

![TUI 交互配置器](docs/images/tui-configurator.png)

---

## 核心特性

- **零运行时依赖与毫秒级启动**：编译为单一原生静态二进制，具备 `1 MiB` 有界 stdin 读取与 `1.2s` 短效 VCS 缓存，无需 Node.js / Python。
- **默认 Powerline + 一键 Unicode / ASCII 降级**：开箱采用 Nerd Font `powerline` 分段（支持圆角 `capsule` 胶囊模式），对私有区（PUA）图标显式锁定 1 列宽防止窄屏错行；未安装 Nerd Font 的终端可一键切换 `unicode` 或纯 ASCII `plain` 模式。
- **6 套主题 + 3 种预设 + 自由二维布局**：内置 `default`、`nord`、`gruvbox`、`catppuccin`、`tokyo-night`、`minimal` 配色，支持 `default`、`compact`、`activity` 预设及 `lines: Vec<LineConfig>` 自定义多行编排。
- **24 种状态组件（Widgets）**：覆盖 `model`、`project`、`git`、`context`、`usage`（支持 Burn Rate 燃尽速率与耗尽 ETA 预测）、`cost`（支持本地 `pricing.models` 单价覆写与 $O(1)$ 滚动账本）、`tools`、`skills`、`mcp`、`agents`、`tasks`、`duration`、`speed`、`sessionTokens`、`promptCache`、`cacheHitRate`、`memory`、`environment`、`auth`、`version`、`sessionName`、`extra`、`custom`、`flexSpacer`。
- **独立隔离命名空间**：独立使用 `~/.gemini/antigravity-cli/agy-line.json`、`~/.gemini/antigravity-cli/agy-line-data/`、`AGY_LINE_*` 环境变量与 `"agy-line"` Hook 分组，不与其他状态栏冲突。
- **安全与纯核隔离**：渲染核 `agy-line-core` 零文件系统、子进程、网络与环境变量依赖；宿主机采集器防御恶意 Git/JJ 仓库配置注入、PATH 劫持、符号链接与 FIFO 阻塞，支持 Windows Job Object / Unix `killpg` 进程树超时回收（`<= 200ms`），安装器自带自愈锁与第三方 `statusLine` 备份保护。

---

## 安装方式

### 最简方式：直接复制给 `agy` 自动安装

将下面这段提示词直接发送给 `agy`，让它帮你自动下载预编译二进制并完成配置：

```text
请帮我安装并配置 agy-line（https://github.com/WhiteGreeny/agy-line）作为当前 Antigravity CLI 的状态栏（statusLine）：
1. 检查当前系统与 CPU 架构，优先直接下载预编译二进制包：
   - 从 https://github.com/WhiteGreeny/agy-line/releases 下载最新 Release 中匹配当前平台的压缩包与 `SHA256SUMS`，校验哈希后将 `agy-line`（Windows 为 `agy-line.exe`）解压安装到已加入 `PATH` 的目录（Linux/macOS 如 `~/.local/bin`，Windows 如 `%LOCALAPPDATA%\Programs\agy-line` 并按需加入用户 `PATH`），然后验证 `agy-line --version`。
   - 仅当当前平台没有匹配的预编译包（或下载失败）且本机装有 `cargo` 时，再回退执行 `cargo install --git https://github.com/WhiteGreeny/agy-line --locked`。
2. 先运行 `agy-line setup --dry-run` 检查 `~/.gemini/antigravity-cli/settings.json` 状态：
   - 若无第三方 `statusLine` 冲突，直接运行 `agy-line install`。
   - 若检测到已有第三方 `statusLine`（如 `agy-hud`），先停下来向我确认，经我同意后再运行 `agy-line install --replace --yes`（会自动先备份原配置）。
3. 运行 `agy-line skill install` 安装 `/agy-line` 斜杠技能，再用 `agy-line doctor` 和 `agy-line preview --style powerline` 验证结果；同时询问我的终端是否安装了 Nerd Font，若未安装则帮我切换为 `unicode` 模式（`agy-line config set '{"style":"unicode"}'`）。
```

### 方式一：从 GitHub Releases 下载预编译包（推荐，无需 Rust 环境）

前往 [Releases 页面](https://github.com/WhiteGreeny/agy-line/releases) 下载对应平台压缩包（可配合 `SHA256SUMS` 校验完整性）：

| 操作系统 | 目标架构 | 压缩包格式 |
| :--- | :--- | :--- |
| Windows (x64) | `x86_64-pc-windows-msvc` | `.zip` |
| Windows (ARM64) | `aarch64-pc-windows-msvc` | `.zip` |
| Linux (x64，静态链接 musl) | `x86_64-unknown-linux-musl` | `.tar.gz` |
| Linux (ARM64，静态链接 musl) | `aarch64-unknown-linux-musl` | `.tar.gz` |
| macOS (Apple Silicon) | `aarch64-apple-darwin` | `.tar.gz` |
| macOS (Intel) | `x86_64-apple-darwin` | `.tar.gz` |

#### Windows（PowerShell）

下载并解压 `agy-line.exe` 到一个已加入 `PATH` 的目录（例如 `%LOCALAPPDATA%\Programs\agy-line`）：

```powershell
# 以 v0.1.0 (x64) 为例
Invoke-WebRequest -Uri "https://github.com/WhiteGreeny/agy-line/releases/download/v0.1.0/agy-line-v0.1.0-x86_64-pc-windows-msvc.zip" -OutFile "$env:TEMP\agy-line.zip"
$dest = "$env:LOCALAPPDATA\Programs\agy-line"
Expand-Archive -Path "$env:TEMP\agy-line.zip" -DestinationPath $dest -Force
# 将 $dest 加入用户环境变量 PATH 后验证：
& "$dest\agy-line.exe" --version
```

#### Linux / macOS

```bash
# 以 Linux x86_64 为例（按实际版本与架构替换文件名）
curl -LO "https://github.com/WhiteGreeny/agy-line/releases/download/v0.1.0/agy-line-v0.1.0-x86_64-unknown-linux-musl.tar.gz"
tar -xzf agy-line-v0.1.0-x86_64-unknown-linux-musl.tar.gz
mkdir -p ~/.local/bin
install -m 755 agy-line ~/.local/bin/agy-line
agy-line --version
```

### 方式二：通过 Cargo 从源码编译安装（可选）

如果你本机已有 Rust 工具链并希望从源码编译：

```bash
cargo install --git https://github.com/WhiteGreeny/agy-line --locked
```

发布至 `crates.io` 后也可执行：

```bash
cargo install agy-line --locked
```

或本地克隆后安装：

```bash
git clone https://github.com/WhiteGreeny/agy-line.git
cd agy-line
cargo install --path crates/agy-line --locked
```

> 请确保 Cargo 的可执行目录（Windows 为 `%USERPROFILE%\.cargo\bin`，Linux/macOS 为 `~/.cargo/bin`）已加入系统 `PATH`。

> **字体提示**：默认 `powerline` 风格需要终端使用 Nerd Font（如 `CaskaydiaMono Nerd Font`、`JetBrainsMono Nerd Font`）。如果当前终端未安装 Nerd Font，执行 `agy-line config set '{"style":"unicode"}'` 即可切换为纯 Unicode 排版。

---

## 接入 `agy`：`setup` 与 `install` 使用指南

### 1. 先只读预览效果（不改动任何文件）

```bash
agy-line preview --style powerline
agy-line preview --style unicode --theme tokyo-night
agy-line preview --plain
```

### 2. 理解 `install` 与 `setup` 的区别

- **`agy-line install`**：快捷安装绑定。自动定位当前可执行文件路径（`current_exe()`），若配置文件不存在则初始化默认配置，并将 `statusLine` 写入 `~/.gemini/antigravity-cli/settings.json`。
- **`agy-line setup`**：完整配置与安装向导。除绑定 `settings.json` 外，还支持：
  - `--configure-only`：仅初始化或更新 `agy-line.json`，不修改宿主 `settings.json`。
  - `--preset <default|compact|activity>`：指定初始预设布局。
  - `--set '<json>'`：同步合并自定义 JSON 配置补丁。
  - `--dry-run`：只读预演，输出将要执行的操作，不实际写盘。
  - `--replace` / `--yes` / `--json`：替换已有第三方 `statusLine`、跳过交互确认或输出结构化 JSON。

### 3. 绑定到 `agy` 的常用步骤

```bash
# 第一步：预演检查当前 settings.json 状态
agy-line setup --dry-run

# 第二步：安装绑定到 ~/.gemini/antigravity-cli/settings.json
agy-line install
```

也可以一步完成预设、主题初始化与绑定：

```bash
agy-line setup --preset activity --set '{"style":"powerline","theme":"tokyo-night"}'
```

如果只改 `agy-line.json` 而暂时不改 `settings.json`：

```bash
agy-line setup --configure-only --preset compact --set '{"style":"unicode","language":"zh-Hans"}'
```

#### 第三方 `statusLine` 保护与备份替换

如果 `~/.gemini/antigravity-cli/settings.json` 中已经存在非 `agy-line` 托管的 `statusLine`（如 `agy-hud` 或自定义脚本），`install` 和 `setup` 默认拒绝静默覆盖。确认要替换时需显式传入 `--replace`（或在交互式终端中确认 `y`）：

```bash
agy-line install --replace --yes
```

程序会在替换前先将原 `statusLine` 原子备份至 `~/.gemini/antigravity-cli/settings.json.agy-line-backup.json`。

#### 写入 `settings.json` 的配置结构

- **Linux / macOS**（适配 `sh -c` 单引号转义）：
  ```json
  {
    "statusLine": {
      "type": "command",
      "command": "'/home/user/.cargo/bin/agy-line'",
      "enabled": true,
      "padding": 0,
      "stack_with_default": false
    }
  }
  ```
- **Windows**（适配 Go `cmd /c` 参数转义规范，使用无外层引号的安全路径）：
  ```json
  {
    "statusLine": {
      "type": "command",
      "command": "C:\\Users\\name\\.cargo\\bin\\agy-line.exe",
      "enabled": true,
      "padding": 0,
      "stack_with_default": false
    }
  }
  ```

#### 卸载并无损恢复原有状态栏

```bash
agy-line uninstall
```

若存在 `settings.json.agy-line-backup.json`，会自动恢复你原有的 `statusLine`（原无配置则移除该字段）。

---

## 日常配置与进阶功能

### 启动全屏交互式 TUI 配置器

```bash
agy-line tui
```

可在界面顶部实时预览状态栏，使用快捷键切换风格（`s`）、主题（`t`）、预设（`p`）、语言（`l`）、胶囊模式（`c`），自由增删与排序二维组件布局，按 `w` 原子写回配置文件。

### CLI 配置管理（`agy-line config`）

配置文件位于 `~/.gemini/antigravity-cli/agy-line.json`（Windows 位于 `%USERPROFILE%\.gemini\antigravity-cli\agy-line.json`，可用 `AGY_LINE_CONFIG` 覆盖）：

```bash
agy-line init --preset default
agy-line config path
agy-line config show
agy-line config check
agy-line config schema
agy-line config set '{"style":"unicode","language":"zh-Hans","theme":"tokyo-night"}'
agy-line config undo
```

#### 本地覆写或新增模型单价（`pricing.models`）

```bash
agy-line config set '{
  "pricing": {
    "models": {
      "gemini-4-neon": {
        "inputPerMillion": 0.30,
        "outputPerMillion": 2.50,
        "cacheReadPerMillion": 0.03
      }
    }
  }
}'
```

### 安装 `/agy-line` Agent Skill 与生命周期 Hooks

```bash
# 安装 /agy-line 斜杠 Skill 到 ~/.gemini/antigravity-cli/skills/agy-line/SKILL.md
agy-line skill install

# 生成 "agy-line" 命名空间 Hook JSON，可合入 .agents/hooks.json 或 ~/.gemini/config/hooks.json
agy-line hooks
```

### 诊断、脱敏报告与环境变量

```bash
agy-line doctor          # 检查配置文件、宿主绑定、Skill 与 Git/JJ 可用性
agy-line report          # 输出严格脱敏的诊断 JSON（不包含邮箱明文、Prompt 或命令参数）
agy-line preview --last  # 基于最近一次脱敏输入帧预览渲染效果
```

| 环境变量 | 用途说明 |
| :--- | :--- |
| `AGY_LINE_CONFIG` | 覆盖 `agy-line.json` 路径 |
| `AGY_LINE_DATA_DIR` | 覆盖 `agy-line-data/` 数据目录 |
| `AGY_LINE_DISABLE=1` | 临时禁用状态栏输出 |
| `AGY_LINE_ALLOW_EXTRA_CMD=1` | 允许执行 `widgets.extraCmd` 外部探针 |
| `NO_COLOR=1` | 禁用终端 ANSI 色彩 |

---

## 架构说明与本地开发

项目采用 Cargo Workspace 隔离纯渲染核与宿主机适配器，详见 [docs/architecture.md](docs/architecture.md)。

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## 开源协议

[MIT](LICENSE)

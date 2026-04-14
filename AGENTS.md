# AGENTS.md — AI 助手工作指引

本文件描述项目所有者的开发/发布工作流与对 AI 助手的硬性约束。
**每次对话都必须遵守**，不论是否被显式提醒。

---

## 1. 项目结构概览

```
wechat-cli/                     # 仓库根目录（开发环境）
├── daemon/                     # Go 后端（wechat-daemon）
├── tui/                        # Rust 终端前端（wechat-tui）
├── bin/                        # make build 产物（gitignore）
├── config.test.toml            # 开发/测试配置（端口 8081, MockBot）
├── config.prod.toml            # 发布配置模板（端口 8082, 真实微信）
├── tui.prod.toml               # 发布 TUI 配置模板（daemon_port=8082）
└── Makefile                    # 构建 & 部署入口

~/Applications/wechat-cli/      # 发布目录（独立于仓库）
├── wechat-daemon               # 发布二进制
├── wechat-tui                  # 发布二进制
├── config.toml                 # 发布 daemon 配置（端口 8082, ~/.wechat-cli-prod）
├── tui.toml                    # 发布 TUI 配置（daemon_port=8082）
└── wechat-daemon.log           # daemon 日志
```

## 2. 开发环境 vs 发布环境

两套环境**完全独立**，端口、数据目录、配置互不干扰：

| 项目         | 开发环境                     | 发布环境                            |
|------------|--------------------------|----------------------------------|
| daemon 端口  | 8081                     | 8082                             |
| 数据目录       | `data/test/`             | `~/.wechat-cli-prod/`           |
| daemon 二进制 | `bin/wechat-daemon`      | `~/Applications/wechat-cli/wechat-daemon` |
| TUI 二进制    | `bin/wechat-tui`         | `~/Applications/wechat-cli/wechat-tui`    |
| daemon 配置  | `config.test.toml`       | `~/Applications/wechat-cli/config.toml`   |
| TUI 配置     | 无（默认 8081）或自定义  | `~/Applications/wechat-cli/tui.toml`      |
| daemon 日志  | `/tmp/wechat-daemon.log` | `~/Applications/wechat-cli/wechat-daemon.log` |
| 微信模式       | MockBot（测试数据）        | 真实微信（openwechat）                |

**用户日常使用的是发布环境**。开发环境仅用于本地调试。

## 3. 标准工作流（改代码 → 部署 → 生效）

### 3.1 修改代码

在仓库目录 `/Users/andy/github/wechat-cli` 下修改 `daemon/` 或 `tui/` 的源码。

### 3.2 编译

```bash
cd /Users/andy/github/wechat-cli

# 全量编译
make build

# 或只编译改动的部分
make build-daemon   # 只编译 Go daemon
make build-tui      # 只编译 Rust TUI
```

### 3.3 同步到发布目录

```bash
make sync-release-bins
```

这会把 `bin/wechat-daemon` 和 `bin/wechat-tui` 复制到 `~/Applications/wechat-cli/`，**不覆盖**已有的 `config.toml` / `tui.toml`。

也可一步到位：`make deploy-prod`（= 编译 + 同步 + 若缺配置则初始化）。

### 3.4 重启 daemon（需要用户明确授权）

```bash
cd ~/Applications/wechat-cli
pkill -x wechat-daemon; sleep 0.5
nohup ./wechat-daemon >> wechat-daemon.log 2>&1 &
```

- daemon 必须在 **`~/Applications/wechat-cli/`** 目录下启动，才能读到同目录的 `config.toml`。
- 验证：`tail -f ~/Applications/wechat-cli/wechat-daemon.log`

### 3.5 重启 TUI（用户自行操作）

```bash
cd ~/Applications/wechat-cli && ./wechat-tui
```

### 3.6 哪些改动需要重启什么

| 改动内容          | 需要重新编译 | 需要同步到发布目录 | 需要重启 daemon | 需要重启 TUI |
|---------------|--------|-----------|-------------|-----------|
| daemon Go 代码  | ✅      | ✅         | ✅           | ❌         |
| TUI Rust 代码   | ✅      | ✅         | ❌           | ✅         |
| 两者都改          | ✅      | ✅         | ✅           | ✅         |

完整流程总结：**改代码 → `make build` → `make sync-release-bins` → 重启对应进程**。

## 4. 对 AI 助手的硬性约束

### 4.1 daemon 重启

- **未经用户明确说「重启 daemon」或等价表述，绝对不允许重启 daemon。**
- 用户说过「只允许这一次」之类的话，代表该次之后不再允许，后续必须重新获得授权。
- 重启 daemon 时必须在 **`~/Applications/wechat-cli/`** 目录执行，使用该目录下的 `./wechat-daemon`。不要从仓库 `bin/` 启动来替代发布环境。

### 4.2 TUI

- **绝对不要**帮用户启动 TUI。
- 只负责编译（`make build-tui`）和同步（`make sync-release-bins`），然后告知用户自行重启 TUI。

### 4.3 编译 & 部署

- 改完代码后，**必须编译并同步到发布目录**，不要只编译到 `bin/` 就结束。
- 标准操作：`make build && make sync-release-bins`（或 `make deploy-prod`）。
- daemon 改动还需要提醒用户「需要重启 daemon 才能生效」。

### 4.4 不要混淆两套环境

- 开发端口 8081，发布端口 8082，数据目录不同，配置文件不同。
- 不要把开发环境的默认值改成发布环境的值（例如不要把 TUI 默认端口改成 8082）。
- 不要在仓库目录启动 daemon 来当作发布环境使用。

### 4.5 Git

- 不要主动 commit，除非用户明确要求。
- commit 消息里**不要**加 "Made-with: Cursor" 或任何工具署名。

### 4.6 语言

- 始终用**中文**回复。

# NoneLink 客户端

桌面小工具（macOS / Windows）：用户填一把 NoneLink Key，就能把 **Codex**（CLI 和桌面 App 共用配置）和 **Claude Code CLI** 接到 NoneLink 国内站（`https://nonelink.top`），并自动同步这把 Key 能用的最新模型列表。

20261206 立项，自己从零写，没有复用 Codex++ 的代码（它是 AGPL）；评估过程见 `../产品/05_交付/Codex客户端品牌化可行性评估_v01.md`。

## 当前进度

- **v0.1.0 可用**：macOS（Apple 芯片）的包已打出并在本机测过；Windows 代码按跨平台写了，**还没有编译和实测**。
- 全部用本地模拟服务测试，**还没用真实 NoneLink Key 跑过**。
- 名称「NoneLink」、应用标识 `top.nonelink.client` 都是暂定。
- 没有代码签名：macOS 首次打开会提示「无法验证开发者」，Windows 会弹 SmartScreen。

## 功能

1. 填 Key → 调 `GET /v1/models` 验证 Key，并列出可用模型，分成 Codex（GPT 系列）、Claude Code（Claude 系列）、其他（不写入）三组。
2. 勾选要接入的工具，选 Codex 的默认模型，点「写入配置」。写入前自动备份。
3. 每次打开程序，已接入的工具会用配置里现有的 Key 重新拉模型列表并更新。
4. 「恢复原配置」：撤掉 NoneLink 写入的内容，恢复接入前的原值，用户自己的其他配置不动。

## 写了哪些东西（实测 codex-cli 0.174.0、Claude Code 2.1.332）

**Codex**（`$CODEX_HOME`，默认 `~/.codex`；Windows 是 `%USERPROFILE%\.codex`）

- `config.toml`：根键写 `model_provider = "nonelink"`、`model`、`model_catalog_json`；另加 `[model_providers.nonelink]`，内容是 `base_url = "https://nonelink.top/v1"`、`wire_api = "responses"`、`experimental_bearer_token = <Key>`。
- `auth.json`：`{"auth_mode": "apikey", "OPENAI_API_KEY": <Key>}`。让 App 处于「API Key 已登录」状态，这个写法沿用 Codex++ 在 App 上已验证过的组合。
- `nonelink-models.json`：模型目录。**Codex 对自定义供应商不会自己请求 `/v1/models`**，选择器只显示这个目录里的模型，所以由我们生成。Codex 认识的模型直接用官方条目；不认识的新 GPT 模型，借同一主版本的条目改名。模板优先用本机 codex 现场导出（`codex debug models`），找不到就用打包的快照 `src-tauri/assets/codex-models-template.json`。
- `nonelink/`：保存原值记录（`state.json`、`original-auth.json`）和备份（`backups/<时间戳>/`，最多保留 30 份）。

**Claude Code**（`$CLAUDE_CONFIG_DIR`，默认 `~/.claude`；Windows 是 `%USERPROFILE%\.claude`）

- `settings.json` 的 `env`：
  - `ANTHROPIC_BASE_URL = https://nonelink.top`、`ANTHROPIC_AUTH_TOKEN = <Key>`。
  - `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY = 1`：`/model` 直接从 NoneLink 拉模型（实测会请求 `GET /v1/models?limit=1000`）。
  - `ANTHROPIC_DEFAULT_{OPUS,SONNET,HAIKU,FABLE}_MODEL`：每个别名指向平台上该系列版本号最高的模型。
- 删掉会抢先生效的 `env.ANTHROPIC_API_KEY` 和顶层 `apiKeyHelper`，恢复时放回去。
- `nonelink/`：保存原值记录和备份。

## 怎么运行

需要 Rust（rustup，`~/.cargo/bin`）和 Bun（`~/.bun/bin`）。Claude 的 shell 不加载 `~/.zshrc`，先执行 `export PATH=$HOME/.bun/bin:$HOME/.cargo/bin:$PATH`。

```bash
bun install
bun run tauri dev            # 开发模式
bun run tauri build          # 打包：src-tauri/target/release/bundle/{macos,dmg}/
cd src-tauri && cargo test   # 15 个单元测试（另有 1 个端到端测试默认跳过）
```

**测试时不要动自己真实的配置**：用环境变量把配置目录和平台地址都指到别处。

```bash
CODEX_HOME=/tmp/x/codex CLAUDE_CONFIG_DIR=/tmp/x/claude NONELINK_BASE_URL=http://127.0.0.1:18765 \
  src-tauri/target/release/bundle/macos/NoneLink.app/Contents/MacOS/nonelink-client
```

端到端检查（要先起一个模拟的 `/v1/models` 服务）：`cargo test e2e_write_configs -- --ignored --nocapture`，配合环境变量 `NONELINK_E2E_CODEX_HOME`、`NONELINK_E2E_CLAUDE_DIR`，然后用真实的 `codex debug models`、`codex exec`、`claude -p` 去读生成的配置。

`src-tauri/target/`（约 3 GB）和 `node_modules/` 都可以重新生成，换机器后重新 build 即可。

## 代码结构

| 文件 | 作用 |
| --- | --- |
| `src-tauri/src/nonelink.rs` | 平台地址、拉模型列表、错误提示 |
| `src-tauri/src/models.rs` | 模型归类（Codex / Claude / 其他），给 Claude 别名挑最新版本 |
| `src-tauri/src/codex.rs` | Codex 配置的写入、恢复、状态读取，生成模型目录，查找本机 codex |
| `src-tauri/src/claude.rs` | Claude Code `settings.json` 的写入、恢复、状态读取 |
| `src-tauri/src/fsutil.rs` | 原子写入、备份（保留 30 份）、Key 打码 |
| `src-tauri/src/lib.rs` | 前端可调用的命令：`get_status` / `fetch_models` / `apply` / `refresh` / `restore` |
| `src/App.tsx`、`src/App.css` | 界面，纸感品牌风格，跟随系统深浅色 |
| `brand/app-icon.png` | 图标源文件（用 NoneLink 标志生成），`bun run tauri icon brand/app-icon.png` 重新生成各尺寸图标 |

## 验证记录（20261206）

- 单元测试 15 个全部通过。覆盖：Codex 配置写入后再恢复，`config.toml` 逐字节一致（含用户注释和 MCP 配置）；原来没有 `auth.json` 的，恢复时删掉；配置格式坏了就拒绝写入；Claude 设置写入后恢复，与原文件相等；模型归类和别名挑选。
- 端到端（本地模拟服务 + 真实 CLI）：
  - `codex debug models` 读到我们生成的模型目录。
  - `codex exec` 向 `/v1/responses` 发请求，带 `Bearer <Key>`。
  - `claude -p` 先拉 `/v1/models?limit=1000`，再请求 `/v1/messages`，都带 `Bearer <Key>`。
  - 打包后的 App 启动时会自动拉模型、重写模型目录。
- 界面：在无头 Chrome 里加载打包的前端，后端调用用模拟数据代替，走完「Key 无效 → 验证 → 写入 → 恢复」，亮色、深色都截了图；560 px 窄窗口没有横向滚动。

## 待验证 / 待定

- [ ] 用真实 Key 测：`nonelink.top/v1/models` 返回的列表，GPT 模型走 `/v1/responses` 能否正常对话，Claude 模型走 `/v1/messages` 能否正常对话。
- [ ] **Codex 桌面 App**（本机没装）：是否读取 `model_catalog_json`；写入 `auth.json` 后是否不再要求登录；Codex 内置的 codex 程序在 App 包里的位置（目前猜的是 `Contents/Resources/codex`，找不到就用快照，不影响使用）。
- [ ] Windows：编译、安装、实测。要么在 Windows 机器上 `bun run tauri build`，要么用 GitHub Actions（需要建仓库，等你确认）。
- [ ] 代码签名和公证：Apple Developer（每年 $99）；Windows 代码签名证书。
- [ ] 模型归类规则：现在只有 `gpt-*`、`codex-*`、`o<数字>` 进 Codex，`claude*` 进 Claude Code，DeepSeek、MiniMax 等不写入。要不要放进 Codex 待定。
- [ ] Claude Code 的 `/model` 会列出这把 Key 下的**全部**模型（包括 GPT）。要不要用 `availableModels` 只留 Claude 系列待定。
- [ ] 是否显示余额（NewAPI 有 `/api/usage/token/`）、是否做自动更新。
- [ ] 正式名称、应用标识，以及 git 仓库方案。

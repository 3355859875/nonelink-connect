# NoneLink 客户端

桌面小工具（macOS / Windows）：用户填一把 NoneLink Key，就能把 **Codex**（CLI 和桌面 App 共用配置）和 **Claude Code CLI** 接到 NoneLink 国内站（`https://nonelink.top`），并自动同步这把 Key 能用的最新模型列表。

20261206 立项，自己从零写，没有复用 Codex++ 的代码（它是 AGPL）；评估过程见 `../产品/05_交付/Codex客户端品牌化可行性评估_v01.md`。

## 当前进度

- **v0.3.1**（20261207）：额度面板改成「可用额度 / Key 有效期」并排两卡，Key 以有效期倒计时为主、限额降为一行。
- **v0.3.0**（20261207）：新增「额度」面板（用 Key 查额度和到期时间，并和订阅查询并存），已接入时「接入设置」默认收起，整体版面重排。
- 发布走 GitHub Actions（私有仓库 `3355859875/nonelink-client`，推 `v*` 标签自动构建 macOS Apple 芯片 / Intel、Windows 三个包并发 Release，带自动更新文件）。
- v0.1.0 起 macOS（Apple 芯片）包在本机测过；Windows 包由 Actions 构建，**还没有实机测过**。
- 全部用本地模拟服务测试，**还没用真实 NoneLink Key 跑过**。
- 名称「NoneLink」、应用标识 `top.nonelink.client` 都是暂定。
- 没有代码签名：macOS 首次打开会提示「无法验证开发者」，Windows 会弹 SmartScreen。

## 功能

1. 填 Key → 调 `GET /v1/models` 验证 Key，并列出可用模型，分成 Codex（GPT 系列）、Claude Code（Claude 系列）、其他（不写入）三组。
2. 勾选要接入的工具，选 Codex 的默认模型，点「写入配置」。写入前自动备份。
3. 每次打开程序，已接入的工具会用配置里现有的 Key 重新拉模型列表并更新。
4. 「恢复原配置」：撤掉 NoneLink 写入的内容，恢复接入前的原值，用户自己的其他配置不动。
5. **额度面板**（v0.3.0，v0.3.1 改版）：有 Key（刚验证的，或已接入工具配置里的）就自动查询，并排两张卡：
   - **左「可用额度」（钱）**：生效中的订阅（本周期剩余、重置时间、订阅到期、账户余额）→ 没有订阅显示账户余额 → 都查不到而 Key 有限额时显示 Key 剩余 → 都没有时提示怎么开启。已到期的订阅默认收起。
   - **右「Key 有效期」（时间，主看这个）**：大字倒计时（「还剩 5 天 14 小时」，不到一天显示「10 小时 32 分」，每 30 秒刷新），下面写到期时刻（「12月13日 周日 04:43 到期」）；按剩余时间变色：7 天以上群青、7 天内橙、1 天内和已过期红。不过期的 Key 显示「长期有效」。限额只占底部一行：不限额写「不限额 · 已用 ¥x」，有限额写「剩 ¥x / 共 ¥y」加细进度条，用完变红；开了模型限制再加一行。接口不给 Key 的创建时间，所以有效期没有进度条。
   - 用 Key 能查到的：`GET /api/usage/token/`（名称、额度、是否无限、到期时间；令牌开了「允许查询用户额度」时还有账户余额）。没有余额字段时，无限额 Key 再试 `/v1/dashboard/billing/subscription` + `/usage` 推算余额（站点关了「令牌统计」才有效）。
   - **订阅用 Key 查不到**（new-api 的 `/api/subscription/self` 只认登录态或访问令牌），所以订阅查询仍要填访问令牌（`nap_…`）+ 用户 ID；v0.3.0 起会记住，存在本机 `<系统配置目录>/top.nonelink.client/account.json`（权限 0600），可随时移除。
   - 金额按站点设置显示（`/api/status` 的 `quota_display_type`，nonelink.top 现在是人民币 ¥、汇率 1）。
6. 已接入任一工具时，01–03 步收进「接入设置」折叠条（显示 Key 尾号、默认模型），点「更换 Key / 模型」展开；写入成功后自动收起。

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
bun run tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'   # 本机打包（本机没有更新签名私钥，关掉更新包）：src-tauri/target/release/bundle/{macos,dmg}/
# 正式发布：改三处版本号（package.json、Cargo.toml、tauri.conf.json）→ 提交 → git tag vX.Y.Z → git push origin main vX.Y.Z
cd src-tauri && cargo test   # 21 个单元测试（另有 3 个联网 / 模拟服务测试默认跳过）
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
| `src-tauri/src/billing.rs` | 用 Key 查额度（`/api/usage/token/`、账单接口兜底）、站点金额显示方式 |
| `src-tauri/src/newapi_account.rs` | 用访问令牌查钱包和订阅 |
| `src-tauri/src/account_store.rs` | 记住访问令牌和用户 ID（本机） |
| `src-tauri/src/lib.rs` | 前端可调用的命令：`get_status` / `fetch_models` / `apply` / `refresh` / `restore` / `key_usage` / `get_account` / `saved_account` / `forget_account` |
| `src/App.tsx`、`src/App.css` | 界面，纸感品牌风格，跟随系统深浅色 |
| `src/QuotaPanel.tsx` | 额度面板（主数字优先级、订阅卡片、访问令牌表单） |
| `src/UpdateBanner.tsx` | 自动更新提示 |
| `.github/workflows/release.yml` | 推标签自动构建发布；另复制一份 `update.json` 给 v0.2.0 及以前的客户端 |
| `brand/app-icon.png` | 图标源文件（用 NoneLink 标志生成），`bun run tauri icon brand/app-icon.png` 重新生成各尺寸图标 |

## 验证记录（20261206）

- 单元测试 15 个全部通过。覆盖：Codex 配置写入后再恢复，`config.toml` 逐字节一致（含用户注释和 MCP 配置）；原来没有 `auth.json` 的，恢复时删掉；配置格式坏了就拒绝写入；Claude 设置写入后恢复，与原文件相等；模型归类和别名挑选。
- 端到端（本地模拟服务 + 真实 CLI）：
  - `codex debug models` 读到我们生成的模型目录。
  - `codex exec` 向 `/v1/responses` 发请求，带 `Bearer <Key>`。
  - `claude -p` 先拉 `/v1/models?limit=1000`，再请求 `/v1/messages`，都带 `Bearer <Key>`。
  - 打包后的 App 启动时会自动拉模型、重写模型目录。
- 界面：在无头 Chrome 里加载打包的前端，后端调用用模拟数据代替，走完「Key 无效 → 验证 → 写入 → 恢复」，亮色、深色都截了图；560 px 窄窗口没有横向滚动。

## 验证记录（20261207，v0.3.0）

- 单元测试 21 个通过（新增：站点货币解析 4 种、Key 额度解析〔无限额 / 有限额带到期和模型限制 / 已过期且用完〕、账单金额换算、访问令牌保存读取清除）。
- 连真实 nonelink.top：`/api/status` 解析为人民币 ¥、汇率 1；无效 Key 查额度返回「Key 无效或已被删除」。**没用真实有效 Key 查过**。
- 本地模拟服务：无限额 Key 没有 `user_quota` 时用账单接口推算出余额 ¥12.50（与模拟数据一致）。
- 界面：无头 Chrome 加载打包前端 + 模拟后端，截了订阅 / 余额 / 有限额 / 已过期 / 都查不到 / 未接入 / 设置展开 / 深色 / 560 px 窄窗口 9 种情况；v0.3.1 再截有效期 5 天（橙）/ 10 小时（红）/ 20 天 / 已过期 / 长期有效、深色、窄窗口。
- v0.3.0 Actions 构建：两个 macOS 包（Intel 交叉编译成功）、`latest.json` 和 `.sig` 都已上传，自动更新清单问题已解决。
- 本机打出 `NoneLink_0.3.0_aarch64.dmg`，App 能正常启动。

## 待验证 / 待定

- [ ] 用真实 Key 查额度：`/api/usage/token/` 的返回、令牌「允许查询用户额度」开关在 nonelink.top 后台叫什么、开了以后余额是否显示；用真实访问令牌看订阅卡片。
- [ ] **自动更新现在实际连不上**：仓库是私有的，`releases/latest/download/latest.json` 对外 404（20261207 实测）。Release 里的 `latest.json`、`.sig` 都齐了，缺的是公开地址。待你定：更新文件和安装包放哪（nonelink.top 上的静态目录 / 对象存储 / 单独的公开发布仓库），定了改 `tauri.conf.json` 的 endpoint 并在工作流里加同步。
- 发布流程（20261207 修）：先建 Release → 三平台构建 → 按 `*.sig` 统一生成 `latest.json` / `update.json`。v0.3.1 发布时两个 macOS 任务各建了一个 Release，已手工合并成一个（12 个文件）。

- [ ] 用真实 Key 测：`nonelink.top/v1/models` 返回的列表，GPT 模型走 `/v1/responses` 能否正常对话，Claude 模型走 `/v1/messages` 能否正常对话。
- [ ] **Codex 桌面 App**（本机没装）：是否读取 `model_catalog_json`；写入 `auth.json` 后是否不再要求登录；Codex 内置的 codex 程序在 App 包里的位置（目前猜的是 `Contents/Resources/codex`，找不到就用快照，不影响使用）。
- [ ] Windows：Actions 已能构建出 exe / msi（v0.2.0 起），还没在 Windows 实机安装测试。
- [ ] 代码签名和公证：Apple Developer（每年 $99）；Windows 代码签名证书。
- [ ] 模型归类规则：现在只有 `gpt-*`、`codex-*`、`o<数字>` 进 Codex，`claude*` 进 Claude Code，DeepSeek、MiniMax 等不写入。要不要放进 Codex 待定。
- [ ] Claude Code 的 `/model` 会列出这把 Key 下的**全部**模型（包括 GPT）。要不要用 `availableModels` 只留 Claude 系列待定。
- [ ] 正式名称、应用标识，以及 git 仓库方案。

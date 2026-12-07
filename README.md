# NoneLink Connect

桌面小工具（macOS / Windows）：填一把 [NoneLink](https://nonelink.top) Key，一键把 **Codex**（CLI 和桌面 App 共用配置）和 **Claude Code CLI** 接到 NoneLink，自动同步这把 Key 能用的最新模型，并显示额度、订阅和 Key 有效期。

用 Tauri 2（Rust）+ React 写成，代码从零编写，MIT 许可证。

## 下载安装

到 [Releases](https://github.com/3355859875/nonelink-connect/releases/latest) 下载：

| 系统 | 文件 |
| --- | --- |
| macOS Apple 芯片（M 系列） | `NoneLink_<版本>_aarch64.dmg` |
| macOS Intel | `NoneLink_<版本>_x64.dmg` |
| Windows | `NoneLink_<版本>_x64-setup.exe`（或 `.msi`） |

安装包暂时没有代码签名：macOS 首次打开提示「无法验证开发者」时，右键 App →「打开」；Windows 弹出 SmartScreen 时点「更多信息 → 仍要运行」。装好以后，程序会自动检查新版本并提示更新。

## 功能

1. 填 Key → 调 `GET /v1/models` 验证 Key，并列出可用模型，分成 Codex（GPT 系列）、Claude Code（Claude 系列）、其他（不写入）三组。
2. 勾选要接入的工具，选 Codex 的默认模型，点「写入配置」。写入前自动备份。
3. 每次打开程序，已接入的工具会用配置里现有的 Key 重新拉模型列表并更新。
4. 「恢复原配置」：撤掉 NoneLink 写入的内容，恢复接入前的原值，用户自己的其他配置不动。
5. **额度面板**（v0.3.0，v0.3.1 改版）：有 Key（刚验证的，或已接入工具配置里的）就自动查询，并排两张卡：
   - **左「可用额度」**：生效中的订阅（本周期剩余、重置时间、订阅到期、账户余额）→ 没有订阅显示账户余额 → 都查不到而 Key 有限额时显示 Key 剩余 → 都没有时提示怎么开启。已到期的订阅默认收起。
   - **右「Key 有效期」（时间）**：大字倒计时（「还剩 5 天 14 小时」，不到一天显示「10 小时 32 分」，每 30 秒刷新），下面写到期时刻（「12月13日 周日 04:43 到期」）；按剩余时间变色：7 天以上群青、7 天内橙、1 天内和已过期红。不过期的 Key 显示「长期有效」。限额只占底部一行：不限额写「不限额 · 已用 ¥x」，有限额写「剩 ¥x / 共 ¥y」加细进度条，用完变红；开了模型限制再加一行。接口不给 Key 的创建时间，所以有效期没有进度条。
   - 用 Key 能查到的：`GET /api/usage/token/`（名称、额度、是否无限、到期时间；令牌开了「允许查询用户额度」时还有账户余额）。没有余额字段时，无限额 Key 再试 `/v1/dashboard/billing/subscription` + `/usage` 推算余额（站点关了「令牌统计」才有效）。
   - **订阅用 Key 查不到**（new-api 的 `/api/subscription/self` 只认登录态或访问令牌），所以订阅查询仍要填访问令牌（`nap_…`）+ 用户 ID；v0.3.0 起会记住，存在本机 `<系统配置目录>/top.nonelink.client/account.json`（权限 0600），可随时移除。
   - 金额按站点设置显示（`/api/status` 的 `quota_display_type`，nonelink.top 现在是人民币 ¥、汇率 1）。
6. 已接入任一工具时，01–03 步收进「接入设置」折叠条（显示 Key 尾号、默认模型），点「更换 Key / 模型」展开；写入成功后自动收起。

## 隐私与安全

- Key 只写进本机 Codex / Claude Code 的配置文件，只发给 NoneLink 平台（`https://nonelink.top`）；检查更新时只访问 GitHub Releases，不带 Key；程序没有别的服务端，不收集任何数据。
- 写入前自动备份原配置，「恢复原配置」能完整撤回。
- 订阅查询用的访问令牌只存在本机（见上文），可随时在界面里移除。

## 会改动哪些文件（实测 codex-cli 0.174.0、Claude Code 2.1.332）

**Codex**（`$CODEX_HOME`，默认 `~/.codex`；Windows 是 `%USERPROFILE%\.codex`）

- `config.toml`：根键写 `model_provider = "nonelink"`、`model`、`model_catalog_json`；另加 `[model_providers.nonelink]`，内容是 `base_url = "https://nonelink.top/v1"`、`wire_api = "responses"`、`experimental_bearer_token = <Key>`。
- `auth.json`：`{"auth_mode": "apikey", "OPENAI_API_KEY": <Key>}`。让 App 处于「API Key 已登录」状态。
- `nonelink-models.json`：模型目录。**Codex 对自定义供应商不会自己请求 `/v1/models`**，选择器只显示这个目录里的模型，所以由我们生成。Codex 认识的模型直接用官方条目；不认识的新 GPT 模型，借同一主版本的条目改名。模板优先用本机 codex 现场导出（`codex debug models`），找不到就用打包的快照 `src-tauri/assets/codex-models-template.json`。
- `nonelink/`：保存原值记录（`state.json`、`original-auth.json`）和备份（`backups/<时间戳>/`，最多保留 30 份）。

**Claude Code**（`$CLAUDE_CONFIG_DIR`，默认 `~/.claude`；Windows 是 `%USERPROFILE%\.claude`）

- `settings.json` 的 `env`：
  - `ANTHROPIC_BASE_URL = https://nonelink.top`、`ANTHROPIC_AUTH_TOKEN = <Key>`。
  - `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY = 1`：`/model` 直接从 NoneLink 拉模型（实测会请求 `GET /v1/models?limit=1000`）。
  - `ANTHROPIC_DEFAULT_{OPUS,SONNET,HAIKU,FABLE}_MODEL`：每个别名指向平台上该系列版本号最高的模型。
- 删掉会抢先生效的 `env.ANTHROPIC_API_KEY` 和顶层 `apiKeyHelper`，恢复时放回去。
- `nonelink/`：保存原值记录和备份。

## 从源码构建

需要 [Rust](https://rustup.rs)（stable）和 [Bun](https://bun.sh)。

```bash
bun install
bun run tauri dev            # 开发模式
bun run tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'
                             # 本机打包（没有更新签名私钥时关掉更新包）→ src-tauri/target/release/bundle/
cd src-tauri && cargo test   # 21 个单元测试（另有 3 个联网 / 模拟服务测试默认跳过）
```

**测试时别动自己真实的配置**：用环境变量把配置目录和平台地址指到别处。

```bash
CODEX_HOME=/tmp/x/codex CLAUDE_CONFIG_DIR=/tmp/x/claude NONELINK_APP_DIR=/tmp/x/app \
NONELINK_BASE_URL=http://127.0.0.1:18765 \
  src-tauri/target/release/bundle/macos/NoneLink.app/Contents/MacOS/nonelink-client
```

端到端检查（要先起一个模拟的 `/v1/models` 服务）：`cargo test e2e_write_configs -- --ignored --nocapture`，配合 `NONELINK_E2E_CODEX_HOME`、`NONELINK_E2E_CLAUDE_DIR`，再用真实的 `codex debug models`、`codex exec`、`claude -p` 读生成的配置。

### 发布

改三处版本号（`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`）→ 提交 → `git tag vX.Y.Z && git push origin main vX.Y.Z`。GitHub Actions 会先建 Release，再构建 macOS（Apple 芯片、Intel）和 Windows 三个包，最后按各包的签名生成自动更新清单 `latest.json`（另复制一份 `update.json` 给 v0.2.0 及以前的客户端）。更新签名私钥放在仓库 Secrets `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。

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
| `.github/workflows/release.yml` | 推标签自动构建发布 |

## 当前状态与已知限制

- 当前版本 v0.3.1。macOS Apple 芯片包在本机测过；Intel 和 Windows 包由 CI 构建，还没在实机装过。
- 开发中只用本地模拟服务和真实 CLI 测过，还没用真实有效的 NoneLink Key 完整跑通对话。
- Codex 桌面 App 是否读取 `model_catalog_json`、写入 `auth.json` 后是否不再要求登录，还没实测。
- 没有代码签名和 macOS 公证。
- 模型归类：只有 `gpt-*`、`codex-*`、`o<数字>` 进 Codex，`claude*` 进 Claude Code；其他模型（DeepSeek、MiniMax 等）不写入。Claude Code 的 `/model` 会列出这把 Key 下的全部模型。

测试与验证的详细记录见 [docs/开发记录.md](docs/开发记录.md)。

## 许可证

[MIT](LICENSE)

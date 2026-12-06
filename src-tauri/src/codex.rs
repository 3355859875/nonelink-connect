//! 写入 Codex（CLI 与桌面 App 共用 `~/.codex`）的配置。
//!
//! 写入内容（实测 codex-cli 0.174.0）：
//! - `config.toml`：`model_provider = "nonelink"`、`model`、`model_catalog_json`，以及
//!   `[model_providers.nonelink]`（`base_url`、`wire_api = "responses"`、`experimental_bearer_token`）。
//! - `auth.json`：`{"auth_mode": "apikey", "OPENAI_API_KEY": <Key>}`，让 App 处于「API Key 已登录」状态。
//! - `nonelink-models.json`：模型目录。Codex 对自定义供应商不会请求 `/v1/models`，
//!   模型选择器只认这个目录，所以由我们按平台返回的模型生成。
//!
//! 第一次写入前把原来的 `model_provider` / `model` / `model_catalog_json` 和 `auth.json`
//! 记到 `nonelink/` 目录，「恢复」时只撤掉我们加的东西，用户自己改的其他配置不动。

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::fsutil::{atomic_write, backup_files, mask_key, read_optional};
use crate::models::{Target, classify};

pub const PROVIDER_ID: &str = "nonelink";
pub const PROVIDER_NAME: &str = "NoneLink";
const CATALOG_FILE: &str = "nonelink-models.json";
const STATE_DIR: &str = "nonelink";
const EMBEDDED_TEMPLATE: &str = include_str!("../assets/codex-models-template.json");

pub fn codex_home() -> anyhow::Result<PathBuf> {
    if let Some(value) = std::env::var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(value));
    }
    Ok(dirs::home_dir().context("找不到用户主目录")?.join(".codex"))
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    original_model_provider: Option<String>,
    original_model: Option<String>,
    original_model_catalog_json: Option<String>,
    original_auth_existed: bool,
    first_applied_at: String,
}

struct Paths {
    config: PathBuf,
    auth: PathBuf,
    catalog: PathBuf,
    state_dir: PathBuf,
    state: PathBuf,
    original_auth: PathBuf,
}

fn paths(home: &Path) -> Paths {
    let state_dir = home.join(STATE_DIR);
    Paths {
        config: home.join("config.toml"),
        auth: home.join("auth.json"),
        catalog: home.join(CATALOG_FILE),
        state: state_dir.join("state.json"),
        original_auth: state_dir.join("original-auth.json"),
        state_dir,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStatus {
    pub home: String,
    pub configured: bool,
    pub model: Option<String>,
    pub catalog_models: usize,
    pub key_hint: Option<String>,
    pub cli_path: Option<String>,
    pub app_installed: bool,
    /// 配置了系统钥匙串存登录态时，auth.json 可能不生效，提示用户。
    pub credential_store: Option<String>,
}

pub fn status(home: &Path) -> CodexStatus {
    let p = paths(home);
    let doc = read_optional(&p.config)
        .ok()
        .flatten()
        .and_then(|text| text.parse::<DocumentMut>().ok());
    let configured = doc.as_ref().is_some_and(is_configured);
    let model = doc
        .as_ref()
        .and_then(|doc| doc.get("model"))
        .and_then(Item::as_str)
        .map(str::to_string);
    let credential_store = doc
        .as_ref()
        .and_then(|doc| doc.get("cli_auth_credentials_store"))
        .and_then(Item::as_str)
        .map(str::to_string);
    let catalog_models = if configured {
        read_optional(&p.catalog)
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|catalog| catalog.get("models").and_then(Value::as_array).map(Vec::len))
            .unwrap_or(0)
    } else {
        0
    };
    CodexStatus {
        home: home.display().to_string(),
        configured,
        model: if configured { model } else { None },
        catalog_models,
        key_hint: if configured { read_key(home).map(|key| mask_key(&key)) } else { None },
        cli_path: find_codex_binary().map(|path| path.display().to_string()),
        app_installed: codex_app_installed(),
        credential_store,
    }
}

fn is_configured(doc: &DocumentMut) -> bool {
    doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER_ID)
        && doc
            .get("model_providers")
            .and_then(|providers| providers.get(PROVIDER_ID))
            .is_some()
}

/// 已接入时从配置里读回 Key，用于启动时自动刷新模型列表。
pub fn read_key(home: &Path) -> Option<String> {
    let text = read_optional(&paths(home).config).ok()??;
    let doc = text.parse::<DocumentMut>().ok()?;
    if !is_configured(&doc) {
        return None;
    }
    doc.get("model_providers")?
        .get(PROVIDER_ID)?
        .get("experimental_bearer_token")?
        .as_str()
        .map(str::to_string)
        .filter(|key| !key.trim().is_empty())
}

// ---------- 模型目录 ----------

/// 取 Codex 自带的模型目录做模板：优先用本机装的 codex 现场导出（字段跟着 Codex 版本走），
/// 找不到 codex 或导出失败时用随程序打包的快照（codex-cli 0.174.0）。
pub async fn load_template() -> (Vec<Value>, String) {
    if let Some(binary) = find_codex_binary() {
        match export_template_from_binary(&binary).await {
            Ok(models) if !models.is_empty() => {
                return (models, format!("本机 Codex（{}）", binary.display()));
            }
            Ok(_) => {}
            Err(err) => eprintln!("从本机 codex 导出模型目录失败，改用内置快照：{err:#}"),
        }
    }
    (embedded_template(), "内置快照（codex-cli 0.174.0）".into())
}

pub fn embedded_template() -> Vec<Value> {
    serde_json::from_str::<Value>(EMBEDDED_TEMPLATE)
        .ok()
        .and_then(|catalog| catalog.get("models").and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

async fn export_template_from_binary(binary: &Path) -> anyhow::Result<Vec<Value>> {
    // 用一个干净的临时 CODEX_HOME，避免读到用户现有配置（尤其是已有的 model_catalog_json）。
    let tmp = std::env::temp_dir().join(format!("nonelink-codex-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    std::fs::write(
        tmp.join("config.toml"),
        format!(
            "model_provider = \"{PROVIDER_ID}\"\n\n[model_providers.{PROVIDER_ID}]\nname = \"{PROVIDER_NAME}\"\nbase_url = \"http://127.0.0.1:9/v1\"\nwire_api = \"responses\"\n"
        ),
    )?;
    let mut command = tokio::process::Command::new(binary);
    command
        .args(["debug", "models"])
        .env("CODEX_HOME", &tmp)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW，不弹黑框
    let output = tokio::time::timeout(Duration::from_secs(20), command.output()).await;
    let _ = std::fs::remove_dir_all(&tmp);
    let output = output.context("codex debug models 超时")??;
    if !output.status.success() {
        bail!("codex debug models 退出码 {:?}", output.status.code());
    }
    let catalog: Value = serde_json::from_slice(&output.stdout).context("codex 输出的不是 JSON")?;
    Ok(catalog
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

fn slug_of(entry: &Value) -> &str {
    entry.get("slug").and_then(Value::as_str).unwrap_or_default()
}

/// `gpt-6.2-sol` → (`6`, `sol`)，用于给模板里没有的新模型挑同家族的模板。
fn gpt_family(slug: &str) -> Option<(String, String)> {
    let rest = slug.to_ascii_lowercase().strip_prefix("gpt-")?.to_string();
    let (version, series) = rest.split_once('-').unwrap_or((rest.as_str(), ""));
    let major = version.split('.').next()?.to_string();
    Some((major, series.to_string()))
}

fn borrow_template<'a>(slug: &str, template: &'a [Value]) -> Option<&'a Value> {
    let listed = |entry: &&Value| entry.get("visibility").and_then(Value::as_str) != Some("hide");
    if let Some((major, series)) = gpt_family(slug) {
        let same_major: Vec<&Value> = template
            .iter()
            .filter(listed)
            .filter(|entry| gpt_family(slug_of(entry)).is_some_and(|(m, _)| m == major))
            .collect();
        if let Some(found) = same_major
            .iter()
            .find(|entry| gpt_family(slug_of(entry)).is_some_and(|(_, s)| s == series))
            .or_else(|| same_major.first())
        {
            return Some(found);
        }
    }
    template.iter().find(listed).or_else(|| template.first())
}

/// 按平台返回的模型生成 Codex 模型目录：Codex 认识的模型原样用官方条目，
/// 不认识的借同家族条目改名。只放归给 Codex 的模型（见 `models::classify`）。
pub fn build_catalog(remote_ids: &[String], template: &[Value]) -> Vec<Value> {
    let mut known: Vec<Value> = Vec::new();
    let mut borrowed: Vec<Value> = Vec::new();
    for id in remote_ids.iter().filter(|id| classify(id) == Target::Codex) {
        if let Some(entry) = template.iter().find(|entry| slug_of(entry).eq_ignore_ascii_case(id)) {
            let mut entry = entry.clone();
            entry["slug"] = json!(id);
            known.push(entry);
        } else if let Some(entry) = borrow_template(id, template) {
            let mut entry = entry.clone();
            entry["slug"] = json!(id);
            entry["display_name"] = json!(id);
            entry["description"] = json!("由 NoneLink 提供");
            entry["visibility"] = json!("list");
            entry["upgrade"] = Value::Null;
            entry["availability_nux"] = Value::Null;
            entry["priority"] = json!(1000 + borrowed.len());
            borrowed.push(entry);
        }
    }
    known.sort_by_key(|entry| entry.get("priority").and_then(Value::as_i64).unwrap_or(i64::MAX));
    known.extend(borrowed);
    known
}

/// 默认模型：用户指定的 > 原来在用且仍可用的 > 目录里最后一个可见模型（版本号最高）。
pub fn pick_default(catalog: &[Value], preferred: Option<&str>, current: Option<&str>) -> Option<String> {
    let available = |slug: &str| catalog.iter().any(|entry| slug_of(entry) == slug);
    preferred
        .filter(|slug| available(slug))
        .or_else(|| current.filter(|slug| available(slug)))
        .map(str::to_string)
        .or_else(|| {
            catalog
                .iter()
                .rev()
                .find(|entry| entry.get("visibility").and_then(Value::as_str) != Some("hide"))
                .map(|entry| slug_of(entry).to_string())
        })
}

// ---------- 写入与恢复 ----------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexApplyReport {
    pub config_path: String,
    pub model: String,
    pub models: Vec<String>,
    pub backup_dir: String,
    pub template_source: String,
}

pub fn apply(
    home: &Path,
    key: &str,
    remote_ids: &[String],
    template: &[Value],
    template_source: &str,
    preferred_model: Option<&str>,
) -> anyhow::Result<CodexApplyReport> {
    let key = key.trim();
    if key.is_empty() {
        bail!("Key 不能为空");
    }
    let p = paths(home);
    let original_text = read_optional(&p.config)?.unwrap_or_default();
    let mut doc: DocumentMut = original_text
        .parse()
        .context("现有 config.toml 格式有误，为安全起见没有改动，请先修好或删掉它")?;

    let catalog = build_catalog(remote_ids, template);
    if catalog.is_empty() {
        bail!("这把 Key 没有可在 Codex 里用的模型（需要 GPT 系列）");
    }
    let current_model = doc.get("model").and_then(Item::as_str).map(str::to_string);
    let model = pick_default(&catalog, preferred_model, current_model.as_deref())
        .context("模型目录里没有可选的模型")?;

    std::fs::create_dir_all(home).with_context(|| format!("无法创建 {}", home.display()))?;
    let backup_dir = backup_files(&p.state_dir, &[&p.config, &p.auth])?;

    // 第一次接入时记下原值，供「恢复」使用；之后重复写入不覆盖。
    if !p.state.exists() {
        let root_string = |key: &str| doc.get(key).and_then(Item::as_str).map(str::to_string);
        let state = State {
            original_model_provider: root_string("model_provider"),
            original_model: root_string("model"),
            original_model_catalog_json: root_string("model_catalog_json"),
            original_auth_existed: p.auth.exists(),
            first_applied_at: chrono::Local::now().to_rfc3339(),
        };
        if p.auth.exists() {
            std::fs::copy(&p.auth, &p.original_auth).context("无法保存原来的 auth.json")?;
        }
        atomic_write(&p.state, serde_json::to_string_pretty(&state)?.as_bytes())?;
    }

    let catalog_json = serde_json::to_string(&json!({ "models": catalog }))?;
    atomic_write(&p.catalog, catalog_json.as_bytes())?;

    doc["model_provider"] = value(PROVIDER_ID);
    doc["model"] = value(model.as_str());
    doc["model_catalog_json"] = value(p.catalog.display().to_string());
    let providers = doc
        .entry("model_providers")
        .or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        })
        .as_table_mut()
        .context("config.toml 里的 model_providers 不是表，无法写入")?;
    let provider = providers
        .entry(PROVIDER_ID)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .context("config.toml 里的 model_providers.nonelink 不是表，无法写入")?;
    provider["name"] = value(PROVIDER_NAME);
    provider["base_url"] = value(crate::nonelink::openai_base_url());
    provider["wire_api"] = value("responses");
    provider["experimental_bearer_token"] = value(key);
    // 这几项会和 Bearer Token 冲突或改变鉴权方式，去掉。
    for conflicting in ["env_key", "requires_openai_auth", "auth"] {
        provider.remove(conflicting);
    }

    let auth = json!({ "auth_mode": "apikey", "OPENAI_API_KEY": key });
    atomic_write(&p.auth, serde_json::to_string_pretty(&auth)?.as_bytes())?;
    atomic_write(&p.config, doc.to_string().as_bytes())?;

    Ok(CodexApplyReport {
        config_path: p.config.display().to_string(),
        model,
        models: catalog.iter().map(|entry| slug_of(entry).to_string()).collect(),
        backup_dir: backup_dir.display().to_string(),
        template_source: template_source.to_string(),
    })
}

/// 撤掉 NoneLink 的配置：恢复原来的三个根键和 auth.json，删掉供应商表和模型目录。
pub fn restore(home: &Path) -> anyhow::Result<String> {
    let p = paths(home);
    let state_text = read_optional(&p.state)?.context("没有找到 NoneLink 的写入记录，无需恢复")?;
    let state: State = serde_json::from_str(&state_text).context("写入记录已损坏")?;
    let backup_dir = backup_files(&p.state_dir, &[&p.config, &p.auth])?;

    if let Some(text) = read_optional(&p.config)? {
        let mut doc: DocumentMut = text
            .parse()
            .context("config.toml 格式有误，没有改动；备份在 nonelink/backups 里")?;
        let ours = doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER_ID);
        if ours {
            set_or_remove(&mut doc, "model_provider", state.original_model_provider.as_deref());
            set_or_remove(&mut doc, "model", state.original_model.as_deref());
        }
        let catalog_path = p.catalog.display().to_string();
        if doc.get("model_catalog_json").and_then(Item::as_str) == Some(catalog_path.as_str()) {
            set_or_remove(&mut doc, "model_catalog_json", state.original_model_catalog_json.as_deref());
        }
        if let Some(providers) = doc.get_mut("model_providers").and_then(Item::as_table_mut) {
            providers.remove(PROVIDER_ID);
            if providers.is_empty() {
                doc.remove("model_providers");
            }
        }
        atomic_write(&p.config, doc.to_string().as_bytes())?;
    }

    if p.original_auth.exists() {
        std::fs::copy(&p.original_auth, &p.auth).context("无法恢复原来的 auth.json")?;
        let _ = std::fs::remove_file(&p.original_auth);
    } else if !state.original_auth_existed && p.auth.exists() {
        std::fs::remove_file(&p.auth).context("无法删除 NoneLink 写入的 auth.json")?;
    }
    let _ = std::fs::remove_file(&p.catalog);
    std::fs::remove_file(&p.state).context("无法删除写入记录")?;
    Ok(backup_dir.display().to_string())
}

fn set_or_remove(doc: &mut DocumentMut, key: &str, original: Option<&str>) {
    match original {
        Some(original) => doc[key] = value(original),
        None => {
            doc.remove(key);
        }
    }
}

// ---------- 探测本机安装 ----------

fn binary_name() -> &'static str {
    if cfg!(windows) { "codex.exe" } else { "codex" }
}

/// 找本机的 codex 可执行文件。GUI 程序拿到的 PATH 往往不全，所以除了 PATH 还查常见安装位置。
pub fn find_codex_binary() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|dir| dir.join(binary_name())));
    }
    if let Some(home) = dirs::home_dir() {
        if cfg!(target_os = "macos") {
            for app in [PathBuf::from("/Applications/Codex.app"), home.join("Applications/Codex.app")] {
                candidates.push(app.join("Contents/Resources/codex"));
            }
            candidates.push("/opt/homebrew/bin/codex".into());
            candidates.push("/usr/local/bin/codex".into());
        }
        candidates.push(home.join(".local/bin").join(binary_name()));
        candidates.push(home.join(".cargo/bin").join(binary_name()));
    }
    candidates.into_iter().find(|path| path.is_file())
}

fn codex_app_installed() -> bool {
    if cfg!(target_os = "macos") {
        let home_app = dirs::home_dir().map(|home| home.join("Applications/Codex.app"));
        Path::new("/Applications/Codex.app").exists() || home_app.is_some_and(|app| app.exists())
    } else if cfg!(windows) {
        dirs::data_local_dir().is_some_and(|dir| dir.join("Programs/Codex").exists())
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn catalog_keeps_known_entries_and_borrows_for_new_gpt() {
        let template = embedded_template();
        assert!(!template.is_empty(), "内置模板应能解析");
        let catalog = build_catalog(
            &ids(&["claude-opus-5-5", "gpt-5.6-terra", "gpt-6.2-sol", "gpt-6.9-sol", "Qwen3-Embedding-8B"]),
            &template,
        );
        let slugs: Vec<&str> = catalog.iter().map(slug_of).collect();
        assert_eq!(slugs, vec!["gpt-6.2-sol", "gpt-5.6-terra", "gpt-6.9-sol"]);
        let borrowed = &catalog[2];
        assert_eq!(borrowed["display_name"], "gpt-6.9-sol");
        // 新模型借的是同主版本的模板（base_instructions 会写 GPT-6 而不是 GPT-5）。
        assert!(borrowed.get("base_instructions").is_some());
    }

    #[test]
    fn apply_then_restore_round_trips_user_config() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let original = "model = \"o3\"\n# 用户自己的注释\n\n[mcp_servers.demo]\ncommand = \"demo\"\n";
        std::fs::write(home.join("config.toml"), original).unwrap();
        std::fs::write(home.join("auth.json"), r#"{"auth_mode":"chatgpt","tokens":{}}"#).unwrap();

        let template = embedded_template();
        let report = apply(home, "sk-test-123456789", &ids(&["gpt-6.2-sol", "gpt-5.6-terra"]), &template, "测试", None).unwrap();
        assert_eq!(report.model, "gpt-5.6-terra");
        let config = std::fs::read_to_string(home.join("config.toml")).unwrap();
        assert!(config.contains("model_provider = \"nonelink\""));
        assert!(config.contains("[model_providers.nonelink]"));
        assert!(config.contains("[mcp_servers.demo]"));
        // 根键必须出现在第一个表之前，否则 TOML 会把它们归到表里。
        assert!(config.find("model_catalog_json").unwrap() < config.find("[mcp_servers.demo]").unwrap());
        assert_eq!(read_key(home).as_deref(), Some("sk-test-123456789"));
        let auth: Value = serde_json::from_str(&std::fs::read_to_string(home.join("auth.json")).unwrap()).unwrap();
        assert_eq!(auth["auth_mode"], "apikey");
        assert!(status(home).configured);

        // 再写一次（例如刷新模型），原值记录不能被覆盖。
        apply(home, "sk-test-123456789", &ids(&["gpt-5.6-terra"]), &template, "测试", None).unwrap();

        restore(home).unwrap();
        let restored = std::fs::read_to_string(home.join("config.toml")).unwrap();
        assert_eq!(restored, original);
        let auth = std::fs::read_to_string(home.join("auth.json")).unwrap();
        assert!(auth.contains("chatgpt"));
        assert!(!home.join(CATALOG_FILE).exists());
        assert!(!status(home).configured);
    }

    #[test]
    fn restore_removes_auth_that_did_not_exist_before() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        apply(home, "sk-test-123456789", &ids(&["gpt-6.2-sol"]), &embedded_template(), "测试", Some("gpt-6.2-sol")).unwrap();
        restore(home).unwrap();
        assert!(!home.join("auth.json").exists());
        assert_eq!(std::fs::read_to_string(home.join("config.toml")).unwrap().trim(), "");
    }

    #[test]
    fn refuses_to_touch_broken_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "model = \n[[[").unwrap();
        assert!(apply(dir.path(), "sk-x-123456789", &ids(&["gpt-6.2-sol"]), &embedded_template(), "测试", None).is_err());
        assert_eq!(std::fs::read_to_string(dir.path().join("config.toml")).unwrap(), "model = \n[[[");
    }
}

//! 写入 Claude Code 的用户设置 `~/.claude/settings.json` 的 `env`。
//!
//! - `ANTHROPIC_BASE_URL` / `ANTHROPIC_AUTH_TOKEN`：走 NoneLink，Key 以 `Authorization: Bearer` 发送。
//! - `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`：`/model` 选择器直接从 NoneLink 的
//!   `/v1/models` 拉模型（实测 2.1.332 会请求 `GET /v1/models?limit=1000`）。
//! - `ANTHROPIC_DEFAULT_{OPUS,SONNET,HAIKU,FABLE}_MODEL`：别名指向平台上该系列最新的模型。
//! - 去掉会抢先生效的 `ANTHROPIC_API_KEY` 和顶层 `apiKeyHelper`。
//!
//! 第一次写入前记下这些键的原值，「恢复」时逐个还原，settings.json 里其他设置不动。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::fsutil::{atomic_write, backup_files, mask_key, read_optional};
use crate::models::{CLAUDE_ALIAS_ENVS, claude_alias_models};

const STATE_DIR: &str = "nonelink";
const BASE_URL: &str = "ANTHROPIC_BASE_URL";
const AUTH_TOKEN: &str = "ANTHROPIC_AUTH_TOKEN";
const DISCOVERY: &str = "CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY";
const API_KEY: &str = "ANTHROPIC_API_KEY";
const API_KEY_HELPER: &str = "apiKeyHelper";

pub fn claude_dir() -> anyhow::Result<PathBuf> {
    if let Some(value) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(value));
    }
    Ok(dirs::home_dir().context("找不到用户主目录")?.join(".claude"))
}

/// 我们会改动的 env 键。
fn managed_env_keys() -> Vec<&'static str> {
    let mut keys = vec![BASE_URL, AUTH_TOKEN, DISCOVERY, API_KEY];
    keys.extend(CLAUDE_ALIAS_ENVS.iter().map(|(_, env)| *env));
    keys
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    /// env 键 → 原值（None 表示原来没有）。
    original_env: BTreeMap<String, Option<Value>>,
    original_api_key_helper: Option<Value>,
    original_file_existed: bool,
    first_applied_at: String,
}

struct Paths {
    settings: PathBuf,
    state_dir: PathBuf,
    state: PathBuf,
}

fn paths(dir: &Path) -> Paths {
    let state_dir = dir.join(STATE_DIR);
    Paths { settings: dir.join("settings.json"), state: state_dir.join("state.json"), state_dir }
}

fn read_settings(path: &Path) -> anyhow::Result<Map<String, Value>> {
    match read_optional(path)? {
        None => Ok(Map::new()),
        Some(text) if text.trim().is_empty() => Ok(Map::new()),
        Some(text) => match serde_json::from_str::<Value>(&text)
            .context("现有 settings.json 不是合法 JSON，为安全起见没有改动")?
        {
            Value::Object(map) => Ok(map),
            _ => bail!("现有 settings.json 不是 JSON 对象，为安全起见没有改动"),
        },
    }
}

fn env_str<'a>(settings: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    settings.get("env")?.get(key)?.as_str()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeStatus {
    pub settings_path: String,
    pub configured: bool,
    pub key_hint: Option<String>,
    pub aliases: BTreeMap<String, String>,
    pub cli_path: Option<String>,
}

pub fn status(dir: &Path) -> ClaudeStatus {
    let p = paths(dir);
    let settings = read_settings(&p.settings).unwrap_or_default();
    let configured = env_str(&settings, BASE_URL) == Some(crate::nonelink::base_url().as_str());
    let aliases = CLAUDE_ALIAS_ENVS
        .iter()
        .filter_map(|(alias, env)| env_str(&settings, env).map(|model| (alias.to_string(), model.to_string())))
        .collect();
    ClaudeStatus {
        settings_path: p.settings.display().to_string(),
        configured,
        key_hint: if configured { env_str(&settings, AUTH_TOKEN).map(mask_key) } else { None },
        aliases: if configured { aliases } else { BTreeMap::new() },
        cli_path: find_claude_binary().map(|path| path.display().to_string()),
    }
}

pub fn read_key(dir: &Path) -> Option<String> {
    let settings = read_settings(&paths(dir).settings).ok()?;
    if env_str(&settings, BASE_URL) != Some(crate::nonelink::base_url().as_str()) {
        return None;
    }
    env_str(&settings, AUTH_TOKEN).map(str::to_string).filter(|key| !key.trim().is_empty())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeApplyReport {
    pub settings_path: String,
    pub aliases: BTreeMap<String, String>,
    pub models: Vec<String>,
    pub backup_dir: String,
}

pub fn apply(dir: &Path, key: &str, remote_ids: &[String]) -> anyhow::Result<ClaudeApplyReport> {
    let key = key.trim();
    if key.is_empty() {
        bail!("Key 不能为空");
    }
    let claude_ids = crate::models::ids_for(remote_ids, crate::models::Target::Claude);
    if claude_ids.is_empty() {
        bail!("这把 Key 没有可在 Claude Code 里用的模型（需要 Claude 系列）");
    }
    let p = paths(dir);
    let mut settings = read_settings(&p.settings)?;
    std::fs::create_dir_all(dir).with_context(|| format!("无法创建 {}", dir.display()))?;
    let backup_dir = backup_files(&p.state_dir, &[&p.settings])?;

    if !p.state.exists() {
        let env = settings.get("env").and_then(Value::as_object);
        let state = State {
            original_env: managed_env_keys()
                .into_iter()
                .map(|key| (key.to_string(), env.and_then(|env| env.get(key)).cloned()))
                .collect(),
            original_api_key_helper: settings.get(API_KEY_HELPER).cloned(),
            original_file_existed: p.settings.exists(),
            first_applied_at: chrono::Local::now().to_rfc3339(),
        };
        atomic_write(&p.state, serde_json::to_string_pretty(&state)?.as_bytes())?;
    }

    let env = settings
        .entry("env")
        .or_insert_with(|| Value::Object(Map::new()));
    if !env.is_object() {
        bail!("settings.json 里的 env 不是对象，为安全起见没有改动");
    }
    let env = env.as_object_mut().expect("刚检查过是对象");
    env.insert(BASE_URL.into(), json!(crate::nonelink::base_url()));
    env.insert(AUTH_TOKEN.into(), json!(key));
    env.insert(DISCOVERY.into(), json!("1"));
    env.remove(API_KEY);
    let mut aliases = BTreeMap::new();
    for (env_key, model) in claude_alias_models(&claude_ids) {
        match model {
            Some(model) => {
                env.insert(env_key.into(), json!(model));
                if let Some((alias, _)) = CLAUDE_ALIAS_ENVS.iter().find(|(_, e)| *e == env_key) {
                    aliases.insert(alias.to_string(), model);
                }
            }
            None => {
                env.remove(env_key);
            }
        }
    }
    settings.remove(API_KEY_HELPER);

    let text = serde_json::to_string_pretty(&Value::Object(settings))? + "\n";
    atomic_write(&p.settings, text.as_bytes())?;
    Ok(ClaudeApplyReport {
        settings_path: p.settings.display().to_string(),
        aliases,
        models: claude_ids,
        backup_dir: backup_dir.display().to_string(),
    })
}

pub fn restore(dir: &Path) -> anyhow::Result<String> {
    let p = paths(dir);
    let state_text = read_optional(&p.state)?.context("没有找到 NoneLink 的写入记录，无需恢复")?;
    let state: State = serde_json::from_str(&state_text).context("写入记录已损坏")?;
    let backup_dir = backup_files(&p.state_dir, &[&p.settings])?;
    let mut settings = read_settings(&p.settings)?;

    if let Some(env) = settings.get_mut("env").and_then(Value::as_object_mut) {
        for (key, original) in &state.original_env {
            match original {
                Some(original) => {
                    env.insert(key.clone(), original.clone());
                }
                None => {
                    env.remove(key);
                }
            }
        }
        if env.is_empty() {
            settings.remove("env");
        }
    }
    if let Some(helper) = state.original_api_key_helper {
        settings.insert(API_KEY_HELPER.into(), helper);
    }

    if settings.is_empty() && !state.original_file_existed {
        let _ = std::fs::remove_file(&p.settings);
    } else {
        let text = serde_json::to_string_pretty(&Value::Object(settings))? + "\n";
        atomic_write(&p.settings, text.as_bytes())?;
    }
    std::fs::remove_file(&p.state).context("无法删除写入记录")?;
    Ok(backup_dir.display().to_string())
}

pub fn find_claude_binary() -> Option<PathBuf> {
    let name = if cfg!(windows) { "claude.exe" } else { "claude" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|dir| dir.join(name)));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local/bin").join(name));
        candidates.push(home.join(".claude/local").join(name));
        if cfg!(target_os = "macos") {
            candidates.push("/opt/homebrew/bin/claude".into());
            candidates.push("/usr/local/bin/claude".into());
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn apply_then_restore_keeps_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let original = json!({
            "permissions": {"allow": ["Bash(ls)"]},
            "env": {"ANTHROPIC_API_KEY": "sk-ant-old", "MY_VAR": "1"},
            "apiKeyHelper": "echo old"
        });
        std::fs::write(dir.path().join("settings.json"), serde_json::to_string_pretty(&original).unwrap()).unwrap();

        let report = apply(dir.path(), "sk-nl-123456789", &ids(&["gpt-6.2-sol", "claude-opus-5-5", "claude-sonnet-5-5"])).unwrap();
        assert_eq!(report.aliases.get("opus").map(String::as_str), Some("claude-opus-5-5"));
        let written: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!(written["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-nl-123456789");
        assert_eq!(written["env"]["CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY"], "1");
        assert_eq!(written["env"]["MY_VAR"], "1");
        assert!(written["env"].get("ANTHROPIC_API_KEY").is_none());
        assert!(written.get("apiKeyHelper").is_none());
        assert_eq!(written["permissions"], original["permissions"]);
        assert_eq!(read_key(dir.path()).as_deref(), Some("sk-nl-123456789"));

        apply(dir.path(), "sk-nl-123456789", &ids(&["claude-opus-5-5"])).unwrap();
        restore(dir.path()).unwrap();
        let restored: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!(restored, original);
    }

    #[test]
    fn restore_deletes_file_we_created() {
        let dir = tempfile::tempdir().unwrap();
        apply(dir.path(), "sk-nl-123456789", &ids(&["claude-haiku-5-5"])).unwrap();
        restore(dir.path()).unwrap();
        assert!(!dir.path().join("settings.json").exists());
    }

    #[test]
    fn refuses_broken_json() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), "{ broken").unwrap();
        assert!(apply(dir.path(), "sk-nl-123456789", &ids(&["claude-opus-5-5"])).is_err());
        assert_eq!(std::fs::read_to_string(dir.path().join("settings.json")).unwrap(), "{ broken");
    }

    #[test]
    fn rejects_key_without_claude_models() {
        let dir = tempfile::tempdir().unwrap();
        assert!(apply(dir.path(), "sk-nl-123456789", &ids(&["gpt-6.2-sol"])).is_err());
        assert!(!dir.path().join("settings.json").exists());
    }
}

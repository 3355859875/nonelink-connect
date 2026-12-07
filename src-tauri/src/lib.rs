mod account_store;
mod billing;
mod claude;
mod codex;
mod fsutil;
mod models;
mod newapi_account;
mod nonelink;

use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDto {
    base_url: String,
    codex: codex::CodexStatus,
    claude: claude::ClaudeStatus,
}

#[tauri::command]
fn get_status() -> Result<StatusDto, String> {
    Ok(StatusDto {
        base_url: nonelink::base_url(),
        codex: codex::status(&codex::codex_home().map_err(err)?),
        claude: claude::status(&claude::claude_dir().map_err(err)?),
    })
}

#[tauri::command]
async fn fetch_models(key: String) -> Result<Vec<models::ModelInfo>, String> {
    let ids = nonelink::fetch_model_ids(&key).await?;
    Ok(models::describe(&ids))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyRequest {
    key: String,
    codex: bool,
    claude: bool,
    codex_model: Option<String>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct ApplyDto {
    codex: Option<codex::CodexApplyReport>,
    claude: Option<claude::ClaudeApplyReport>,
    /// 某一边失败不影响另一边，错误分别放这里。
    codex_error: Option<String>,
    claude_error: Option<String>,
}

#[tauri::command]
async fn apply(request: ApplyRequest) -> Result<ApplyDto, String> {
    if !request.codex && !request.claude {
        return Err("请至少选择一个要接入的工具".into());
    }
    let ids = nonelink::fetch_model_ids(&request.key).await?;
    let mut result = ApplyDto::default();
    if request.codex {
        let (template, source) = codex::load_template().await;
        match codex::codex_home().and_then(|home| {
            codex::apply(&home, &request.key, &ids, &template, &source, request.codex_model.as_deref())
        }) {
            Ok(report) => result.codex = Some(report),
            Err(e) => result.codex_error = Some(err(e)),
        }
    }
    if request.claude {
        match claude::claude_dir().and_then(|dir| claude::apply(&dir, &request.key, &ids)) {
            Ok(report) => result.claude = Some(report),
            Err(e) => result.claude_error = Some(err(e)),
        }
    }
    Ok(result)
}

/// 启动时调用：已接入的工具用配置里现有的 Key 重新拉模型列表并更新。
/// Codex 保留当前选中的模型（仍可用时）。没有接入任何工具时什么也不做。
#[tauri::command]
async fn refresh() -> Result<ApplyDto, String> {
    let codex_home = codex::codex_home().map_err(err)?;
    let claude_dir = claude::claude_dir().map_err(err)?;
    let codex_key = codex::read_key(&codex_home);
    let claude_key = claude::read_key(&claude_dir);
    let mut result = ApplyDto::default();
    if let Some(key) = codex_key {
        match nonelink::fetch_model_ids(&key).await {
            Ok(ids) => {
                let (template, source) = codex::load_template().await;
                match codex::apply(&codex_home, &key, &ids, &template, &source, None) {
                    Ok(report) => result.codex = Some(report),
                    Err(e) => result.codex_error = Some(err(e)),
                }
            }
            Err(e) => result.codex_error = Some(e),
        }
    }
    if let Some(key) = claude_key {
        match nonelink::fetch_model_ids(&key).await {
            Ok(ids) => match claude::apply(&claude_dir, &key, &ids) {
                Ok(report) => result.claude = Some(report),
                Err(e) => result.claude_error = Some(err(e)),
            },
            Err(e) => result.claude_error = Some(e),
        }
    }
    Ok(result)
}

#[tauri::command]
fn restore(target: String) -> Result<String, String> {
    match target.as_str() {
        "codex" => codex::restore(&codex::codex_home().map_err(err)?).map_err(err),
        "claude" => claude::restore(&claude::claude_dir().map_err(err)?).map_err(err),
        other => Err(format!("未知的工具：{other}")),
    }
}

/// 用 Key 查询额度与到期时间。`key` 为空时用已接入工具配置里的 Key（先 Codex 后 Claude Code）。
#[tauri::command]
async fn key_usage(key: Option<String>) -> Result<billing::KeyUsage, String> {
    let key = match key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        Some(k) => k,
        None => configured_key().ok_or("还没有 Key：先在「接入设置」里填一把")?,
    };
    billing::fetch_key_usage(&nonelink::base_url(), &key).await
}

fn configured_key() -> Option<String> {
    codex::codex_home()
        .ok()
        .and_then(|home| codex::read_key(&home))
        .or_else(|| claude::claude_dir().ok().and_then(|dir| claude::read_key(&dir)))
}

/// 查询订阅与钱包。令牌和用户 ID 都给了就用给的，成功后记住；都没给就用记住的。
#[tauri::command]
async fn get_account(token: Option<String>, user_id: Option<String>) -> Result<newapi_account::AccountInfo, String> {
    let given = match (token.filter(|t| !t.trim().is_empty()), user_id.filter(|u| !u.trim().is_empty())) {
        (Some(token), Some(user_id)) => Some(account_store::AccountCreds {
            token: token.trim().to_string(),
            user_id: user_id.trim().to_string(),
        }),
        _ => None,
    };
    let creds = given.clone().or_else(account_store::load).ok_or("还没有填写访问令牌和用户 ID")?;
    let info = newapi_account::fetch_account(&nonelink::base_url(), &creds.token, &creds.user_id).await?;
    if let Some(creds) = given {
        account_store::save(&creds).map_err(err)?;
    }
    Ok(info)
}

#[tauri::command]
fn saved_account() -> Option<account_store::SavedCreds> {
    account_store::saved()
}

#[tauri::command]
fn forget_account() -> Result<(), String> {
    account_store::clear().map_err(err)
}

fn err(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![get_status, fetch_models, apply, refresh, restore, key_usage, get_account, saved_account, forget_account])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// 端到端检查用：把配置写进 `NONELINK_E2E_CODEX_HOME` / `NONELINK_E2E_CLAUDE_DIR`，
/// 再用真实的 codex / claude 去读。需要先起模拟服务并设 `NONELINK_BASE_URL`。
/// 运行：`cargo test e2e_write_configs -- --ignored --nocapture`
#[cfg(test)]
mod e2e {
    #[test]
    #[ignore]
    fn e2e_write_configs() {
        let codex_home = std::path::PathBuf::from(std::env::var("NONELINK_E2E_CODEX_HOME").unwrap());
        let claude_dir = std::path::PathBuf::from(std::env::var("NONELINK_E2E_CLAUDE_DIR").unwrap());
        let key = "sk-e2e-0123456789";
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let ids = crate::nonelink::fetch_model_ids(key).await.unwrap();
            println!("models: {ids:?}");
            let (template, source) = crate::codex::load_template().await;
            println!("template: {source} ({} entries)", template.len());
            let report = crate::codex::apply(&codex_home, key, &ids, &template, &source, None).unwrap();
            println!("codex: model={} models={:?}", report.model, report.models);
            let report = crate::claude::apply(&claude_dir, key, &ids).unwrap();
            println!("claude: aliases={:?}", report.aliases);
        });
    }
}

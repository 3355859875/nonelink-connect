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

#[tauri::command]
async fn get_account(token: String, user_id: String) -> Result<newapi_account::AccountInfo, String> {
    newapi_account::fetch_account(&nonelink::base_url(), &token, &user_id).await
}

#[tauri::command]
async fn verify_account_token(token: String, user_id: String) -> Result<String, String> {
    newapi_account::verify_token(&nonelink::base_url(), &token, &user_id).await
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
        .invoke_handler(tauri::generate_handler![get_status, fetch_models, apply, refresh, restore, get_account, verify_account_token])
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

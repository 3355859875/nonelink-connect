//! NoneLink 平台接口。目前只用 `GET /v1/models`：既验证 Key，又拿到这把 Key 能用的模型。

use serde_json::Value;

/// 国内站。测试时可用环境变量 `NONELINK_BASE_URL` 指到本地模拟服务。
pub const DEFAULT_BASE_URL: &str = "https://nonelink.top";

pub fn base_url() -> String {
    std::env::var("NONELINK_BASE_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

/// OpenAI 兼容接口的根地址（Codex 用）。
pub fn openai_base_url() -> String {
    format!("{}/v1", base_url())
}

pub async fn fetch_model_ids(key: &str) -> Result<Vec<String>, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("请先填写 Key".into());
    }
    let client = reqwest::Client::builder()
        .user_agent(concat!("NoneLink-Client/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|err| format!("无法创建网络客户端：{err}"))?;
    let url = format!("{}/models", openai_base_url());
    let response = client
        .get(&url)
        .bearer_auth(key)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|err| format!("连不上 NoneLink（{}）：{err}", base_url()))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err("Key 无效、已过期或已被禁用，请到 NoneLink 控制台核对".into());
    }
    if !status.is_success() {
        return Err(format!("NoneLink 返回 HTTP {}：{}", status.as_u16(), upstream_message(&body)));
    }
    let payload: Value =
        serde_json::from_str(&body).map_err(|_| "NoneLink 返回的模型列表不是 JSON".to_string())?;
    let ids = parse_model_ids(&payload);
    if ids.is_empty() {
        return Err("这把 Key 没有可用的模型，请检查 Key 所在分组".into());
    }
    Ok(ids)
}

/// 兼容 OpenAI（`data[].id`）和少数网关的 `models[].id` 写法，去重并保留原顺序。
pub fn parse_model_ids(payload: &Value) -> Vec<String> {
    let list = payload
        .get("data")
        .or_else(|| payload.get("models"))
        .and_then(Value::as_array);
    let mut ids: Vec<String> = Vec::new();
    for item in list.into_iter().flatten() {
        let id = item
            .get("id")
            .or_else(|| item.get("slug"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        if !id.is_empty() && !ids.iter().any(|seen| seen == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

fn upstream_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .or_else(|| value.get("message"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_openai_model_list_and_dedups() {
        let payload = json!({"object": "list", "data": [{"id": "gpt-6.2-sol"}, {"id": "claude-opus-5-5"}, {"id": "gpt-6.2-sol"}]});
        assert_eq!(parse_model_ids(&payload), vec!["gpt-6.2-sol", "claude-opus-5-5"]);
    }

    #[test]
    fn extracts_new_api_error_message() {
        let body = r#"{"error":{"message":"Invalid token","type":"new_api_error"}}"#;
        assert_eq!(upstream_message(body), "Invalid token");
    }
}

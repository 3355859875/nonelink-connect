//! 查询用户账户：余额、订阅状态、订阅剩余配额与重置时间。
//!
//! 用到三个接口（均需 `Authorization: Bearer <token>` + `New-Api-User: <uid>`）：
//! - `GET /api/user/self`：钱包余额（`quota` 点数，500000 点 = 1 USD）
//! - `GET /api/subscription/self`：当前订阅列表（配额、起止时间、下次重置时间）
//! - `GET /api/subscription/plans`：套餐元数据（名称、周期），用 `plan_id` 对应

use serde::{Deserialize, Serialize};
use serde_json::Value;

const QUOTA_PER_USD: f64 = 500_000.0;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub display_name: String,
    pub wallet_quota: f64,
    pub wallet_used: f64,
    /// 换算后的余额，格式如「¥9940.20」或「$9940.20」
    pub wallet_display: String,
    pub subscriptions: Vec<SubscriptionInfo>,
    /// 有活跃订阅时为 false，意味着消耗的是钱包余额
    pub wallet_first: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionInfo {
    pub plan_name: String,
    pub status: String,
    pub amount_total: f64,
    pub amount_used: f64,
    pub amount_remaining: f64,
    /// 格式化后的「xxx / xxx」，单位与 wallet_display 一致
    pub amount_display: String,
    pub start_time: i64,
    pub end_time: i64,
    /// 到期还剩多少天
    pub days_remaining: i64,
    pub last_reset_time: i64,
    pub next_reset_time: i64,
    /// 离下次重置还有多少小时
    pub hours_to_reset: i64,
    /// 重置周期描述，如「每周」「每月」
    pub reset_period_display: String,
}

fn build_client(base_url: &str) -> Result<(reqwest::Client, String), String> {
    let root = base_url.trim().trim_end_matches('/').to_string();
    let client = reqwest::Client::builder()
        .user_agent(concat!("NoneLink-Client/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| format!("无法创建网络客户端：{e}"))?;
    Ok((client, root))
}

async fn get_json(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    user_id: &str,
) -> Result<Value, String> {
    let resp = client
        .get(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("New-Api-User", user_id)
        .send()
        .await
        .map_err(|e| format!("请求失败：{e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err("令牌无效或已过期，请到「个人设置 → 安全设置 → 系统访问令牌」重新生成".into());
    }
    if !status.is_success() {
        return Err(format!("HTTP {}：{}", status.as_u16(), body.chars().take(200).collect::<String>()));
    }
    serde_json::from_str(&body).map_err(|_| format!("返回的不是 JSON：{}", body.chars().take(200).collect::<String>()))
}

pub async fn fetch_account(
    base_url: &str,
    token: &str,
    user_id: &str,
) -> Result<AccountInfo, String> {
    let token = token.trim();
    let user_id = user_id.trim();
    if token.is_empty() { return Err("令牌不能为空".into()); }
    if user_id.is_empty() { return Err("用户 ID 不能为空".into()); }
    let (client, root) = build_client(base_url)?;

    // 1. 钱包余额
    let user_json = get_json(&client, &format!("{root}/api/user/self"), token, user_id).await?;
    let user = user_json.get("data").ok_or("返回数据格式错误")?;
    let wallet_quota = user.get("quota").and_then(Value::as_f64).unwrap_or(0.0);
    let wallet_used = user.get("used_quota").and_then(Value::as_f64).unwrap_or(0.0);
    let display_name = user.get("display_name").and_then(Value::as_str).unwrap_or("用户").to_string();

    // 2. 订阅列表
    let sub_json = get_json(&client, &format!("{root}/api/subscription/self"), token, user_id).await?;
    let sub_data = sub_json.get("data").cloned().unwrap_or(Value::Null);
    let raw_subs = sub_data.get("subscriptions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let billing_pref = sub_data.get("billing_preference")
        .and_then(Value::as_str)
        .unwrap_or("wallet_first");
    let wallet_first = billing_pref == "wallet_first"
        || raw_subs.iter().all(|s| {
            s.get("subscription").and_then(|s| s.get("status")).and_then(Value::as_str) != Some("active")
        });

    // 3. 套餐名称（失败不影响主流程）
    let plans_json = get_json(&client, &format!("{root}/api/subscription/plans"), token, user_id).await.ok();
    let plans: std::collections::HashMap<i64, String> = plans_json
        .as_ref()
        .and_then(|j| j.get("data"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter().filter_map(|item| {
                let plan = item.get("plan")?;
                let id = plan.get("id")?.as_i64()?;
                let title = plan.get("title")?.as_str()?.to_string();
                Some((id, title))
            }).collect()
        })
        .unwrap_or_default();

    // 换算显示（NoneLink 是美元，quota_per_unit = 500000）
    let fmt_usd = |q: f64| format!("${:.2}", q / QUOTA_PER_USD);

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let subscriptions = raw_subs.iter().filter_map(|item| {
        let s = item.get("subscription")?;
        let plan_id = s.get("plan_id")?.as_i64().unwrap_or(0);
        let plan_name = plans.get(&plan_id).cloned().unwrap_or_else(|| format!("套餐 {plan_id}"));
        let status = s.get("status")?.as_str().unwrap_or("unknown").to_string();
        let amount_total = s.get("amount_total")?.as_f64().unwrap_or(0.0);
        let amount_used = s.get("amount_used")?.as_f64().unwrap_or(0.0);
        let amount_remaining = (amount_total - amount_used).max(0.0);
        let end_time = s.get("end_time")?.as_i64().unwrap_or(0);
        let next_reset_time = s.get("next_reset_time")?.as_i64().unwrap_or(0);
        let last_reset_time = s.get("last_reset_time")?.as_i64().unwrap_or(0);
        let start_time = s.get("start_time")?.as_i64().unwrap_or(0);
        let days_remaining = ((end_time - now) / 86400).max(0);
        let hours_to_reset = ((next_reset_time - now) / 3600).max(0);
        let reset_period_display = plans_json.as_ref()
            .and_then(|j| j.get("data"))
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().find(|item| item.get("plan").and_then(|p| p.get("id")).and_then(Value::as_i64) == Some(plan_id)))
            .and_then(|item| item.get("plan"))
            .and_then(|p| p.get("quota_reset_period"))
            .and_then(Value::as_str)
            .map(|p| match p { "weekly" => "每周", "monthly" => "每月", "daily" => "每天", _ => p })
            .unwrap_or("每周")
            .to_string();
        Some(SubscriptionInfo {
            plan_name,
            status,
            amount_total,
            amount_used,
            amount_remaining,
            amount_display: format!("{} / {}", fmt_usd(amount_remaining), fmt_usd(amount_total)),
            start_time,
            end_time,
            days_remaining,
            last_reset_time,
            next_reset_time,
            hours_to_reset,
            reset_period_display,
        })
    }).collect();

    Ok(AccountInfo {
        display_name,
        wallet_quota,
        wallet_used,
        wallet_display: fmt_usd(wallet_quota),
        subscriptions,
        wallet_first,
    })
}

/// 验证令牌是否有效（只拉 /api/user/self），比 fetch_account 快。
pub async fn verify_token(base_url: &str, token: &str, user_id: &str) -> Result<String, String> {
    let (client, root) = build_client(base_url)?;
    let json = get_json(&client, &format!("{root}/api/user/self"), token.trim(), user_id.trim()).await?;
    json.get("data")
        .and_then(|d| d.get("display_name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "返回数据格式错误".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_quota() {
        let q = 4_970_100_000f64;
        let s = format!("${:.2}", q / QUOTA_PER_USD);
        assert_eq!(s, "$9940.20");
    }
}

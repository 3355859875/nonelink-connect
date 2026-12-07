//! 只凭一把 API Key（`sk-…`）能查到的额度信息，以及站点的金额显示方式。
//!
//! 用到的接口（new-api v1.0.0-rc.52，nonelink.top 实测存在）：
//! - `GET /api/status`（公开）：`quota_per_unit`、`quota_display_type`（USD / CNY / TOKENS / CUSTOM）、汇率。
//! - `GET /api/usage/token/`（`Authorization: Bearer <Key>`）：这把 Key 的名称、额度、是否无限、到期时间；
//!   令牌开了「允许查询用户额度」时还会带 `user_quota`（账户钱包余额）。
//! - `GET /v1/dashboard/billing/subscription` + `/usage`（同样用 Key）：站点关闭「令牌统计」时返回的是账户钱包，
//!   用来在没有 `user_quota` 时兜底推算余额。拿 Key 查不到订阅，订阅要用访问令牌（见 `newapi_account.rs`）。

use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;

/// 站点的金额显示方式。`quota` 是平台内部点数。
#[derive(Debug, Clone, PartialEq)]
pub struct Currency {
    pub per_unit: f64,
    pub kind: CurrencyKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CurrencyKind {
    Usd,
    /// 符号与「1 美元 = rate 单位」
    Money { symbol: String, rate: f64 },
    Tokens,
}

impl Default for Currency {
    fn default() -> Self {
        Self { per_unit: 500_000.0, kind: CurrencyKind::Usd }
    }
}

impl Currency {
    pub fn from_status(data: &Value) -> Self {
        let per_unit = data
            .get("quota_per_unit")
            .and_then(Value::as_f64)
            .filter(|v| *v > 0.0)
            .unwrap_or(500_000.0);
        let num = |key: &str| data.get(key).and_then(Value::as_f64).filter(|v| *v > 0.0).unwrap_or(1.0);
        let display_type = data.get("quota_display_type").and_then(Value::as_str).unwrap_or("");
        let in_currency = data.get("display_in_currency").and_then(Value::as_bool).unwrap_or(true);
        let kind = match display_type.to_ascii_uppercase().as_str() {
            "CNY" => CurrencyKind::Money { symbol: "¥".into(), rate: num("usd_exchange_rate") },
            "TOKENS" => CurrencyKind::Tokens,
            "CUSTOM" => CurrencyKind::Money {
                symbol: data
                    .get("custom_currency_symbol")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("¤")
                    .to_string(),
                rate: num("custom_currency_exchange_rate"),
            },
            "USD" => CurrencyKind::Usd,
            _ if !in_currency => CurrencyKind::Tokens,
            _ => CurrencyKind::Usd,
        };
        Self { per_unit, kind }
    }

    /// 点数 → 「¥12.34」「$12.34」「12,345 点」
    pub fn format(&self, quota: f64) -> String {
        match &self.kind {
            CurrencyKind::Usd => format!("${:.2}", quota / self.per_unit),
            CurrencyKind::Money { symbol, rate } => format!("{symbol}{:.2}", quota / self.per_unit * rate),
            CurrencyKind::Tokens => format!("{} 点", group_thousands(quota.round() as i64)),
        }
    }

    /// `/v1/dashboard/billing/*` 返回的金额（new-api 已按显示方式换算：CNY 乘汇率、TOKENS 不换算、其余按美元）→ 点数
    fn billing_amount_to_quota(&self, amount: f64) -> f64 {
        match &self.kind {
            CurrencyKind::Tokens => amount,
            CurrencyKind::Money { symbol, rate } if symbol == "¥" => amount / rate * self.per_unit,
            _ => amount * self.per_unit,
        }
    }
}

fn group_thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

static CURRENCY: Mutex<Option<(String, Currency)>> = Mutex::new(None);

/// 读站点显示方式；同一地址只请求一次。失败时按美元显示，不影响主流程。
pub async fn site_currency(client: &reqwest::Client, root: &str) -> Currency {
    if let Some((cached_root, currency)) = CURRENCY.lock().ok().and_then(|g| g.clone()) {
        if cached_root == root {
            return currency;
        }
    }
    let fetched = async {
        let resp = client.get(format!("{root}/api/status")).send().await.ok()?;
        let json: Value = resp.json().await.ok()?;
        Some(Currency::from_status(json.get("data")?))
    }
    .await;
    match fetched {
        Some(currency) => {
            if let Ok(mut guard) = CURRENCY.lock() {
                *guard = Some((root.to_string(), currency.clone()));
            }
            currency
        }
        None => Currency::default(),
    }
}

pub fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("NoneLink-Client/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| format!("无法创建网络客户端：{e}"))
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Wallet {
    pub quota: f64,
    pub display: String,
    /// `token`：Key 开了「允许查询用户额度」；`billing`：OpenAI 兼容账单接口推算
    pub source: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyUsage {
    pub name: String,
    pub key_hint: String,
    pub unlimited: bool,
    pub granted_display: String,
    pub used_display: String,
    pub available_display: String,
    /// 已用比例 0–100；无限额时为 0
    pub used_percent: f64,
    /// 0 表示永不过期
    pub expires_at: i64,
    pub expired: bool,
    /// 额度用完（有限额且剩余 ≤ 0）
    pub exhausted: bool,
    pub days_left: Option<i64>,
    /// 开了模型限制时列出允许的模型，否则为空
    pub model_limits: Vec<String>,
    pub wallet: Option<Wallet>,
}

/// 把 `/api/usage/token/` 的 `data` 解析成 KeyUsage（不含兜底钱包）。
pub fn parse_key_usage(data: &Value, key: &str, currency: &Currency, now: i64) -> KeyUsage {
    let num = |k: &str| data.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let unlimited = data.get("unlimited_quota").and_then(Value::as_bool).unwrap_or(false);
    let granted = num("total_granted");
    let used = num("total_used");
    let available = num("total_available");
    let expires_at = data.get("expires_at").and_then(Value::as_i64).unwrap_or(0).max(0);
    let expired = expires_at > 0 && expires_at <= now;
    let days_left = (expires_at > 0).then(|| ((expires_at - now) as f64 / 86400.0).ceil().max(0.0) as i64);
    let limits_enabled = data.get("model_limits_enabled").and_then(Value::as_bool).unwrap_or(false);
    let mut model_limits: Vec<String> = if limits_enabled {
        match data.get("model_limits") {
            Some(Value::Object(map)) => map.iter().filter(|(_, v)| v.as_bool() != Some(false)).map(|(k, _)| k.clone()).collect(),
            Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            _ => vec![],
        }
    } else {
        vec![]
    };
    model_limits.sort();
    let wallet = data.get("user_quota").and_then(|u| u.get("total_available")).and_then(Value::as_f64).map(|q| Wallet {
        quota: q,
        display: currency.format(q),
        source: "token".into(),
    });
    let used_percent = if unlimited || granted <= 0.0 { 0.0 } else { (used / granted * 100.0).clamp(0.0, 100.0) };
    KeyUsage {
        name: data.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        key_hint: crate::fsutil::mask_key(key),
        unlimited,
        granted_display: currency.format(granted),
        used_display: currency.format(used),
        available_display: currency.format(available),
        used_percent,
        expires_at,
        expired,
        exhausted: !unlimited && available <= 0.0,
        days_left,
        model_limits,
        wallet,
    }
}

/// 用 Key 查询额度与到期时间；能拿到账户余额时一并返回。
pub async fn fetch_key_usage(base_url: &str, key: &str) -> Result<KeyUsage, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("还没有 Key：先在「接入设置」里填一把".into());
    }
    let root = base_url.trim().trim_end_matches('/').to_string();
    let client = http_client()?;
    let currency = site_currency(&client, &root).await;

    let resp = client
        .get(format!("{root}/api/usage/token/"))
        .bearer_auth(key)
        .send()
        .await
        .map_err(|e| format!("连不上 NoneLink（{root}）：{e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Key 无效或已被删除，请到 NoneLink 控制台核对".into());
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err("这把 Key 设置了 IP 白名单，当前网络不在白名单内，无法查询".into());
    }
    let json: Value = serde_json::from_str(&body)
        .map_err(|_| format!("NoneLink 返回 HTTP {}，内容不是 JSON", status.as_u16()))?;
    if !status.is_success() || json.get("data").is_none() {
        let msg = json.get("message").and_then(Value::as_str).unwrap_or("未知错误");
        return Err(format!("查询 Key 额度失败：{msg}"));
    }
    let mut usage = parse_key_usage(&json["data"], key, &currency, now_secs());

    // 没有 user_quota 时，尝试用 OpenAI 兼容账单接口推算钱包余额。
    // 只对无限额 Key 有意义：站点开着「令牌统计」时无限额 Key 的上限固定是 1e8，可据此判断拿到的是不是钱包。
    if usage.wallet.is_none() && usage.unlimited {
        usage.wallet = billing_wallet(&client, &root, key, &currency).await;
    }
    Ok(usage)
}

async fn billing_wallet(client: &reqwest::Client, root: &str, key: &str, currency: &Currency) -> Option<Wallet> {
    let get = |path: &str| {
        let url = format!("{root}{path}");
        async move {
            let resp = client.get(url).bearer_auth(key).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            resp.json::<Value>().await.ok()
        }
    };
    let sub = get("/v1/dashboard/billing/subscription").await?;
    let hard = sub.get("hard_limit_usd").and_then(Value::as_f64)?;
    if hard >= 99_999_999.0 {
        return None; // 令牌统计模式：拿到的是 Key 自己的无限额度，不是钱包
    }
    let usage = get("/v1/dashboard/billing/usage").await?;
    let used = usage.get("total_usage").and_then(Value::as_f64)? / 100.0;
    let quota = currency.billing_amount_to_quota((hard - used).max(0.0));
    Some(Wallet { quota, display: currency.format(quota), source: "billing".into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn currency_from_status() {
        let cny = Currency::from_status(&json!({"quota_per_unit": 500000, "quota_display_type": "CNY", "usd_exchange_rate": 7.2}));
        assert_eq!(cny.format(500_000.0), "¥7.20");
        let usd = Currency::from_status(&json!({"quota_display_type": "USD"}));
        assert_eq!(usd.format(4_970_100_000.0), "$9940.20");
        let tokens = Currency::from_status(&json!({"quota_display_type": "TOKENS"}));
        assert_eq!(tokens.format(1_234_567.0), "1,234,567 点");
        let custom = Currency::from_status(&json!({"quota_display_type": "CUSTOM", "custom_currency_symbol": "€", "custom_currency_exchange_rate": 0.5}));
        assert_eq!(custom.format(1_000_000.0), "€1.00");
    }

    #[test]
    fn billing_amount_round_trip() {
        let cny = Currency::from_status(&json!({"quota_display_type": "CNY", "usd_exchange_rate": 7.0}));
        assert!((cny.billing_amount_to_quota(7.0) - 500_000.0).abs() < 1e-6);
        let usd = Currency::default();
        assert!((usd.billing_amount_to_quota(2.0) - 1_000_000.0).abs() < 1e-6);
    }

    #[test]
    fn parse_unlimited_never_expires() {
        let data = json!({
            "name": "默认", "total_granted": 0, "total_used": 123, "total_available": -123,
            "unlimited_quota": true, "model_limits": {}, "model_limits_enabled": false, "expires_at": 0
        });
        let u = parse_key_usage(&data, "sk-abcdefghijkl", &Currency::default(), 1_000);
        assert!(u.unlimited && !u.expired && !u.exhausted);
        assert_eq!(u.days_left, None);
        assert!(u.wallet.is_none());
        assert_eq!(u.key_hint, "sk-a…ijkl");
    }

    #[test]
    fn parse_limited_with_expiry_and_wallet() {
        let now = 1_000_000;
        let data = json!({
            "name": "测试", "total_granted": 1_000_000, "total_used": 250_000, "total_available": 750_000,
            "unlimited_quota": false, "model_limits": {"gpt-5": true, "claude-x": true}, "model_limits_enabled": true,
            "expires_at": now + 86400 * 2 + 10,
            "user_quota": {"total_available": 5_000_000, "total_used": 1}
        });
        let u = parse_key_usage(&data, "sk-abcdefghijkl", &Currency::default(), now);
        assert_eq!(u.available_display, "$1.50");
        assert_eq!(u.used_percent, 25.0);
        assert_eq!(u.days_left, Some(3));
        assert_eq!(u.model_limits, vec!["claude-x", "gpt-5"]);
        assert_eq!(u.wallet.unwrap().display, "$10.00");
    }

    #[test]
    fn parse_expired_and_exhausted() {
        let data = json!({"unlimited_quota": false, "total_granted": 10, "total_used": 10, "total_available": 0, "expires_at": 500});
        let u = parse_key_usage(&data, "sk-x", &Currency::default(), 1_000);
        assert!(u.expired && u.exhausted);
        assert_eq!(u.days_left, Some(0));
    }

    /// 连真实站点：无效 Key 的报错文案、站点货币。运行：`cargo test live_ -- --ignored`
    #[test]
    #[ignore]
    fn live_invalid_key_and_currency() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let root = crate::nonelink::base_url();
            let currency = site_currency(&http_client().unwrap(), &root).await;
            println!("currency: {currency:?}");
            let err = fetch_key_usage(&root, "sk-invalid-for-test").await.unwrap_err();
            println!("error: {err}");
            assert!(err.contains("无效"));
        });
    }

    /// 本地模拟服务：无限额 Key 没有 user_quota 时用账单接口推算钱包。
    /// 先起模拟服务，再 `NONELINK_BASE_URL=http://127.0.0.1:18767 cargo test mock_ -- --ignored`
    #[test]
    #[ignore]
    fn mock_billing_wallet_fallback() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let u = fetch_key_usage(&crate::nonelink::base_url(), "sk-good").await.unwrap();
            println!("{u:?}");
            assert!(u.unlimited);
            assert_eq!(u.used_display, "¥7.48");
            let w = u.wallet.unwrap();
            assert_eq!((w.display.as_str(), w.source.as_str()), ("¥12.50", "billing"));
        });
    }
}

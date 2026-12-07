//! 记住「订阅查询」用的访问令牌和用户 ID，下次打开自动查询。
//!
//! 位置：`<系统配置目录>/top.nonelink.client/account.json`（macOS 是 `~/Library/Application Support/...`，
//! Windows 是 `%APPDATA%\...`）；测试时可用环境变量 `NONELINK_APP_DIR` 指到别处。
//! 只存在本机，Unix 上权限设为 0600。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountCreds {
    pub token: String,
    pub user_id: String,
}

/// 给前端看的：不回传令牌原文。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCreds {
    pub user_id: String,
    pub token_hint: String,
}

pub fn app_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("NONELINK_APP_DIR").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let base = dirs::config_dir().ok_or_else(|| anyhow::anyhow!("找不到系统配置目录"))?;
    Ok(base.join("top.nonelink.client"))
}

fn creds_path() -> anyhow::Result<PathBuf> {
    Ok(app_dir()?.join("account.json"))
}

pub fn load() -> Option<AccountCreds> {
    let text = std::fs::read_to_string(creds_path().ok()?).ok()?;
    serde_json::from_str::<AccountCreds>(&text)
        .ok()
        .filter(|c| !c.token.trim().is_empty() && !c.user_id.trim().is_empty())
}

pub fn save(creds: &AccountCreds) -> anyhow::Result<()> {
    let path = creds_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::fsutil::atomic_write(&path, serde_json::to_string_pretty(creds)?.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn clear() -> anyhow::Result<()> {
    let path = creds_path()?;
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub fn saved() -> Option<SavedCreds> {
    load().map(|c| SavedCreds { token_hint: crate::fsutil::mask_key(&c.token), user_id: c.user_id })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_clear() {
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: 单个测试内设置，本模块其他测试不读这个变量
        unsafe { std::env::set_var("NONELINK_APP_DIR", dir.path()) };
        assert!(load().is_none());
        let creds = AccountCreds { token: "nap_0123456789".into(), user_id: "62".into() };
        save(&creds).unwrap();
        assert_eq!(load(), Some(creds));
        assert_eq!(saved().unwrap().token_hint, "nap_…6789");
        clear().unwrap();
        assert!(load().is_none());
        unsafe { std::env::remove_var("NONELINK_APP_DIR") };
    }
}

//! 文件读写小工具：原子写入、带时间戳的备份目录、隐藏 Key。

use std::path::{Path, PathBuf};

use anyhow::Context;

/// 先写临时文件再改名，避免写到一半时被 Codex / Claude Code 读到半截内容。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path.parent().context("目标路径没有上级目录")?;
    std::fs::create_dir_all(parent).with_context(|| format!("无法创建目录 {}", parent.display()))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("目标文件名无效")?;
    let tmp = parent.join(format!(".{file_name}.nonelink-tmp"));
    std::fs::write(&tmp, bytes).with_context(|| format!("无法写入 {}", tmp.display()))?;
    restrict_permissions(&tmp);
    std::fs::rename(&tmp, path).with_context(|| format!("无法替换 {}", path.display()))?;
    Ok(())
}

/// 含 Key 的文件只让当前用户读写（Windows 上用户目录本身已隔离，不处理）。
#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

pub fn read_optional(path: &Path) -> anyhow::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("无法读取 {}", path.display())),
    }
}

/// 在 `<state_dir>/backups/<时间戳>/` 下备份给定文件（不存在的跳过），返回备份目录。
pub fn backup_files(state_dir: &Path, files: &[&Path]) -> anyhow::Result<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f").to_string();
    let dir = state_dir.join("backups").join(stamp);
    std::fs::create_dir_all(&dir).with_context(|| format!("无法创建备份目录 {}", dir.display()))?;
    for file in files {
        if file.exists() {
            let name = file.file_name().context("备份文件名无效")?;
            std::fs::copy(file, dir.join(name))
                .with_context(|| format!("无法备份 {}", file.display()))?;
        }
    }
    prune_backups(&state_dir.join("backups"), KEEP_BACKUPS);
    Ok(dir)
}

/// 每次启动自动同步模型也会备份一次，只保留最近这么多份。
/// 第一次接入前的原始配置另存在 state 里，不受影响。
const KEEP_BACKUPS: usize = 30;

fn prune_backups(root: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    // 目录名是时间戳，字典序即时间序。
    dirs.sort();
    let excess = dirs.len().saturating_sub(keep);
    for old in dirs.into_iter().take(excess) {
        let _ = std::fs::remove_dir_all(old);
    }
}

/// 只显示 Key 的前后几位，例如 `sk-a…9f3c`。
pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.len() <= 8 {
        return "****".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_key_hides_middle() {
        assert_eq!(mask_key("sk-abcdefgh12345678"), "sk-a…5678");
        assert_eq!(mask_key("short"), "****");
    }

    #[test]
    fn backups_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        std::fs::write(&file, "x").unwrap();
        for _ in 0..(KEEP_BACKUPS + 5) {
            backup_files(dir.path(), &[&file]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(std::fs::read_dir(dir.path().join("backups")).unwrap().count(), KEEP_BACKUPS);
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b.json");
        atomic_write(&path, b"1").unwrap();
        atomic_write(&path, b"2").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "2");
    }
}

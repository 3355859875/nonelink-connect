//! 把平台返回的模型分给 Codex / Claude Code，并为 Claude Code 的 opus/sonnet/haiku 别名挑最新可用的模型。

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Codex,
    Claude,
    /// 图像、向量、重排序等非对话模型，以及暂不接入的其他厂商模型。
    Other,
}

const NON_CHAT_MARKERS: &[&str] = &[
    "image", "embedding", "rerank", "tts", "whisper", "dall-e", "sora", "veo", "seedance",
    "midjourney", "suno", "audio", "moderation", "transcribe",
];

pub fn classify(id: &str) -> Target {
    let lower = id.trim().to_ascii_lowercase();
    if NON_CHAT_MARKERS.iter().any(|marker| lower.contains(marker)) {
        return Target::Other;
    }
    if lower.starts_with("claude") {
        return Target::Claude;
    }
    let o_series = lower.len() > 1
        && lower.starts_with('o')
        && lower[1..].chars().next().is_some_and(|c| c.is_ascii_digit());
    if lower.starts_with("gpt-") || lower.starts_with("codex-") || o_series {
        return Target::Codex;
    }
    Target::Other
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub target: Target,
}

pub fn describe(ids: &[String]) -> Vec<ModelInfo> {
    ids.iter()
        .map(|id| ModelInfo { id: id.clone(), target: classify(id) })
        .collect()
}

pub fn ids_for(ids: &[String], target: Target) -> Vec<String> {
    ids.iter().filter(|id| classify(id) == target).cloned().collect()
}

/// Claude Code 别名 → 环境变量。
pub const CLAUDE_ALIAS_ENVS: &[(&str, &str)] = &[
    ("opus", "ANTHROPIC_DEFAULT_OPUS_MODEL"),
    ("sonnet", "ANTHROPIC_DEFAULT_SONNET_MODEL"),
    ("haiku", "ANTHROPIC_DEFAULT_HAIKU_MODEL"),
    ("fable", "ANTHROPIC_DEFAULT_FABLE_MODEL"),
];

/// 每个别名挑版本号最高的模型。只认 `claude-<系列>-<数字>…` 这种纯版本号的名字，
/// 带 `-thinking` 之类后缀的变体不参与，免得别名指到特殊变体上。
pub fn claude_alias_models(ids: &[String]) -> Vec<(&'static str, Option<String>)> {
    CLAUDE_ALIAS_ENVS
        .iter()
        .map(|(family, env)| {
            let best = ids
                .iter()
                .filter_map(|id| claude_version(id, family).map(|version| (version, id)))
                .max_by(|a, b| a.0.cmp(&b.0))
                .map(|(_, id)| id.clone());
            (*env, best)
        })
        .collect()
}

/// 返回 (版本号各段, 日期) 用于比较；不是该系列的纯版本号名字返回 None。
fn claude_version(id: &str, family: &str) -> Option<(Vec<u32>, u32)> {
    let lower = id.trim().to_ascii_lowercase();
    let mut tokens = lower.split('-');
    if tokens.next()? != "claude" {
        return None;
    }
    let mut has_family = false;
    let mut version = Vec::new();
    let mut date = 0;
    for token in tokens {
        if token == family {
            has_family = true;
        } else if token.len() == 8 && token.chars().all(|c| c.is_ascii_digit()) {
            date = token.parse().ok()?;
        } else if !token.is_empty() && token.chars().all(|c| c.is_ascii_digit()) {
            version.push(token.parse().ok()?);
        } else {
            return None;
        }
    }
    (has_family && !version.is_empty()).then_some((version, date))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn classifies_platform_models() {
        assert_eq!(classify("gpt-6.2-sol"), Target::Codex);
        assert_eq!(classify("codex-auto-review"), Target::Codex);
        assert_eq!(classify("o4-mini"), Target::Codex);
        assert_eq!(classify("claude-opus-5-5"), Target::Claude);
        assert_eq!(classify("gpt-image-2.5-flare"), Target::Other);
        assert_eq!(classify("Qwen3-Embedding-8B"), Target::Other);
        assert_eq!(classify("deepseek-v4.1-flash"), Target::Other);
        assert_eq!(classify("ollama"), Target::Other);
    }

    #[test]
    fn picks_latest_plain_version_per_alias() {
        let list = ids(&[
            "claude-opus-5",
            "claude-opus-5-5",
            "claude-opus-5-5-thinking",
            "claude-sonnet-5",
            "claude-3-5-sonnet-20241022",
            "claude-haiku-5-5",
            "gpt-6.2-sol",
        ]);
        let picked: Vec<_> = claude_alias_models(&list);
        assert_eq!(picked[0], ("ANTHROPIC_DEFAULT_OPUS_MODEL", Some("claude-opus-5-5".into())));
        assert_eq!(picked[1], ("ANTHROPIC_DEFAULT_SONNET_MODEL", Some("claude-sonnet-5".into())));
        assert_eq!(picked[2], ("ANTHROPIC_DEFAULT_HAIKU_MODEL", Some("claude-haiku-5-5".into())));
        assert_eq!(picked[3], ("ANTHROPIC_DEFAULT_FABLE_MODEL", None));
    }
}

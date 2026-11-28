//! 設定ファイル（TOML）の読み込み。
//!
//! 既定パス: `$HOME/.config/code-archive-util/config.toml`（`--config` で上書き可能）。
//! ファイルが無い場合は組み込み定義のみで動作する。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::rules::{Category, Pattern, TargetRule};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// 追加の削除ルール（`[[rules]]`）
    #[serde(default)]
    pub rules: Vec<ExtraRule>,
    /// 無効化するルールの表記（例: `["target", "*.pyc"]`）
    #[serde(default)]
    pub disable: Vec<String>,
    /// 既定で無効のルールを有効化する表記（例: `["build", "dist"]`）
    #[serde(default)]
    pub enable: Vec<String>,
    /// 追加で保護する名前（完全一致）
    #[serde(default)]
    pub protect: Vec<String>,
    /// エージェントの一時ファイルのパス（`[[agents]]`）
    #[serde(default)]
    pub agents: Vec<Agent>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtraRule {
    pub category: Category,
    #[serde(default)]
    pub ecosystem: Option<Category>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub suffix: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl ExtraRule {
    pub fn to_rule(&self) -> Result<TargetRule> {
        if self.category == Category::Agent {
            bail!(
                "[[rules]] では category = \"Agent\" は指定できません（[[agents]] を使用してください）"
            );
        }
        let pattern = match (&self.name, &self.suffix, &self.prefix) {
            (Some(name), None, None) => Pattern::name(name),
            (None, Some(suffix), None) => Pattern::suffix(suffix),
            (None, None, Some(prefix)) => Pattern::prefix(prefix),
            _ => bail!(
                "[[rules]] (category = {:?}) は name / suffix / prefix のいずれか1つを指定してください",
                self.category
            ),
        };
        Ok(TargetRule {
            category: self.category,
            ecosystem: self.ecosystem,
            pattern,
            default_enabled: self.enabled,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub name: String,
    /// 対象パス（`~/` で始めるとホームディレクトリを基準に展開）
    pub paths: Vec<String>,
}

impl Config {
    /// 組み込みエージェントに、設定の同名エージェントを上書きまたは追加した一覧
    pub fn agents(&self) -> Vec<Agent> {
        let mut agents = default_agents();
        for user in &self.agents {
            match agents.iter_mut().find(|agent| agent.name == user.name) {
                Some(existing) => *existing = user.clone(),
                None => agents.push(user.clone()),
            }
        }
        agents
    }

    /// 有効なエージェントの対象パス（展開済み、重複なし）
    pub fn agent_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = Vec::new();
        for path in self.agents().iter().flat_map(|agent| agent.paths.iter()) {
            if let Some(expanded) = expand_home(path).filter(|p| !paths.contains(p)) {
                paths.push(expanded);
            }
        }
        paths
    }
}

/// 組み込みのエージェント候補。いずれも再生成可能なキャッシュ・ログ類に限定する。
/// 会話履歴や設定（例: `~/.claude/projects`）は含めない。
fn default_agents() -> Vec<Agent> {
    fn agent(name: &str, paths: &[&str]) -> Agent {
        Agent {
            name: name.to_string(),
            paths: paths.iter().map(|p| p.to_string()).collect(),
        }
    }
    vec![
        agent(
            "Claude Code",
            &[
                "~/.claude/cache",
                "~/.claude/debug",
                "~/.claude/paste-cache",
                "~/.claude/shell-snapshots",
            ],
        ),
        agent("Gemini CLI", &["~/.gemini/tmp"]),
        agent("IBM Bob", &["~/.bob/logs"]),
    ]
}

fn expand_home(path: &str) -> Option<PathBuf> {
    match path.strip_prefix("~/") {
        Some(rest) => env::var_os("HOME").map(|home| PathBuf::from(home).join(rest)),
        None => Some(PathBuf::from(path)),
    }
}

fn default_path() -> Option<PathBuf> {
    env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("code-archive-util")
            .join("config.toml")
    })
}

/// 設定を読み込む。`explicit` 指定時はファイルが必須、未指定時は既定パスがあれば読む。
pub fn load(explicit: Option<&Path>) -> Result<Config> {
    let path = match explicit {
        Some(path) => path.to_path_buf(),
        None => match default_path() {
            Some(path) if path.exists() => path,
            _ => return Ok(Config::default()),
        },
    };
    let text = fs::read_to_string(&path)
        .with_context(|| format!("設定ファイルを読み込めません: {}", path.display()))?;
    toml::from_str(&text)
        .with_context(|| format!("設定ファイルの形式が不正です: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::RuleSet;

    fn parse(text: &str) -> Config {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn disable_and_enable_change_builtin_rules() {
        let config = parse(
            r#"
            disable = ["target"]
            enable = ["build"]
            "#,
        );
        let rules = RuleSet::from_config(&config).unwrap();
        let categories: std::collections::BTreeSet<Category> =
            [Category::Rust, Category::Java].into_iter().collect();
        assert!(rules.find_rule("target", &categories, true).is_none());
        assert!(rules.find_rule("build", &categories, false).is_some());
    }

    #[test]
    fn extra_rule_requires_exactly_one_pattern() {
        let ok = parse(
            r#"
            [[rules]]
            category = "General"
            suffix = ".tmp"
            "#,
        );
        assert!(RuleSet::from_config(&ok).is_ok());

        let bad = parse(
            r#"
            [[rules]]
            category = "General"
            name = "a"
            suffix = ".tmp"
            "#,
        );
        assert!(RuleSet::from_config(&bad).is_err());
    }

    #[test]
    fn protect_adds_names() {
        let config = parse(r#"protect = ["secrets"]"#);
        let rules = RuleSet::from_config(&config).unwrap();
        assert!(rules.is_protected("secrets"));
        assert!(rules.is_protected(".git"));
    }

    #[test]
    fn user_agent_overrides_builtin_with_same_name() {
        let config = parse(
            r#"
            [[agents]]
            name = "IBM Bob"
            paths = ["/tmp/bob-cache"]
            "#,
        );
        let agents = config.agents();
        let bob = agents.iter().find(|a| a.name == "IBM Bob").unwrap();
        assert_eq!(bob.paths, vec!["/tmp/bob-cache".to_string()]);
        assert!(agents.iter().any(|a| a.name == "Claude Code"));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(toml::from_str::<Config>(r#"unknown = 1"#).is_err());
    }
}

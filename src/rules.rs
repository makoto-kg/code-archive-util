//! 削除ルール・プロジェクトマーカー・保護リストの定義と判定。
//! 組み込み定義に設定ファイル（config.rs）の内容を反映した `RuleSet` を走査・アーカイブで使用する。

use std::collections::BTreeSet;

use anyhow::Result;
use serde::Deserialize;

use crate::config::Config;

/// 中間ファイル・依存・出力のカテゴリ（プロジェクト種別を兼ねる）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum Category {
    Java,
    Python,
    NodeJs,
    Rust,
    Terraform,
    Godot,
    Test,
    General,
    Agent,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Java => "Java",
            Category::Python => "Python",
            Category::NodeJs => "Node.js",
            Category::Rust => "Rust",
            Category::Terraform => "Terraform",
            Category::Godot => "Godot",
            Category::Test => "テスト成果物",
            Category::General => "汎用",
            Category::Agent => "エージェント",
        }
    }
}

/// ファイル名・ディレクトリ名に対するパターン
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    /// 名前が完全一致する（例: `target`）
    Name(String),
    /// 名前が接尾辞で終わる（例: `*.pyc` は `Suffix(".pyc")`）
    Suffix(String),
    /// 名前が接頭辞で始まる（例: `.env.*` は `Prefix(".env.")`）
    Prefix(String),
}

impl Pattern {
    pub fn name(value: &str) -> Self {
        Pattern::Name(value.to_string())
    }

    pub fn suffix(value: &str) -> Self {
        Pattern::Suffix(value.to_string())
    }

    pub fn prefix(value: &str) -> Self {
        Pattern::Prefix(value.to_string())
    }

    pub fn matches(&self, name: &str) -> bool {
        match self {
            Pattern::Name(n) => name == n.as_str(),
            Pattern::Suffix(s) => name.ends_with(s.as_str()),
            Pattern::Prefix(p) => name.starts_with(p.as_str()),
        }
    }

    /// 設定ファイルで指定する表記（例: "target", "*.pyc", ".env.*"）
    pub fn describe(&self) -> String {
        match self {
            Pattern::Name(n) => n.clone(),
            Pattern::Suffix(s) => format!("*{s}"),
            Pattern::Prefix(p) => format!("{p}*"),
        }
    }
}

/// 削除候補の判定ルール
#[derive(Debug, Clone)]
pub struct TargetRule {
    pub category: Category,
    /// 対象が属するプロジェクト種別。None の場合は任意のプロジェクト内で有効
    pub ecosystem: Option<Category>,
    pub pattern: Pattern,
    /// 既定で削除候補に含めるか（false は --include-optional または設定の enable 指定時のみ）
    pub default_enabled: bool,
}

impl TargetRule {
    pub fn is_enabled(&self, include_optional: bool) -> bool {
        self.default_enabled || include_optional
    }

    pub fn applies_to(&self, categories: &BTreeSet<Category>) -> bool {
        self.ecosystem.is_none_or(|eco| categories.contains(&eco))
    }
}

/// 実行時に使用するルール一式（組み込み定義 + 設定ファイル）
#[derive(Debug, Clone)]
pub struct RuleSet {
    targets: Vec<TargetRule>,
    markers: Vec<(Category, Pattern)>,
    protected: Vec<Pattern>,
}

impl RuleSet {
    pub fn builtin() -> Self {
        Self {
            targets: builtin_targets(),
            markers: builtin_markers(),
            protected: builtin_protected(),
        }
    }

    /// 組み込み定義に設定ファイルの内容を反映する。
    /// 保護対象は追加のみ可能で、組み込みの保護を緩める設定はできない。
    pub fn from_config(config: &Config) -> Result<Self> {
        let mut set = Self::builtin();
        set.targets
            .retain(|rule| !config.disable.contains(&rule.pattern.describe()));
        for rule in &mut set.targets {
            if config.enable.contains(&rule.pattern.describe()) {
                rule.default_enabled = true;
            }
        }
        for extra in &config.rules {
            set.targets.push(extra.to_rule()?);
        }
        for name in &config.protect {
            set.protected.push(Pattern::name(name));
        }
        Ok(set)
    }

    pub fn is_target_name(&self, name: &str) -> bool {
        self.targets.iter().any(|rule| rule.pattern.matches(name))
    }

    pub fn marker_category(&self, name: &str) -> Option<Category> {
        self.markers
            .iter()
            .find(|(_, pattern)| pattern.matches(name))
            .map(|(category, _)| *category)
    }

    pub fn is_protected(&self, name: &str) -> bool {
        self.protected.iter().any(|pattern| pattern.matches(name))
    }

    /// プロジェクト種別とオプション指定から、名前に対応する有効なルールを返す
    pub fn find_rule(
        &self,
        name: &str,
        categories: &BTreeSet<Category>,
        include_optional: bool,
    ) -> Option<&TargetRule> {
        self.targets.iter().find(|rule| {
            rule.pattern.matches(name)
                && rule.is_enabled(include_optional)
                && rule.applies_to(categories)
        })
    }
}

fn rule(
    category: Category,
    ecosystem: Option<Category>,
    pattern: Pattern,
    default_enabled: bool,
) -> TargetRule {
    TargetRule {
        category,
        ecosystem,
        pattern,
        default_enabled,
    }
}

fn builtin_markers() -> Vec<(Category, Pattern)> {
    vec![
        (Category::Java, Pattern::name("pom.xml")),
        (Category::Java, Pattern::name("build.gradle")),
        (Category::Java, Pattern::name("build.gradle.kts")),
        (Category::Python, Pattern::name("pyproject.toml")),
        (Category::Python, Pattern::name("requirements.txt")),
        (Category::Python, Pattern::name("setup.py")),
        (Category::Python, Pattern::name("Pipfile")),
        (Category::NodeJs, Pattern::name("package.json")),
        (Category::Rust, Pattern::name("Cargo.toml")),
        (Category::Terraform, Pattern::suffix(".tf")),
        (Category::Godot, Pattern::name("project.godot")),
    ]
}

/// 削除候補のルール一覧（default_enabled=false は「注意が必要なもの」）
fn builtin_targets() -> Vec<TargetRule> {
    use Category::*;
    let java = Some(Java);
    let python = Some(Python);
    let node = Some(NodeJs);
    vec![
        // Java
        rule(Java, java, Pattern::name("target"), true),
        rule(Java, java, Pattern::name("build"), false),
        rule(Java, java, Pattern::name(".gradle"), true),
        rule(Java, java, Pattern::name("out"), true),
        rule(Java, java, Pattern::suffix(".class"), true),
        // Python
        rule(Python, python, Pattern::name("__pycache__"), true),
        rule(Python, python, Pattern::suffix(".pyc"), true),
        rule(Python, python, Pattern::name(".venv"), false),
        rule(Python, python, Pattern::name("venv"), false),
        rule(Python, python, Pattern::name(".pytest_cache"), true),
        rule(Python, python, Pattern::name(".mypy_cache"), true),
        rule(Python, python, Pattern::name(".ruff_cache"), true),
        rule(Python, python, Pattern::name(".tox"), true),
        rule(Python, python, Pattern::suffix(".egg-info"), true),
        rule(Python, python, Pattern::name("htmlcov"), true),
        rule(Python, python, Pattern::name(".coverage"), true),
        // Node.js
        rule(NodeJs, node, Pattern::name("node_modules"), false),
        rule(NodeJs, node, Pattern::name("dist"), false),
        rule(NodeJs, node, Pattern::name(".next"), true),
        rule(NodeJs, node, Pattern::name(".nuxt"), true),
        rule(NodeJs, node, Pattern::name(".svelte-kit"), true),
        rule(NodeJs, node, Pattern::name(".turbo"), true),
        rule(NodeJs, node, Pattern::name(".parcel-cache"), true),
        rule(NodeJs, node, Pattern::name("coverage"), true),
        // Rust
        rule(Rust, Some(Rust), Pattern::name("target"), true),
        // Terraform
        rule(
            Terraform,
            Some(Terraform),
            Pattern::name(".terraform"),
            true,
        ),
        // Godot（Godot 4 のみ。bin / obj は C# のビルド出力）
        rule(Godot, Some(Godot), Pattern::name(".godot"), true),
        rule(Godot, Some(Godot), Pattern::name("bin"), false),
        rule(Godot, Some(Godot), Pattern::name("obj"), false),
        rule(Godot, Some(Godot), Pattern::name("export"), false),
        // テスト成果物・汎用（任意のプロジェクト内で有効）
        rule(Test, None, Pattern::name("test-results"), true),
        rule(Test, None, Pattern::name("playwright-report"), true),
        rule(General, None, Pattern::suffix(".log"), true),
        rule(General, None, Pattern::name(".DS_Store"), true),
        rule(General, None, Pattern::name("Thumbs.db"), true),
    ]
}

/// 削除・アーカイブから常に除外する保護対象（設定では追加のみ可能）
fn builtin_protected() -> Vec<Pattern> {
    vec![
        Pattern::name(".git"),
        Pattern::name(".claude"),
        Pattern::name(".env"),
        Pattern::prefix(".env."),
        Pattern::name("CLAUDE.md"),
        Pattern::name("AGENTS.md"),
        Pattern::name("package-lock.json"),
        Pattern::name("yarn.lock"),
        Pattern::name("pnpm-lock.yaml"),
        Pattern::name("Cargo.lock"),
        Pattern::name("poetry.lock"),
        Pattern::name("uv.lock"),
        Pattern::name("Pipfile.lock"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_of(categories: &[Category]) -> BTreeSet<Category> {
        categories.iter().copied().collect()
    }

    #[test]
    fn protected_names_are_detected() {
        let rules = RuleSet::builtin();
        for name in [
            ".git",
            ".env",
            ".env.local",
            "Cargo.lock",
            "CLAUDE.md",
            ".claude",
        ] {
            assert!(rules.is_protected(name), "{name} は保護対象のはず");
        }
        assert!(!rules.is_protected("src"));
    }

    #[test]
    fn caution_rules_are_disabled_by_default() {
        let rules = RuleSet::builtin();
        let build = rules.find_rule("build", &set_of(&[Category::Java]), false);
        assert!(build.is_none());
        let build = rules.find_rule("build", &set_of(&[Category::Java]), true);
        assert!(build.is_some());
    }

    #[test]
    fn ecosystem_rules_require_matching_project() {
        let rules = RuleSet::builtin();
        assert!(
            rules
                .find_rule("target", &set_of(&[Category::Python]), true)
                .is_none()
        );
        let found = rules.find_rule("target", &set_of(&[Category::Rust]), false);
        assert_eq!(found.map(|r| r.category), Some(Category::Rust));
    }

    #[test]
    fn godot_cache_requires_godot_project() {
        let rules = RuleSet::builtin();
        assert!(
            rules
                .find_rule(".godot", &set_of(&[Category::Python]), true)
                .is_none()
        );
        let found = rules.find_rule(".godot", &set_of(&[Category::Godot]), false);
        assert_eq!(found.map(|r| r.category), Some(Category::Godot));
        assert_eq!(
            rules.marker_category("project.godot"),
            Some(Category::Godot)
        );
    }

    #[test]
    fn godot_optional_rules_are_disabled_by_default() {
        let rules = RuleSet::builtin();
        let godot = set_of(&[Category::Godot]);
        for name in ["bin", "obj", "export"] {
            assert!(rules.find_rule(name, &godot, false).is_none());
            assert!(rules.find_rule(name, &godot, true).is_some());
        }
    }
}

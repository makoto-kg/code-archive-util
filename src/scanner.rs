//! 基準フォルダを走査し、プロジェクト検出と削減見込みの集計を行う。
//! このモジュールはファイルシステムを変更しない（読み取り専用）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use walkdir::WalkDir;

use crate::rules::{Category, RuleSet};

#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// 既定で無効のルール（build/, dist/ 等）も対象にする
    pub include_optional: bool,
    /// エージェントの一時ファイルのパス（空の場合は走査しない）
    pub agent_paths: Vec<PathBuf>,
}

/// 削除候補の1件（ディレクトリまたはファイル）
#[derive(Debug)]
pub struct Finding {
    pub category: Category,
    /// 所属するプロジェクトルート（エージェントの場合は対象パス自身）
    pub project: PathBuf,
    pub path: PathBuf,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub base: PathBuf,
    /// 保護対象を除いた走査範囲の総ファイル数（エージェント対象を含む）
    pub total_files: u64,
    /// 保護対象を除いた走査範囲の総サイズ（論理サイズ、エージェント対象を含む）
    pub total_bytes: u64,
    /// 検出したプロジェクト（ルートパス → 該当する種別）
    pub projects: BTreeMap<PathBuf, BTreeSet<Category>>,
    pub findings: Vec<Finding>,
    /// 読み取りに失敗した件数（権限不足など）
    pub errors: u64,
}

pub fn scan(
    base: &Path,
    rules: &RuleSet,
    opts: &ScanOptions,
    mut on_progress: impl FnMut(u64),
) -> Result<ScanReport> {
    let base = base
        .canonicalize()
        .with_context(|| format!("基準フォルダにアクセスできません: {}", base.display()))?;
    let mut report = ScanReport {
        base: base.clone(),
        ..Default::default()
    };

    // 削除候補の名前に一致したエントリ。配下へは降りず、サイズは後段で計測する。
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut visited: u64 = 0;

    // エージェント対象は走査せず、後段で必ず計測する（保護ディレクトリ配下にあっても計上されるように）
    let agent_set: BTreeSet<PathBuf> = opts
        .agent_paths
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .collect();

    let mut walker = WalkDir::new(&base).into_iter();
    while let Some(next) = walker.next() {
        let entry = match next {
            Ok(entry) => entry,
            Err(_) => {
                report.errors += 1;
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }

        if agent_set.contains(entry.path()) {
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
            }
            continue;
        }

        let name = entry.file_name().to_string_lossy().into_owned();
        if rules.is_protected(&name) {
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
            }
            continue;
        }

        visited += 1;
        if visited.is_multiple_of(1000) {
            on_progress(visited);
        }

        if rules.is_target_name(&name) {
            candidates.push(entry.path().to_path_buf());
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
            }
            continue;
        }

        if entry.file_type().is_file() {
            if let (Some(category), Some(parent)) =
                (rules.marker_category(&name), entry.path().parent())
            {
                report
                    .projects
                    .entry(parent.to_path_buf())
                    .or_default()
                    .insert(category);
            }
            match entry.metadata() {
                Ok(meta) => {
                    report.total_files += 1;
                    report.total_bytes += meta.len();
                }
                Err(_) => report.errors += 1,
            }
        }
    }

    for path in candidates {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (files, bytes) = measure(&path, rules, &mut report.errors);
        report.total_files += files;
        report.total_bytes += bytes;

        let Some((project, categories)) = nearest_project(&path, &report.projects) else {
            continue;
        };
        let Some(rule) = rules.find_rule(&name, categories, opts.include_optional) else {
            continue;
        };

        report.findings.push(Finding {
            category: rule.category,
            project: project.clone(),
            path,
            files,
            bytes,
        });
    }

    for agent_path in &agent_set {
        let (files, bytes) = measure(agent_path, rules, &mut report.errors);
        report.total_files += files;
        report.total_bytes += bytes;
        report.findings.push(Finding {
            category: Category::Agent,
            project: agent_path.clone(),
            path: agent_path.clone(),
            files,
            bytes,
        });
    }

    Ok(report)
}

/// 対象パス（ファイルまたはディレクトリ）の件数と論理サイズを計測する。
/// 保護対象は計測から除外する。
fn measure(path: &Path, rules: &RuleSet, errors: &mut u64) -> (u64, u64) {
    let mut files = 0;
    let mut bytes = 0;
    let walker = WalkDir::new(path).into_iter().filter_entry(|entry| {
        entry.depth() == 0 || !rules.is_protected(&entry.file_name().to_string_lossy())
    });
    for entry in walker {
        match entry {
            Ok(entry) if entry.file_type().is_file() => match entry.metadata() {
                Ok(meta) => {
                    files += 1;
                    bytes += meta.len();
                }
                Err(_) => *errors += 1,
            },
            Ok(_) => {}
            Err(_) => *errors += 1,
        }
    }
    (files, bytes)
}

/// パスを含む最も深いプロジェクトルートを返す
fn nearest_project<'a>(
    path: &Path,
    projects: &'a BTreeMap<PathBuf, BTreeSet<Category>>,
) -> Option<(&'a PathBuf, &'a BTreeSet<Category>)> {
    path.ancestors()
        .skip(1)
        .find_map(|ancestor| projects.get_key_value(ancestor))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, size: usize) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; size]).unwrap();
    }

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "py/pyproject.toml", 1);
        write(root, "py/__pycache__/a.pyc", 10);
        write(root, "py/src/pkg/__pycache__/b.pyc", 5);
        write(root, "py/.venv/lib/x.py", 100);
        write(root, "node/package.json", 1);
        write(root, "node/.next/cache.bin", 20);
        write(root, "node/node_modules/dep/index.js", 300);
        write(root, "rs/Cargo.toml", 1);
        write(root, "rs/target/debug/app", 50);
        write(root, "rs/src/main.rs", 30);
        write(root, "rs/.env", 7);
        write(root, ".git/HEAD", 1);
        write(root, "loose/__pycache__/c.pyc", 9);
        dir
    }

    fn options(include_optional: bool) -> ScanOptions {
        ScanOptions {
            include_optional,
            agent_paths: Vec::new(),
        }
    }

    fn sum_bytes(report: &ScanReport, category: Category) -> u64 {
        report
            .findings
            .iter()
            .filter(|f| f.category == category)
            .map(|f| f.bytes)
            .sum()
    }

    #[test]
    fn finds_targets_only_inside_matching_projects() {
        let dir = fixture();
        let report = scan(dir.path(), &RuleSet::builtin(), &options(false), |_| {}).unwrap();

        assert_eq!(report.projects.len(), 3);
        assert_eq!(sum_bytes(&report, Category::Python), 15);
        assert_eq!(sum_bytes(&report, Category::NodeJs), 20);
        assert_eq!(sum_bytes(&report, Category::Rust), 50);
        assert_eq!(report.findings.len(), 4);
        assert!(report.findings.iter().all(|f| !f.path.ends_with("c.pyc")));
    }

    #[test]
    fn optional_rules_are_included_only_when_requested() {
        let dir = fixture();
        let report = scan(dir.path(), &RuleSet::builtin(), &options(true), |_| {}).unwrap();

        assert_eq!(sum_bytes(&report, Category::Python), 115);
        assert_eq!(sum_bytes(&report, Category::NodeJs), 320);
    }

    #[test]
    fn protected_and_git_entries_are_excluded() {
        let dir = fixture();
        let report = scan(dir.path(), &RuleSet::builtin(), &options(true), |_| {}).unwrap();

        assert!(report.findings.iter().all(|f| !f.path.ends_with(".env")));
        assert!(!report.projects.keys().any(|p| p.ends_with(".git")));
    }

    #[test]
    fn agent_paths_are_reported_as_agent_findings() {
        let dir = fixture();
        let agent = dir.path().join("agent-cache");
        write(&agent, "a.bin", 42);
        let opts = ScanOptions {
            include_optional: false,
            agent_paths: vec![agent.clone(), dir.path().join("missing")],
        };
        let report = scan(dir.path(), &RuleSet::builtin(), &opts, |_| {}).unwrap();

        let agent_findings: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|f| f.category == Category::Agent)
            .collect();
        assert_eq!(agent_findings.len(), 1);
        assert_eq!(agent_findings[0].bytes, 42);
    }

    #[test]
    fn agent_totals_include_paths_under_protected_dirs() {
        let dir = fixture();
        let root = dir.path();
        write(root, ".claude/cache/a.bin", 42);
        write(root, "agent-cache/b.bin", 8);
        let without = scan(root, &RuleSet::builtin(), &options(false), |_| {}).unwrap();
        let opts = ScanOptions {
            include_optional: false,
            agent_paths: vec![root.join(".claude/cache"), root.join("agent-cache")],
        };
        let with = scan(root, &RuleSet::builtin(), &opts, |_| {}).unwrap();

        assert_eq!(with.total_bytes, without.total_bytes + 42);
        assert_eq!(with.total_files, without.total_files + 1);
        let agent_bytes: u64 = with
            .findings
            .iter()
            .filter(|f| f.category == Category::Agent)
            .map(|f| f.bytes)
            .sum();
        assert_eq!(agent_bytes, 50);
    }
}

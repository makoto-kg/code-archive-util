//! Sub-Task 6: プロジェクト単位で zip アーカイブし、中間ファイルを削除する（既定はドライラン）。
//!
//! 処理順: zip を一時ファイルへ作成 → 検証（件数・サイズ・CRC・読み出し）→ 成功時のみ正式名へ変更 → 中間ファイルを削除。

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use walkdir::WalkDir;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::actions::{self, Removal};
use crate::cli::ArchiveArgs;
use crate::report;
use crate::rules::RuleSet;
use crate::scanner::{Finding, ScanReport};

const COPY_BUF_SIZE: usize = 64 * 1024;

struct FileEntry {
    /// zip 内のパス（`/` 区切り、プロジェクトルートからの相対）
    name: String,
    path: PathBuf,
    size: u64,
}

#[derive(PartialEq, Eq)]
enum Status {
    Ready,
    /// 同名の zip が既に存在するため上書きしない
    Exists,
}

struct Plan<'a> {
    project: &'a Path,
    zip_path: PathBuf,
    files: Vec<FileEntry>,
    removals: Vec<&'a Finding>,
    status: Status,
}

struct Outcome {
    zip_bytes: u64,
    removed: u64,
    failures: Vec<String>,
}

pub fn run(report: &ScanReport, args: &ArchiveArgs, rules: &RuleSet) -> Result<()> {
    let out = resolve(&args.out)?;
    if out.starts_with(&report.base) {
        bail!(
            "出力先は基準フォルダの外を指定してください: {}",
            out.display()
        );
    }

    let plans = build_plans(report, &out, args.include_git, rules)?;
    print_plans(report, &plans);

    if !args.exec.apply {
        report::print_dry_run_notice(
            "ドライランのため、zip は作成していません。実行するには --apply を指定してください。",
        );
        return Ok(());
    }

    let ready: Vec<&Plan> = plans.iter().filter(|p| p.status == Status::Ready).collect();
    if ready.is_empty() {
        println!("\n作成対象はありません。");
        return Ok(());
    }

    let method = Removal::from_flag(args.removal.permanent);
    let intermediates: usize = ready.iter().map(|p| p.removals.len()).sum();
    let question = format!(
        "{} プロジェクトを zip 化し、中間ファイル {intermediates} 件を{}します。続行しますか？",
        ready.len(),
        method.label()
    );
    if !args.exec.yes && !actions::confirm(&question)? {
        println!("キャンセルしました。");
        return Ok(());
    }

    for plan in ready {
        let name = plan.project.display();
        match execute(plan, method) {
            Ok(outcome) => {
                println!(
                    "[完了] {name} → {}（{}）中間ファイル {} 件を{}",
                    plan.zip_path.display(),
                    report::size(outcome.zip_bytes),
                    outcome.removed,
                    method.label()
                );
                for failure in &outcome.failures {
                    println!("  [失敗] {failure}");
                }
            }
            Err(err) => println!("[失敗] {name}: {err:#}（元ファイルは変更していません）"),
        }
    }
    Ok(())
}

/// 基準フォルダ直下のトップレベルプロジェクトごとに計画を作成する（ファイルは変更しない）。
/// 入れ子のプロジェクトは親プロジェクトの zip に含まれる。
fn build_plans<'a>(
    report: &'a ScanReport,
    out: &Path,
    include_git: bool,
    rules: &RuleSet,
) -> Result<Vec<Plan<'a>>> {
    let excluded: HashSet<&Path> = report.findings.iter().map(|f| f.path.as_path()).collect();
    let top_level = report.projects.keys().filter(|project| {
        !report
            .projects
            .keys()
            .any(|other| other != *project && project.starts_with(other))
    });

    let mut plans = Vec::new();
    for project in top_level {
        let rel = project.strip_prefix(&report.base)?;
        let name = project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".to_string());
        let zip_path = out
            .join(rel.parent().unwrap_or(Path::new("")))
            .join(format!("{name}.zip"));
        let status = if zip_path.exists() {
            Status::Exists
        } else {
            Status::Ready
        };
        plans.push(Plan {
            project,
            zip_path,
            files: collect_files(project, &excluded, include_git, rules)?,
            removals: report
                .findings
                .iter()
                .filter(|f| f.path.starts_with(project))
                .collect(),
            status,
        });
    }
    Ok(plans)
}

fn print_plans(report: &ScanReport, plans: &[Plan]) {
    let mut table = report::new_table(&[
        "プロジェクト",
        "出力先",
        "ファイル数",
        "サイズ",
        "中間ファイル",
        "状態",
    ]);
    for plan in plans {
        let bytes: u64 = plan.files.iter().map(|f| f.size).sum();
        let status = match plan.status {
            Status::Ready => "作成予定",
            Status::Exists => "既存のためスキップ",
        };
        table.add_row(vec![
            report::relative(&report.base, plan.project),
            plan.zip_path.display().to_string(),
            plan.files.len().to_string(),
            report::size(bytes),
            plan.removals.len().to_string(),
            status.to_string(),
        ]);
    }
    println!("\n[アーカイブ計画]\n{table}");
}

fn execute(plan: &Plan, method: Removal) -> Result<Outcome> {
    if let Some(parent) = plan.zip_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("出力先を作成できません: {}", parent.display()))?;
    }

    let partial = plan.zip_path.with_extension("zip.partial");
    if let Err(err) = write_and_verify(&plan.files, &partial) {
        let _ = fs::remove_file(&partial);
        return Err(err);
    }
    fs::rename(&partial, &plan.zip_path)?;
    let zip_bytes = fs::metadata(&plan.zip_path)?.len();

    let mut removed = 0;
    let mut failures = Vec::new();
    for finding in &plan.removals {
        match actions::remove(&finding.path, method) {
            Ok(()) => removed += 1,
            Err(err) => failures.push(format!("{}: {err:#}", finding.path.display())),
        }
    }
    Ok(Outcome {
        zip_bytes,
        removed,
        failures,
    })
}

/// 除外対象（保護対象、中間ファイル）を除いた、アーカイブ対象ファイルを列挙する。
fn collect_files(
    project: &Path,
    excluded: &HashSet<&Path>,
    include_git: bool,
    rules: &RuleSet,
) -> Result<Vec<FileEntry>> {
    let walker = WalkDir::new(project).into_iter().filter_entry(|entry| {
        entry.depth() == 0
            || (!excluded.contains(entry.path())
                && !is_archive_excluded(&entry.file_name().to_string_lossy(), include_git, rules))
    });

    let mut files = Vec::new();
    for entry in walker {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(project)?;
        let name = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        files.push(FileEntry {
            name,
            path: entry.path().to_path_buf(),
            size: entry.metadata()?.len(),
        });
    }
    Ok(files)
}

fn is_archive_excluded(name: &str, include_git: bool, rules: &RuleSet) -> bool {
    if include_git && name == ".git" {
        return false;
    }
    rules.is_protected(name)
}

/// zip を作成し、件数・サイズ・CRC・読み出しを検証する。
fn write_and_verify(files: &[FileEntry], tmp: &Path) -> Result<()> {
    let mut expected: Vec<(&str, u64, u32)> = Vec::with_capacity(files.len());

    let mut zip = ZipWriter::new(BufWriter::new(File::create(tmp)?));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut buf = vec![0u8; COPY_BUF_SIZE];
    for file in files {
        zip.start_file(file.name.as_str(), options)?;
        let mut src = File::open(&file.path)
            .with_context(|| format!("読み込みに失敗: {}", file.path.display()))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut written = 0u64;
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            zip.write_all(&buf[..n])?;
            written += n as u64;
        }
        expected.push((file.name.as_str(), written, hasher.finalize()));
    }
    let mut writer = zip.finish()?;
    writer.flush()?;
    drop(writer);

    verify(tmp, &expected)
}

fn verify(zip_path: &Path, expected: &[(&str, u64, u32)]) -> Result<()> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(zip_path)?))?;
    ensure!(
        archive.len() == expected.len(),
        "エントリ数が一致しません（期待 {}, 実際 {}）",
        expected.len(),
        archive.len()
    );

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name()?.to_string();
        let Some(&(_, size, crc)) = expected.iter().find(|(n, _, _)| *n == name) else {
            bail!("想定外のエントリが含まれています: {name}");
        };
        ensure!(
            entry.size() == size && entry.crc32() == crc,
            "サイズまたは CRC が一致しません: {name}"
        );
        // 読み出し時に zip ライブラリが CRC を検証する
        io::copy(&mut entry, &mut io::sink())
            .with_context(|| format!("zip の読み出し検証に失敗: {name}"))?;
    }
    Ok(())
}

/// 出力先パスを解決する（存在しない末尾は絶対パス化のみ、既存部分は正規化）。
fn resolve(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    for ancestor in absolute.ancestors() {
        if ancestor.exists() {
            let rest = absolute.strip_prefix(ancestor)?;
            return Ok(ancestor.canonicalize()?.join(rest));
        }
    }
    Ok(absolute)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::{ScanOptions, scan};

    fn write(root: &Path, rel: &str, size: usize) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7u8; size]).unwrap();
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        write(&base, "proj/Cargo.toml", 1);
        write(&base, "proj/src/main.rs", 30);
        write(&base, "proj/target/debug/app", 500);
        write(&base, "proj/.env", 5);
        write(&base, "proj/.git/HEAD", 1);
        (dir, base)
    }

    fn scan_fixture(base: &Path) -> ScanReport {
        scan(base, &RuleSet::builtin(), &ScanOptions::default(), |_| {}).unwrap()
    }

    fn zip_names(zip_path: &Path) -> Vec<String> {
        let mut archive = ZipArchive::new(File::open(zip_path).unwrap()).unwrap();
        let mut names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn archive_excludes_intermediates_and_protected_entries() {
        let (_dir, base) = fixture();
        let report = scan_fixture(&base);
        let out_dir = tempfile::tempdir().unwrap();
        let rules = RuleSet::builtin();
        let plans = build_plans(&report, out_dir.path(), false, &rules).unwrap();

        assert_eq!(plans.len(), 1);
        let zip_path = out_dir.path().join("proj.zip");
        assert_eq!(plans[0].zip_path, zip_path);
        assert_eq!(
            plans[0]
                .files
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Cargo.toml", "src/main.rs"]
        );

        let tmp = out_dir.path().join("proj.zip.partial");
        write_and_verify(&plans[0].files, &tmp).unwrap();
        assert_eq!(zip_names(&tmp), vec!["Cargo.toml", "src/main.rs"]);
    }

    #[test]
    fn git_is_included_only_when_requested() {
        let (_dir, base) = fixture();
        let report = scan_fixture(&base);
        let out_dir = tempfile::tempdir().unwrap();
        let plans = build_plans(&report, out_dir.path(), true, &RuleSet::builtin()).unwrap();

        let names: Vec<&str> = plans[0].files.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&".git/HEAD"));
        assert!(!names.iter().any(|n| n.ends_with(".env")));
    }

    #[test]
    fn execute_creates_verified_zip_and_removes_intermediates() {
        let (_dir, base) = fixture();
        let report = scan_fixture(&base);
        let out_dir = tempfile::tempdir().unwrap();
        let plans = build_plans(&report, out_dir.path(), false, &RuleSet::builtin()).unwrap();

        let outcome = execute(&plans[0], Removal::Permanent).unwrap();

        assert_eq!(outcome.removed, 1);
        assert!(outcome.failures.is_empty());
        assert!(!base.join("proj/target").exists());
        assert!(base.join("proj/src/main.rs").exists());
        assert!(!out_dir.path().join("proj.zip.partial").exists());
        assert_eq!(
            zip_names(&out_dir.path().join("proj.zip")),
            vec!["Cargo.toml", "src/main.rs"]
        );
    }

    #[test]
    fn existing_zip_is_skipped() {
        let (_dir, base) = fixture();
        let report = scan_fixture(&base);
        let out_dir = tempfile::tempdir().unwrap();
        fs::write(out_dir.path().join("proj.zip"), b"existing").unwrap();

        let plans = build_plans(&report, out_dir.path(), false, &RuleSet::builtin()).unwrap();
        assert!(plans[0].status == Status::Exists);
    }
}

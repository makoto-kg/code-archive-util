//! スキャン結果の CLI 表示。表示のみを行い、ファイルは変更しない。

use std::collections::BTreeMap;
use std::path::Path;

use bytesize::ByteSize;
use comfy_table::Table;

use crate::rules::Category;
use crate::scanner::ScanReport;

/// 注記（ドライラン説明など）を表示する
pub fn print_dry_run_notice(message: &str) {
    println!();
    println!("※ {message}");
    println!(
        "※ サイズは論理サイズ（ファイルの長さ）の合計で、実際のディスク使用量とは異なる場合があります。"
    );
}

pub fn print(report: &ScanReport, list: bool) {
    let reclaim_files: u64 = report.findings.iter().map(|f| f.files).sum();
    let reclaim_bytes: u64 = report.findings.iter().map(|f| f.bytes).sum();
    let ratio = if report.total_bytes == 0 {
        0.0
    } else {
        reclaim_bytes as f64 / report.total_bytes as f64 * 100.0
    };

    println!("基準フォルダ: {}", report.base.display());
    println!("検出プロジェクト数: {}", report.projects.len());
    println!(
        "総ファイル数: {} / 総サイズ: {}",
        report.total_files,
        size(report.total_bytes)
    );
    println!(
        "削減見込み: {} 件 / {} ファイル / {} ({:.1}%)",
        report.findings.len(),
        reclaim_files,
        size(reclaim_bytes),
        ratio
    );
    if report.errors > 0 {
        println!(
            "読み取りエラー: {} 件（権限不足など。該当箇所はスキップしました）",
            report.errors
        );
    }

    if report.findings.is_empty() {
        println!("\n削減対象は見つかりませんでした。");
        return;
    }

    print_by_category(report);
    print_by_project(report);
    if list {
        print_list(report);
    }
}

fn print_by_category(report: &ScanReport) {
    let mut by_category: BTreeMap<Category, (u64, u64, u64)> = BTreeMap::new();
    for finding in &report.findings {
        let entry = by_category.entry(finding.category).or_default();
        entry.0 += 1;
        entry.1 += finding.files;
        entry.2 += finding.bytes;
    }

    let mut table = new_table(&["カテゴリ", "検出数", "ファイル数", "サイズ"]);
    for (category, (count, files, bytes)) in by_category {
        table.add_row(vec![
            category.label().to_string(),
            count.to_string(),
            files.to_string(),
            size(bytes),
        ]);
    }
    println!("\n[カテゴリ別]\n{table}");
}

fn print_by_project(report: &ScanReport) {
    let mut by_project: BTreeMap<&Path, (u64, u64, u64)> = BTreeMap::new();
    for finding in &report.findings {
        let entry = by_project.entry(finding.project.as_path()).or_default();
        entry.0 += 1;
        entry.1 += finding.files;
        entry.2 += finding.bytes;
    }

    let mut rows: Vec<_> = by_project.into_iter().collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1.2));

    let mut table = new_table(&["プロジェクト", "種別", "検出数", "ファイル数", "サイズ"]);
    for (project, (count, files, bytes)) in rows {
        table.add_row(vec![
            relative(&report.base, project),
            categories_label(report, project),
            count.to_string(),
            files.to_string(),
            size(bytes),
        ]);
    }
    println!("\n[プロジェクト別]\n{table}");
}

fn print_list(report: &ScanReport) {
    let mut findings: Vec<_> = report.findings.iter().collect();
    findings.sort_by_key(|f| std::cmp::Reverse(f.bytes));

    let mut table = new_table(&["サイズ", "カテゴリ", "パス"]);
    for finding in findings {
        table.add_row(vec![
            size(finding.bytes),
            finding.category.label().to_string(),
            relative(&report.base, &finding.path),
        ]);
    }
    println!("\n[検出パス一覧]\n{table}");
}

pub fn new_table(headers: &[&str]) -> Table {
    let mut table = Table::new();
    table.set_header(headers.to_vec());
    table
}

pub fn categories_label(report: &ScanReport, project: &Path) -> String {
    match report.projects.get(project) {
        Some(categories) => categories
            .iter()
            .map(|c| c.label())
            .collect::<Vec<_>>()
            .join(", "),
        // プロジェクトではないエージェント対象は、検出時のカテゴリを表示する
        None => report
            .findings
            .iter()
            .find(|f| f.project == project)
            .map(|f| f.category.label().to_string())
            .unwrap_or_default(),
    }
}

pub fn relative(base: &Path, path: &Path) -> String {
    match path.strip_prefix(base) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

pub fn size(bytes: u64) -> String {
    ByteSize::b(bytes).display().iec().to_string()
}

//! Sub-Task 9: スキャン結果の単一 HTML レポート生成（CSS 埋め込み、外部依存なし）。

use std::collections::BTreeMap;
use std::path::Path;

use crate::report;
use crate::rules::Category;
use crate::scanner::ScanReport;

pub fn render(report: &ScanReport) -> String {
    let reclaim_files: u64 = report.findings.iter().map(|f| f.files).sum();
    let reclaim_bytes: u64 = report.findings.iter().map(|f| f.bytes).sum();
    let ratio = if report.total_bytes == 0 {
        0.0
    } else {
        reclaim_bytes as f64 / report.total_bytes as f64 * 100.0
    };

    let mut html = String::new();
    html.push_str(HEAD);
    html.push_str(&format!(
        "<h1>code-archive-util レポート</h1>\n<p class=\"meta\">基準フォルダ: {}</p>\n",
        esc(&report.base.display().to_string())
    ));

    html.push_str("<div class=\"cards\">\n");
    card(
        &mut html,
        "検出プロジェクト数",
        &report.projects.len().to_string(),
    );
    card(&mut html, "総ファイル数", &report.total_files.to_string());
    card(&mut html, "総サイズ", &report::size(report.total_bytes));
    card(&mut html, "削減見込み", &report::size(reclaim_bytes));
    card(&mut html, "削減見込み（割合）", &format!("{ratio:.1}%"));
    card(
        &mut html,
        "削減見込み（ファイル数）",
        &reclaim_files.to_string(),
    );
    html.push_str("</div>\n");

    if report.errors > 0 {
        html.push_str(&format!(
            "<p class=\"warn\">読み取りエラー: {} 件（該当箇所はスキップ）</p>\n",
            report.errors
        ));
    }

    if report.findings.is_empty() {
        html.push_str("<p>削減対象は見つかりませんでした。</p>\n");
    } else {
        category_table(&mut html, report);
        project_table(&mut html, report);
        findings_table(&mut html, report);
    }

    html.push_str(
        "<p class=\"note\">※ このレポートはスキャン結果のみを表示しています。ファイルは変更されていません。<br>\
         ※ サイズは論理サイズ（ファイルの長さ）の合計で、実際のディスク使用量とは異なる場合があります。</p>\n\
         </body>\n</html>\n",
    );
    html
}

fn card(html: &mut String, title: &str, value: &str) {
    html.push_str(&format!(
        "<div class=\"card\"><div class=\"title\">{}</div><div class=\"value\">{}</div></div>\n",
        esc(title),
        esc(value)
    ));
}

fn category_table(html: &mut String, report: &ScanReport) {
    let mut by_category: BTreeMap<Category, (u64, u64, u64)> = BTreeMap::new();
    for finding in &report.findings {
        let entry = by_category.entry(finding.category).or_default();
        entry.0 += 1;
        entry.1 += finding.files;
        entry.2 += finding.bytes;
    }

    html.push_str("<h2>カテゴリ別</h2>\n<table>\n<tr><th>カテゴリ</th><th>検出数</th><th>ファイル数</th><th>サイズ</th></tr>\n");
    for (category, (count, files, bytes)) in by_category {
        html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">{count}</td><td class=\"num\">{files}</td><td class=\"num\">{}</td></tr>\n",
            esc(category.label()),
            report::size(bytes)
        ));
    }
    html.push_str("</table>\n");
}

fn project_table(html: &mut String, report: &ScanReport) {
    let mut by_project: BTreeMap<&Path, (u64, u64, u64)> = BTreeMap::new();
    for finding in &report.findings {
        let entry = by_project.entry(finding.project.as_path()).or_default();
        entry.0 += 1;
        entry.1 += finding.files;
        entry.2 += finding.bytes;
    }
    let mut rows: Vec<_> = by_project.into_iter().collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1.2));

    html.push_str("<h2>プロジェクト別</h2>\n<table>\n<tr><th>プロジェクト</th><th>種別</th><th>検出数</th><th>ファイル数</th><th>サイズ</th></tr>\n");
    for (project, (count, files, bytes)) in rows {
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td class=\"num\">{count}</td><td class=\"num\">{files}</td><td class=\"num\">{}</td></tr>\n",
            esc(&report::relative(&report.base, project)),
            esc(&report::categories_label(report, project)),
            report::size(bytes)
        ));
    }
    html.push_str("</table>\n");
}

fn findings_table(html: &mut String, report: &ScanReport) {
    let mut findings: Vec<_> = report.findings.iter().collect();
    findings.sort_by_key(|f| std::cmp::Reverse(f.bytes));

    html.push_str(
        "<h2>検出パス一覧</h2>\n<table>\n<tr><th>サイズ</th><th>カテゴリ</th><th>パス</th></tr>\n",
    );
    for finding in findings {
        html.push_str(&format!(
            "<tr><td class=\"num\">{}</td><td>{}</td><td>{}</td></tr>\n",
            report::size(finding.bytes),
            esc(finding.category.label()),
            esc(&report::relative(&report.base, &finding.path))
        ));
    }
    html.push_str("</table>\n");
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const HEAD: &str = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<title>code-archive-util レポート</title>
<style>
body { font-family: -apple-system, BlinkMacSystemFont, "Hiragino Sans", "Noto Sans JP", sans-serif; margin: 2rem; color: #222; background: #fafafa; }
h1 { font-size: 1.6rem; }
h2 { font-size: 1.2rem; margin-top: 2rem; }
.meta, .note { color: #666; font-size: 0.9rem; }
.warn { color: #b00020; }
.cards { display: flex; flex-wrap: wrap; gap: 1rem; margin: 1.5rem 0; }
.card { background: #fff; border: 1px solid #ddd; border-radius: 8px; padding: 1rem 1.25rem; min-width: 10rem; }
.card .title { font-size: 0.85rem; color: #666; }
.card .value { font-size: 1.4rem; font-weight: bold; margin-top: 0.25rem; }
table { border-collapse: collapse; width: 100%; background: #fff; }
th, td { border: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; font-size: 0.9rem; word-break: break-all; }
th { background: #f0f0f0; }
td.num { text-align: right; white-space: nowrap; }
</style>
</head>
<body>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_special_characters() {
        assert_eq!(
            esc("<a href=\"x\">&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;"
        );
    }
}

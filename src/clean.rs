//! Sub-Task 5: スキャン結果の検出パスを削除する（既定はドライラン）。

use anyhow::Result;

use crate::actions::{self, Removal};
use crate::cli::CleanArgs;
use crate::report;
use crate::scanner::ScanReport;

pub fn run(report: &ScanReport, args: &CleanArgs) -> Result<()> {
    if report.findings.is_empty() {
        println!("削除対象は見つかりませんでした。");
        return Ok(());
    }

    report::print(report, false);

    if !args.exec.apply {
        report::print_dry_run_notice(
            "ドライランのため、ファイルは削除していません。実行するには --apply を指定してください。",
        );
        return Ok(());
    }

    let method = Removal::from_flag(args.removal.permanent);
    let question = format!(
        "{} 件（{}）を{}します。続行しますか？",
        report.findings.len(),
        report::size(report.findings.iter().map(|f| f.bytes).sum()),
        method.label()
    );
    if !args.exec.yes && !actions::confirm(&question)? {
        println!("キャンセルしました。");
        return Ok(());
    }

    let mut removed = 0u64;
    let mut freed = 0u64;
    let mut failures = Vec::new();
    for finding in &report.findings {
        match actions::remove(&finding.path, method) {
            Ok(()) => {
                removed += 1;
                freed += finding.bytes;
            }
            Err(err) => failures.push(format!("{}: {err:#}", finding.path.display())),
        }
    }

    println!(
        "\n完了: {removed} 件を{}しました（解放見込み {}）",
        method.label(),
        report::size(freed)
    );
    if !failures.is_empty() {
        println!("失敗: {} 件", failures.len());
        for failure in &failures {
            println!("  - {failure}");
        }
    }
    Ok(())
}

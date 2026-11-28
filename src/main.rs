mod actions;
mod archive;
mod clean;
mod cli;
mod config;
mod docker;
mod html;
mod report;
mod rules;
mod scanner;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use indicatif::ProgressBar;

use cli::{Cli, Command, TargetArgs};
use rules::RuleSet;
use scanner::{ScanOptions, ScanReport};

fn run_scan(target: &TargetArgs, rules: &RuleSet, agent_paths: Vec<PathBuf>) -> Result<ScanReport> {
    let spinner = ProgressBar::new_spinner();
    spinner.set_message("走査中...");
    let opts = ScanOptions {
        include_optional: target.include_optional,
        agent_paths,
    };
    let report = scanner::scan(&target.path, rules, &opts, |visited| {
        spinner.set_message(format!("走査中... {visited} エントリ"));
    })?;
    spinner.finish_and_clear();
    Ok(report)
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = config::load(cli.config.as_deref())?;
    let rules = RuleSet::from_config(&config)?;
    let agent_paths = |enabled: bool| {
        if enabled {
            config.agent_paths()
        } else {
            Vec::new()
        }
    };

    match cli.command {
        Command::Scan(args) => {
            let report = run_scan(&args.target, &rules, agent_paths(args.agents.agents))?;
            report::print(&report, args.list);
            if let Some(path) = &args.html {
                std::fs::write(path, html::render(&report))
                    .with_context(|| format!("HTML を書き出せません: {}", path.display()))?;
                println!("\nHTML レポートを出力しました: {}", path.display());
            }
            report::print_dry_run_notice("ドライランのため、ファイルは削除していません。");
        }
        Command::Clean(args) => {
            let report = run_scan(&args.target, &rules, agent_paths(args.agents.agents))?;
            clean::run(&report, &args)?;
        }
        Command::Archive(args) => {
            let report = run_scan(&args.target, &rules, Vec::new())?;
            archive::run(&report, &args, &rules)?;
        }
        Command::Docker(args) => docker::run(&args.exec)?,
    }
    Ok(())
}

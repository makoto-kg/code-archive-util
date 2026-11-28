use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "code-archive-util",
    version,
    about = "開発プロジェクトの中間ファイル・依存・出力を走査し、削減・アーカイブする"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    /// 設定ファイル（TOML）のパス。未指定時は $HOME/.config/code-archive-util/config.toml を読む
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// 基準フォルダを走査し、削減見込みを表示する（削除は行わない）
    Scan(ScanArgs),
    /// 中間ファイル・依存・出力を削除する（既定はドライラン）
    Clean(CleanArgs),
    /// プロジェクト単位で zip アーカイブし、中間ファイルを削除する（既定はドライラン）
    Archive(ArchiveArgs),
    /// Docker の未使用イメージを一覧・削除する（既定はドライラン）
    Docker(DockerArgs),
}

/// 走査対象の指定（scan / clean / archive 共通）
#[derive(Args, Debug)]
pub struct TargetArgs {
    /// 走査する基準フォルダ
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// 既定で無効の「注意が必要なもの」（build/, dist/, node_modules/, .venv/, venv/）も対象にする
    #[arg(long)]
    pub include_optional: bool,
}

/// エージェントの一時ファイルも対象に含める（設定ファイルの [[agents]] に基づく）
#[derive(Args, Debug)]
pub struct AgentArgs {
    /// コーディングエージェントの一時ファイル（設定の agents）も対象にする
    #[arg(long)]
    pub agents: bool,
}

/// 実行制御（clean / archive / docker 共通）
#[derive(Args, Debug)]
pub struct ExecArgs {
    /// 実際に実行する（指定しない場合はドライラン）
    #[arg(long)]
    pub apply: bool,

    /// 確認プロンプトをスキップする
    #[arg(long, short = 'y')]
    pub yes: bool,
}

/// 削除方式（clean / archive のみ。Docker は prune で削除するため対象外）
#[derive(Args, Debug)]
pub struct RemovalArgs {
    /// ゴミ箱を経由せず完全に削除する（--apply と併用時のみ有効）
    #[arg(long)]
    pub permanent: bool,
}

#[derive(Args, Debug)]
pub struct ScanArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    #[command(flatten)]
    pub agents: AgentArgs,

    /// 検出したパスを個別に一覧表示する
    #[arg(long)]
    pub list: bool,

    /// HTML レポートを出力する単一ファイルのパス
    #[arg(long, value_name = "PATH")]
    pub html: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub struct CleanArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    #[command(flatten)]
    pub agents: AgentArgs,

    #[command(flatten)]
    pub exec: ExecArgs,

    #[command(flatten)]
    pub removal: RemovalArgs,
}

#[derive(Args, Debug)]
pub struct ArchiveArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    #[command(flatten)]
    pub exec: ExecArgs,

    #[command(flatten)]
    pub removal: RemovalArgs,

    /// zip の出力先フォルダ（基準フォルダの外を指定すること）
    #[arg(long)]
    pub out: PathBuf,

    /// .git/ を zip に含める（既定は除外）
    #[arg(long)]
    pub include_git: bool,
}

#[derive(Args, Debug)]
pub struct DockerArgs {
    #[command(flatten)]
    pub exec: ExecArgs,
}

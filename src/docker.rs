//! Sub-Task 7: Docker の未使用イメージを一覧・削除する（既定はドライラン）。
//!
//! 未使用 = どのコンテナ（停止中を含む）からも参照されていないイメージ。
//! Docker が利用できない場合は警告を出してスキップする。

use std::collections::HashSet;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::actions;
use crate::cli::ExecArgs;
use crate::report;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedImage {
    pub id: String,
    pub names: Vec<String>,
    pub size_label: String,
    pub size_bytes: Option<u64>,
}

pub fn run(exec: &ExecArgs) -> Result<()> {
    if let Err(err) = check_daemon() {
        println!("Docker が利用できないためスキップしました: {err:#}");
        return Ok(());
    }

    let images = unused_images()?;
    if images.is_empty() {
        println!("未使用の Docker イメージはありません。");
        return Ok(());
    }

    let mut table = report::new_table(&["ID", "イメージ", "サイズ"]);
    for image in &images {
        table.add_row(vec![
            short_id(&image.id),
            image.names.join(", "),
            image.size_label.clone(),
        ]);
    }
    println!("\n[未使用 Docker イメージ]\n{table}");

    let known: u64 = images.iter().filter_map(|i| i.size_bytes).sum();
    println!(
        "未使用イメージ: {} 件 / 合計 約 {}（イメージサイズの合計。レイヤーは共有されることがあるため実際の回収量は小さくなる場合があります）",
        images.len(),
        report::size(known)
    );

    if !exec.apply {
        println!(
            "\n※ ドライランのため、イメージは削除していません。実行するには --apply を指定してください。"
        );
        return Ok(());
    }

    let question = format!(
        "未使用イメージ {} 件を削除します（docker image prune -a）。続行しますか？",
        images.len()
    );
    if !exec.yes && !actions::confirm(&question)? {
        println!("キャンセルしました。");
        return Ok(());
    }

    let output = docker(&["image", "prune", "-a", "-f"])?;
    println!("{}", output.trim());
    Ok(())
}

/// 未使用イメージの一覧（同一IDのタグは1行にまとめる）
pub fn unused_images() -> Result<Vec<UnusedImage>> {
    let used = used_image_ids()?;
    let listing = docker(&[
        "image",
        "ls",
        "--no-trunc",
        "--format",
        "{{.ID}}\t{{.Repository}}:{{.Tag}}\t{{.Size}}",
    ])?;

    let mut images: Vec<UnusedImage> = Vec::new();
    for line in listing.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [id, name, size] = fields[..] else {
            continue;
        };
        if used.contains(id) {
            continue;
        }
        match images.iter_mut().find(|image| image.id == id) {
            Some(image) => image.names.push(name.to_string()),
            None => images.push(UnusedImage {
                id: id.to_string(),
                names: vec![name.to_string()],
                size_label: size.to_string(),
                size_bytes: parse_size(size),
            }),
        }
    }
    Ok(images)
}

/// いずれかのコンテナが参照しているイメージID
fn used_image_ids() -> Result<HashSet<String>> {
    let container_ids = docker(&["ps", "-aq", "--no-trunc"])?;
    let container_ids: Vec<&str> = container_ids
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    if container_ids.is_empty() {
        return Ok(HashSet::new());
    }

    let mut args = vec!["inspect", "--format", "{{.Image}}"];
    args.extend(container_ids);
    let image_ids = docker(&args)?;
    Ok(image_ids
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect())
}

fn check_daemon() -> Result<()> {
    docker(&["info", "--format", "{{.ServerVersion}}"]).map(|_| ())
}

fn docker(args: &[&str]) -> Result<String> {
    let output = Command::new("docker").args(args).output().context(
        "docker コマンドを実行できません（Docker がインストールされていない可能性があります）",
    )?;
    if !output.status.success() {
        bail!(
            "docker {} が失敗しました: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn short_id(id: &str) -> String {
    id.trim_start_matches("sha256:").chars().take(12).collect()
}

/// Docker の表示サイズ（例: "123MB", "1.2GB", "4.5kB", "789B"）をバイト数に変換する
pub fn parse_size(label: &str) -> Option<u64> {
    let label = label.trim();
    let split = label.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (number, unit) = label.split_at(split);
    let value: f64 = number.parse().ok()?;
    let multiplier = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((value * multiplier).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docker_sizes() {
        assert_eq!(parse_size("789B"), Some(789));
        assert_eq!(parse_size("4.5kB"), Some(4_500));
        assert_eq!(parse_size("123MB"), Some(123_000_000));
        assert_eq!(parse_size("1.2GB"), Some(1_200_000_000));
        assert_eq!(parse_size("unknown"), None);
    }

    #[test]
    fn short_id_strips_prefix() {
        assert_eq!(short_id("sha256:0123456789abcdef0123"), "0123456789ab");
    }
}

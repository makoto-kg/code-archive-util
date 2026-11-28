//! 削除処理と確認プロンプト。clean / archive の両方から利用する。

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use anyhow::{Context, Result};

/// 削除方式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// OS のゴミ箱へ移動（既定）
    Trash,
    /// 完全削除（--permanent 指定時のみ）
    Permanent,
}

impl Removal {
    pub fn from_flag(permanent: bool) -> Self {
        if permanent {
            Removal::Permanent
        } else {
            Removal::Trash
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Removal::Trash => "ゴミ箱へ移動",
            Removal::Permanent => "完全削除",
        }
    }
}

pub fn remove(path: &Path, method: Removal) -> Result<()> {
    match method {
        Removal::Trash => {
            trash::delete(path)
                .with_context(|| format!("ゴミ箱への移動に失敗: {}", path.display()))?;
        }
        Removal::Permanent => {
            let result = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            result.with_context(|| format!("完全削除に失敗: {}", path.display()))?;
        }
    }
    Ok(())
}

/// 標準入力で y/N を確認する。入力がなければ拒否（安全側）。
pub fn confirm(question: &str) -> Result<bool> {
    print!("{question} [y/N]: ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(matches!(line.trim(), "y" | "Y" | "yes" | "YES"))
}

# code-archive-util

開発プロジェクトに溜まる中間ファイル・依存ライブラリ・出力ファイルを走査・可視化し、安全に削除またはアーカイブしてストレージを確保する CLI ツールです。未使用の Docker イメージやコーディングエージェントの一時ファイルも対象にできます。

## 特長

- **既定はドライラン**: 削除・アーカイブは `--apply` を付けない限り実行されません。
- **ゴミ箱経由の削除**: 既定では OS のゴミ箱に移動します。完全削除は `--permanent` を指定した場合のみです。
- **プロジェクト単位の zip アーカイブ**: 基準フォルダからの階層構造を保ったまま、プロジェクトごとに zip を作成します。中間ファイルは zip の検証に成功した後にのみ削除されます。
- **保護リスト**: `.git/`、`.env`、ロックファイル、`CLAUDE.md` / `AGENTS.md` などは削除・アーカイブの対象になりません。保護リストは設定で緩和できません。
- **可視化**: CLI の表、または単一の HTML レポートで件数・サイズ・削減見込みを確認できます。

## 対象

| カテゴリ | 既定で対象 | 既定で無効（`--include-optional` または設定の `enable` で有効化） |
|---|---|---|
| Java | `target/`, `.gradle/`, `out/`, `*.class` | `build/` |
| Python | `__pycache__/`, `*.pyc`, `.pytest_cache/`, `.mypy_cache/`, `.ruff_cache/`, `.tox/`, `*.egg-info/`, `htmlcov/`, `.coverage` | `.venv/`, `venv/` |
| Node.js | `.next/`, `.nuxt/`, `.svelte-kit/`, `.turbo/`, `.parcel-cache/`, `coverage/` | `node_modules/`, `dist/` |
| Rust | `target/` | — |
| Terraform | `.terraform/` | — |
| Godot（4 系） | `.godot/` | `bin/`, `obj/`（C# のビルド出力）, `export/` |
| テスト成果物 | `test-results/`, `playwright-report/` | — |
| 汎用 | `*.log`, `.DS_Store`, `Thumbs.db` | — |
| エージェント | 設定の `[[agents]]`（既定: Claude Code、Gemini CLI、IBM Bob のキャッシュ・ログ） | — |

- プロジェクトは、マーカーファイルの存在で判定します（`pom.xml`、`build.gradle`、`pyproject.toml`、`requirements.txt`、`setup.py`、`Pipfile`、`package.json`、`Cargo.toml`、`*.tf`、`project.godot`）。
- 言語固有のルールは、該当するプロジェクト内でのみ有効です。例えば Rust の `target/` は `Cargo.toml` があるプロジェクト内でのみ対象になります。
- 削除対象のディレクトリの内部へは再帰しません。プロジェクトの検出も対象の内部では行いません。

### 保護対象（常に除外）

`.git`、`.claude`、`.env`、`.env.*`、`CLAUDE.md`、`AGENTS.md`、`package-lock.json`、`yarn.lock`、`pnpm-lock.yaml`、`Cargo.lock`、`poetry.lock`、`uv.lock`、`Pipfile.lock`

## インストール

Rust（stable）のツールチェーンが必要です。

```sh
cargo install --path .
```

ビルドのみ行う場合:

```sh
cargo build --release
# バイナリ: target/release/code-archive-util
```

## 使い方

### 走査（削除しない）

```sh
# 現在のフォルダを走査し、カテゴリ別・プロジェクト別の集計を表示する
code-archive-util scan ~/prog

# 検出したパスを個別に一覧表示する
code-archive-util scan ~/prog --list

# 注意が必要なもの（build/, dist/, node_modules/, .venv/, venv/）も含める
code-archive-util scan ~/prog --include-optional

# コーディングエージェントの一時ファイルも含める
code-archive-util scan ~/prog --agents

# HTML レポートを出力する（単一ファイル、外部依存なし）
code-archive-util scan ~/prog --html ./report.html
```

### 削除（clean）

```sh
# ドライラン（対象の表示のみ）
code-archive-util clean ~/prog

# ゴミ箱へ移動（確認プロンプトあり）
code-archive-util clean ~/prog --apply

# 確認をスキップする
code-archive-util clean ~/prog --apply --yes

# ゴミ箱を経由せず完全に削除する（取り消し不可）
code-archive-util clean ~/prog --apply --permanent
```

### アーカイブ（archive）

プロジェクトごとに、中間ファイルを除いた内容を zip に保存し、その後に中間ファイルを削除します。

```sh
# ドライラン（作成予定の zip パスのみ表示）
code-archive-util archive ~/prog --out ~/archive

# 実行
code-archive-util archive ~/prog --out ~/archive --apply

# .git/ も zip に含める（既定は除外）
code-archive-util archive ~/prog --out ~/archive --apply --include-git
```

- 出力先は `--out` で指定し、基準フォルダの外である必要があります。
- zip のパスは `<出力先>/<基準フォルダからの相対パス>/<プロジェクト名>.zip` です。
- 入れ子のプロジェクトは、親プロジェクトの zip に含まれます。
- 同名の zip が既に存在する場合は上書きせず、そのプロジェクトはスキップされます。
- 処理の順序:
  1. zip を `.partial` という一時名で作成する
  2. 件数・サイズ・CRC・読み出しを検証する
  3. 検証に成功した場合のみ正式名へ変更する
  4. 中間ファイルを削除する（既定はゴミ箱）
- 検証に失敗した場合、そのプロジェクトの元ファイルには触れません。
- zip には削除対象と保護対象を除いたファイルのみ格納されます。

### Docker の未使用イメージ（docker）

いずれのコンテナ（停止中を含む）からも参照されていないイメージを対象にします。

```sh
# 一覧と合計サイズを表示する（ドライラン）
code-archive-util docker

# docker image prune -a -f を実行する（確認プロンプトあり）
code-archive-util docker --apply
```

- Docker が利用できない場合は警告を表示し、このカテゴリをスキップします。
- 合計サイズはイメージサイズの合計です。レイヤーは共有されることがあるため、実際の回収量はこれより小さくなる場合があります。

## 設定ファイル

既定の探索先は `$HOME/.config/code-archive-util/config.toml` です。別のファイルを使う場合は `--config <PATH>` を指定します。ファイルが無い場合は組み込み定義のみで動作します。

見本は [`config.example.toml`](config.example.toml) を参照してください。

```toml
# 組み込みルールを表記で無効化する（"target" / "*.pyc" / ".env.*" など）
disable = ["htmlcov"]

# 既定で無効のルールを有効化する（build, dist, node_modules, .venv, venv, bin, obj, export）
enable = []

# 追加の保護対象（完全一致）。組み込みの保護は緩和できません
protect = ["secrets"]

# 追加の削除ルール（name / suffix / prefix のいずれか1つを指定）
[[rules]]
category = "General"
suffix = ".tmp"

# エージェントの一時ファイル（同名の組み込みエージェントは上書きされます）
[[agents]]
name = "My Agent"
paths = ["~/.my-agent/cache"]
```

- トップレベルのキー（`disable` など）は、`[[rules]]` などのテーブルより前に書く必要があります（TOML の仕様）。
- 不明なキーはエラーになります。
- エージェントのパスには、会話履歴や設定（例: `~/.claude/projects`）を含めないでください。

## 安全上の注意

- 削除前に必ず `scan` や `clean`（ドライラン）で対象を確認してください。
- 初めて実行する場合は、対象を絞ったフォルダ（1 プロジェクトなど）で試してください。
- `--permanent` を指定すると、ゴミ箱を経由せず元に戻せません。
- サイズは論理サイズ（ファイルの長さ）の合計であり、実際のディスク使用量とは異なる場合があります。
- 権限不足などで読み取れなかった箇所はスキップし、件数を表示します。

## 開発

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### ソース構成

| ファイル | 役割 |
|---|---|
| `src/main.rs` | エントリポイント、サブコマンドの振り分け |
| `src/cli.rs` | CLI 引数の定義（clap） |
| `src/rules.rs` | 削除ルール・プロジェクトマーカー・保護リストの定義と判定 |
| `src/config.rs` | TOML 設定の読み込み、エージェント候補 |
| `src/scanner.rs` | 走査、プロジェクト検出、集計（読み取り専用） |
| `src/report.rs` | CLI 表示 |
| `src/html.rs` | HTML レポートの生成 |
| `src/actions.rs` | ゴミ箱・完全削除、確認プロンプト |
| `src/clean.rs` | `clean` の処理 |
| `src/archive.rs` | `archive` の処理（zip の作成と検証） |
| `src/docker.rs` | `docker` の処理 |

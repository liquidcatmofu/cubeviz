# rubikviz

3×3×3 ルービックキューブの任意の状態を可視化する、軽量な Rust 製描画ライブラリおよび CLI / WebAssembly ツールです。  
GPU や外部ランタイムに依存せず、CPU のみで **SVG / PNG / WebP 静止画** および **GIF / アニメーション WebP** を高速に生成できます。

**Live Demo (WASM シミュレーター)**: https://liquidcatmofu.github.io/rubikviz/

## 生成例

| 3D 立体図（`oll` マスク＋順番付き回転矢印） | 対面同時部分回転（`U1D3` 途中） |
| :---: | :---: |
| <img src="docs/examples/arrows.svg" width="240" alt="OLL mask and face arrows"> | <img src="docs/examples/partial-turn.svg" width="240" alt="Simultaneous partial turn"> |
| [arrows.json](docs/examples/arrows.json) | [partial-turn.json](docs/examples/partial-turn.json) |

| 2D 展開図（`net2d`＋パス化ラベル） | アニメーション WebP（`U1D3 R2L1 F1B3`） |
| :---: | :---: |
| <img src="docs/examples/net2d.svg" width="240" alt="2D net layout"> | <img src="docs/examples/simultaneous.webp" width="240" alt="Simultaneous move animation"> |
| [net2d.json](docs/examples/net2d.json) | [simultaneous.json](docs/examples/simultaneous.json) |

> `arrows.json` と `net2d.json` は `text_mode: "path"` を使用しています。フォント未指定時は OS のシステムフォント（`fontdb`）へ自動フォールバックするため、そのまま `rubikviz render docs/examples/arrows.json -o arrows.svg` で生成できます（特定のフォントを固定したい場合は `--font` または環境変数 `RUBIKVIZ_FONT` で `.ttf` / `.otf` / `.ttc` パスまたはファミリー名を指定してください）。

## 主な機能

- **多様な状態指定**：標準回転記号（`R U R' U2`, `M/E/S`, `x/y/z`）、ソルバー記法（`U1/U2/U3`・対面同時回転 `U1D3 R2L1`）、`cp/co/ep/eo`、54枚ステッカー文字列・6×9配列（任意 `#RRGGBB`・グレー・非表示対応）
- **マスク表示**：`oll`, `pll`, `f2l`, `cross`（物理的に不完全な教材・論文向け図も自由に描画可能）
- **描画モード**：3D立体図（平行投影 / 透視投影・1軸3層BSP遮蔽による部分回転・対面同時回転対応）および 2D展開図（`net2d`）
- **注釈・装飾**：ステッカーラベル、枠強調（`highlight`）、実回転角（`+90°` / `-90°` / `180°`）に一致した面回転矢印（`face_arrow`＋順番バッジ）、ステッカー間置換矢印（`sticker_arrow`）
- **フォントの SVG パス化**：`text_mode: "path"` で `.ttf` / `.otf` / `.ttc` グリフを `<path>` にアウトライン化し、環境非依存の SVG / PNG / WebP を出力
- **設定の継承と分離**：`--defaults` と JSON 内の `extends`、3状態パッチ（省略＝継承 / `null`＝解除 / 値＝上書き）で論文・スライドの図を一括管理
- **アニメーション出力**：手順列からのイージング付きフレーム補間・逆順再生（`reverse` / `--reverse`）・GIF / アニメーション WebP 出力

## 構成

```text
rubikviz/
├── crates/
│   ├── rubikviz/       # コアライブラリ（OS・I/O非依存、wasm32対応）
│   ├── rubikviz-cli/   # CLIフロントエンド（バイナリ名: rubikviz）
│   └── rubikviz-wasm/  # WebAssemblyバインディング（wasm-bindgen）＋ブラウザシミュレーターデモ
└── docs/
    ├── design.md      # 詳細設計仕様書
    └── examples/      # 生成例JSONおよびSVG/WebP出力
```

## ビルド・テスト

```bash
# ワークスペース全体のテスト
cargo test --workspace

# コアの全featureテスト（serde, text-path, raster）
cargo test -p rubikviz --all-features

# コアの最小ビルド＆テスト確認（外部依存なし）
cargo test -p rubikviz --no-default-features

# CLIのリリースビルド
cargo build --release -p rubikviz-cli
```

## CLI の使い方

### 静止画の生成（`rubikviz render`）

最小限の JSON（例：`fig.json`）：

```json
{
  "state": {
    "moves": "R U R' U'"
  }
}
```

```bash
# SVG出力（-o 省略時は標準出力）
rubikviz render fig.json -o fig.svg

# PNG / WebP 出力（拡張子 .png / .webp から自動判定、または --format png|webp）
rubikviz render fig.json -o fig.png
rubikviz render fig.json --background "#FFFFFF" -o fig.webp

# 共通デフォルト適用＋フォント指定（ファイルパスまたはファミリー名、省略時は RUBIKVIZ_FONT → システムフォント自動検出）＋物理的成立性チェック
rubikviz render fig.json --defaults thesis-defaults.json --font ./Inter-Bold.ttf --validate-solvable -o fig.svg
```

### アニメーションの生成（`rubikviz animate`）

```bash
# 完成状態から手順を WebP / GIF として出力（--background で背景色の上書きも可能）
rubikviz animate --moves "U1D3 R2L1 F1B3" --fps 30 --move-ms 350 -o demo.webp
rubikviz animate --moves "R U R' U'" --background "#FFFFFF" -o demo.gif

# 生の RGBA8 / RGB24 出力（ヘッダ・行パディングなし、拡張子自動判定なしのため --format 明示指定。RGB は透過部分を黒背景合成）
rubikviz render fig.json --format rgba > frame.raw
rubikviz animate --moves "U1D3 R2L1 F1B3" --fps 60 --background "#FFFFFF" --format rgba \
  | ffmpeg -f rawvideo -pix_fmt rgba -s 400x400 -r 60 -i - -c:v libx264 -pix_fmt yuv420p demo.mp4

# 開始状態とアニメーション設定を JSON に記述して実行（reverse: true で逆手順再生）
rubikviz animate solve.json --defaults slide-defaults.json -o solve.webp
```

JSON での `animation` 設定例（`solve.json`）：

```json
{
  "extends": "./slide-defaults.json",
  "state": { "moves": "R U2 F' U1D3" },
  "animation": {
    "moves": "R U2 F' U1D3",
    "reverse": true,
    "fps": 30,
    "move_ms": 320,
    "pause_ms": 80,
    "start_hold_ms": 300,
    "end_hold_ms": 600,
    "easing": "ease-in-out"
  }
}
```

## ライブラリとしての利用

`crates/rubikviz` は OS・ファイル I/O 非依存で、構造体を直接渡して SVG / RGBA / PNG を生成できます。

```rust
use rubikviz::{render_svg, CubeState, Scene};

let mut scene = Scene::default();
scene.state = CubeState::from_moves("R U R' U'")?;
let svg: String = render_svg(&scene)?;
```

### Feature Flags（`rubikviz`）

| Feature | デフォルト | 内容 |
| --- | :---: | --- |
| `serde` | ON | `SceneSpec` の JSON パース・3状態マージ |
| `text-path` | OFF | `ttf-parser` によるフォントの SVG `<path>` アウトライン化 |
| `raster` | OFF | `tiny-skia` による CPU ラスタライズ（`render_rgba` / `render_png` / `Rasterizer`） |

## WebAssembly / ブラウザシミュレーター（`rubikviz-wasm`）

公開デモ：**https://liquidcatmofu.github.io/rubikviz/**

ローカルでビルドして試す場合：

```bash
# wasm32 ターゲットと wasm-bindgen-cli（Cargo.toml の wasm-bindgen バージョンに合わせてインストール）を用意してビルド
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
./crates/rubikviz-wasm/build.sh

# デモシミュレーターを起動
python3 -m http.server -d crates/rubikviz-wasm/demo 8080
```

ブラウザで `http://localhost:8080` を開くと、以下の機能を備えた 60 FPS CPU 描画シミュレーターが動作します（C 依存ゼロの純 Rust WASM）：

- **インタラクティブ操作**：ドラッグ視点回転・ホイールズーム・センター色付き回転ボタン（単面・中層・持ち替え・対面同時回転 `U1D3` 等）・キーボード操作（`R/U/F/L/D/B/M/E/S/x/y/z` + Shift で逆回転、`P` で再生/一時停止、`Space` でスクランブル）
- **動画プレイヤー風 Sequence Player & 録画**：`● Rec` でボタン操作をそのまま録画し、`Setup`＋`Sequence` をタイムラインシークバー・コマ送り・ループ・逆再生で確認可能
- **リアルタイム双方向 Scene JSON**：右パネルに行番号付き JSON をリアルタイム表示・編集（途中回転角 `layer_turn`・マスク・背景色・枠線太さ・角丸・2D 展開図・プリセットと双方向同期）
- **ブラウザ単体エクスポート**：静止画（SVG / PNG / ロスレス WebP）・アニメーション（GIF89a / 純 Rust ロスレス WebP）・再現用 `scene.json` をそのままダウンロード可能

## 性能（CPU ラスターベンチマーク）

```bash
cargo run --release -p rubikviz --features "text-path raster" --example bench_raster
```

`--release` / AA ON / 部分回転 `U1D3`＋矢印＋パス化ラベル（`OutlineFont` 再利用）の条件で、3 OS すべてで 60 FPS（16.67 ms/frame）を大きく上回る性能を確認しています：

| 環境 | 512×512（ラベルあり） | 800×800（ラベルあり） |
| --- | ---: | ---: |
| Windows x86_64（Core i9-13980HX） | **567 FPS**（平均 1.76 ms） | **363 FPS**（平均 2.76 ms） |
| Linux x86_64（Core i3-12100F） | **498 FPS**（平均 2.01 ms） | **315 FPS**（平均 3.17 ms） |
| macOS aarch64（M1 MacBook Air） | **315 FPS**（平均 3.18 ms） | **203 FPS**（平均 4.92 ms） |

## 依存ライブラリとライセンス

各クレートの主な直接依存ライブラリ（すべて MIT / Apache-2.0 / BSD-3-Clause 互換のパーミッシブライセンス）です。`rubikviz` コアは `--no-default-features` で依存ゼロでビルドできます。

| クレート | 依存ライブラリ | 用途 | ライセンス |
| --- | --- | --- | --- |
| `rubikviz` | `serde` / `serde_json` *(feature: `serde`)* | JSON シーン仕様パース・3状態マージ | MIT OR Apache-2.0 |
| `rubikviz` | `ttf-parser` *(feature: `text-path`)* | フォントグリフの SVG `<path>` アウトライン化 | MIT OR Apache-2.0 |
| `rubikviz` | `tiny-skia` *(feature: `raster`)* | CPU 2D ラスタライズ・PNG 出力 | BSD-3-Clause |
| `rubikviz-cli` | `clap` | CLI 引数パース | MIT OR Apache-2.0 |
| `rubikviz-cli` | `fontdb` | OS 横断のシステムフォント・ファミリー名解決 | MIT |
| `rubikviz-cli` | `gif` | GIF89a アニメーションエンコード（純 Rust） | MIT OR Apache-2.0 |
| `rubikviz-cli` | `webp-animation` (`libwebp` 静的リンク) | 高圧縮な静止画 / アニメーション WebP エンコード | MIT OR Apache-2.0 (`libwebp`: BSD-3-Clause) |
| `rubikviz-wasm` | `wasm-bindgen` / `serde_json` | Rust ↔ JavaScript / TypeScript バインディング・シーン JSON 変換 | MIT OR Apache-2.0 |
| `rubikviz-wasm` | `gif` | ブラウザ単体での GIF89a 生成（純 Rust） | MIT OR Apache-2.0 |
| `rubikviz-wasm` | `image-webp` | ブラウザ単体でのロスレス静止画 / アニメーション WebP 生成（純 Rust） | MIT OR Apache-2.0 |

## ライセンス

[MIT License](LICENSE)

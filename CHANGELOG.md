# Changelog

このプロジェクトの注目すべき変更はすべてこのファイルに記録されます。

このフォーマットは [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に基づいており、
このプロジェクトは [Semantic Versioning](https://semver.org/lang/ja/spec/v2.0.0.html) に準拠しています。

## [Unreleased]

## [2.1.0] - 2026-12-20

### Added

- WebAssembly バインディングクレート `rubikviz-wasm`（`renderSvg` / `renderPng` / `renderWebp` / `renderGifAnimation` / `renderWebpAnimation` / `RubikvizRenderer` / `RubikvizSimulator` / `RubikvizAnimator`）および純 Rust GIF89a・ロスレス WebP（静止画・アニメーション）エンコーダを追加
- インタラクティブなブラウザシミュレーターデモ（`crates/rubikviz-wasm/demo/`：センター色付き操作ボタン・`● Rec` 録画・動画プレイヤー風シークバー・行番号付き双方向 Scene JSON・マスク/背景色/スタイル UI・SVG/PNG/WebP/GIF 書き出し）を追加
- コアの `CubeState::apply_op` および `apply_mask` を公開 API として追加
- CLI（`rubikviz-cli`）の `render` / `animate` に生のピクセル出力 `--format rgba` / `--format rgb`（`animate` は固定フレームレートで直接ストリーム書き出し、FFmpeg パイプ・Python/NumPy 連携向け）を追加
- CLI（`rubikviz-cli`）に `fontdb` ベースのクロスプラットフォームなシステムフォント自動検出・ファミリー名解決（大文字小文字無視）および環境変数 `RUBIKVIZ_FONT` を追加（解決順：`--font` > `style.font` > `RUBIKVIZ_FONT` > システムフォント自動検出）
- コアの `OutlineFont::parse_index` および `OutlineFont::has_glyph` を追加し、`.ttc`（TrueType Collection）の face index とグリフ存在確認に対応

### Changed

- CLI の `text_mode: "path"` でフォント未指定時に即エラーとせずシステムフォントへ自動フォールバックするよう変更（`style.font` でもファミリー名指定を受理）

## [2.0.0] - 2026-12-19

### Changed

- **BREAKING**: プロジェクト・クレート・CLI バイナリ名を `cubeviz` / `cubeviz-cli` から `rubikviz` / `rubikviz-cli`（バイナリ名 `rubikviz`）へリネーム（ベンチマーク用環境変数も `RUBIKVIZ_BENCH_FONT` へ変更）

### Fixed

- ベンチマーク（`bench_raster`）および統合テストでのシステムフォント探索を Windows（`%WINDIR%\Fonts` 等）・macOS（`/System/Library/Fonts`, `/Library/Fonts`）に対応
- ベンチマーク（`bench_raster`）での CPU モデル名取得を Windows（レジストリ `ProcessorNameString`）・macOS（`sysctl -n machdep.cpu.brand_string`）に対応

## [1.1.0] - 2026-12-19

### Added

- `cubeviz render` に静止画 WebP 出力（`.webp` 拡張子自動判定および `--format webp`、ロスレス VP8L・透過対応）を追加
- `cubeviz render` / `cubeviz animate` に背景色を上書きする `--background <COLOR>` オプションを追加

### Changed

- リリースワークフローで `CHANGELOG.md` の該当バージョン節を GitHub Release 本文に自動反映し、配布アーカイブへ `CHANGELOG.md` を同梱するよう変更
- ラスタライザベンチマーク（`bench_raster`）を `OutlineFont` 再利用方式に更新し、実測値をドキュメントへ反映

## [1.0.0] - 2026-12-18

### Added

- 3×3×3 ルービックキューブのステッカー配列（54 要素）とキュービー表現（`cp` / `co` / `ep` / `eo`）の相互変換およびソルバー互換の面番号・座標マッピング（`cubeviz`）
- 標準記法（`R`, `U'`, `F2` 等）、ソルバー記法（`U1`, `R3`, 対面同時回転 `U1D1` 等）、持ち替え（`x`, `y`, `z`）、中層・2層回転（`M`, `E`, `S`, `r`, `u` 等）のパーサーおよび全 45 手の回転適用
- 平行投影（`orthographic`）・透視投影（`perspective`）による 3D レンダリング、BSP ベースの遮蔽処理、途中回転（`layer_turn`）および対面同時途中回転の幾何描画
- 回転中も画角が変化しない固定外接球カメラ
- 2D 展開図（`net2d`）レイアウト、パーツ別マスク（`oll`, `pll`, `f2l`, `cross` およびカスタムマスク）、注釈機能（`label`, `highlight`, `face_arrow`, `sticker_arrow`）
- SVG バックエンド（`<text>` 出力および `ttf-parser` によるフォント非依存 `<path>` アウトライン化）
- CPU ラスタライザバックエンド（`tiny-skia` による RGBA8 フレーム生成・PNG 出力）および OS / I/O 非依存の `wasm32-unknown-unknown` ビルド対応
- アニメーションタイムライン（`AnimationTimeline`、`ease_in_out` / `linear` / `ease_out`、逆再生 `reverse`）
- JSON シーン仕様からの静止画生成（`cubeviz render`）、`--defaults` / `extends` による設定継承と 3 状態 `Patch<T>`、GIF89a / アニメーション WebP 書き出し（`cubeviz animate`）を提供する CLI（`cubeviz-cli`）
- README、サンプルシーン（`docs/examples/`）、設計書（`docs/design.md`）、マルチプラットフォーム CI および自動リリースワークフロー

[unreleased]: https://github.com/liquidcatmofu/rubikviz/compare/v2.1.0...HEAD
[2.1.0]: https://github.com/liquidcatmofu/rubikviz/compare/v2.0.0...v2.1.0
[2.0.0]: https://github.com/liquidcatmofu/rubikviz/compare/v1.1.0...v2.0.0
[1.1.0]: https://github.com/liquidcatmofu/rubikviz/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/liquidcatmofu/rubikviz/releases/tag/v1.0.0

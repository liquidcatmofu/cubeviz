# Changelog

このプロジェクトの注目すべき変更はすべてこのファイルに記録されます。

このフォーマットは [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に基づいており、
このプロジェクトは [Semantic Versioning](https://semver.org/lang/ja/spec/v2.0.0.html) に準拠しています。

## [Unreleased]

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

[unreleased]: https://github.com/liquidcatmofu/cubeviz/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/liquidcatmofu/cubeviz/releases/tag/v1.0.0

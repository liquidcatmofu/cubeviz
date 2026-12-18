# Changelog

このプロジェクトの主な変更履歴を [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に準拠して記録します。
バージョニングは [Semantic Versioning](https://semver.org/lang/ja/) に従います。

## [1.0.0] - 2026-12-18

初回リリース。3×3×3 ルービックキューブの静止画（SVG / PNG）およびアニメーション（GIF / WebP）生成ライブラリ `cubeviz` と CLI `cubeviz` を提供します。

### Added

- **コア状態モデル・操作パーサー (`cubeviz`)**
  - 3×3×3 ステッカー配列（54 要素）およびキュービー表現（`cp` / `co` / `ep` / `eo`）の相互変換（ソルバー互換の面番号 `U=0, D=1, F=2, R=3, B=4, L=5` と座標マッピング）
  - 標準記法（`R`, `U'`, `F2` 等）、ソルバー記法（`U1`, `R3`, 対面同時回転 `U1D1` 等）、持ち替え（`x`, `y`, `z`）、中層・2層回転（`M`, `E`, `S`, `r`, `u` 等）のパースと適用
  - 単面 18 手 + 対面同時 27 手の全 45 手に対する完全対応
- **3D / 2D 描画エンジン (`cubeviz`)**
  - 平行投影（`orthographic`）および透視投影（`perspective`）による 3D レンダリングと BSP ベースの正確な遮蔽処理
  - 途中回転（`layer_turn`）および対面同時途中回転の幾何描画
  - 回転中でも画角がブレない固定外接球カメラ
  - 2D 展開図（`net2d`）レイアウト
  - パーツ別マスク（`oll`, `pll`, `f2l`, `cross` およびカスタムマスク）
  - 注釈機能（`label`, `highlight`, 90° / -90° / 180° の実回転角に沿った `face_arrow` と順序バッジ, `sticker_arrow`）
  - OS / I/O 非依存設計（`--no-default-features` および `wasm32-unknown-unknown` ビルド対応）
- **出力バックエンド**
  - SVG バックエンド（`<text>` 出力および `ttf-parser` によるフォント非依存 `<path>` アウトライン化）
  - CPU ラスタライザバックエンド（`tiny-skia` による RGBA8 フレーム生成および PNG 出力、512×512 で 400+ FPS）
  - アニメーションタイムライン（`AnimationTimeline`、`ease_in_out` / `linear` / `ease_out`、逆再生 `reverse`）
- **CLI (`cubeviz-cli` / `cubeviz`)**
  - `cubeviz render`: JSON シーン仕様からの SVG / PNG 生成、`--defaults` / `extends` による設定継承と 3 状態 `Patch<T>`（未指定 / `null` 解除 / 上書き）
  - `cubeviz animate`: 手順アニメーションの GIF89a / アニメーション WebP 書き出し
  - `cubeviz --version`
- **ドキュメント・CI / Release**
  - `README.md`、サンプルシーン（`docs/examples/`）、設計書（`docs/design.md`）
  - GitHub Actions によるマルチプラットフォーム CI（Linux / macOS / Windows / `wasm32-unknown-unknown`）およびタグ起点のリリースバイナリ自動配布

[1.0.0]: https://github.com/liquidcatmofu/cubeviz/releases/tag/v1.0.0

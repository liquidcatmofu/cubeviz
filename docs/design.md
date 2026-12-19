# rubikviz 設計仕様書

## 1. 目的・基本仕様

3×3×3ルービックキューブの任意の状態を可視化する、軽量な描画ライブラリおよびCLIツールを開発する。
当面は卒業論文や発表スライド（Typst等）向けの図の生成を主目的とし、将来的には教材へのWeb組み込み（WASM）や、自動解法システム（`rubiks_cube_solver`）と接続したリアルタイム状態表示の基盤としても利用できるようにする。

| 項目 | 仕様 |
| --- | --- |
| 実装言語 | Rust |
| ライセンス | MIT |
| 対象 | 3×3×3ルービックキューブ専用（N×N×N一般化は対象外） |
| 構成 | Cargo workspace（コアライブラリ + CLI + 将来WASM/ビューア） |
| 入力形式 | Rust構造体 / JSON（シリアライズ形式は内部構造から分離） |
| 出力形式 | SVG・PNG・WebP（静止画）、GIF・アニメーションWebP（動画） |
| 描画方式 | CPU描画（GPU非必須、外部言語ランタイム非依存） |
| 性能目標 | ネイティブCPUリアルタイム描画時に 60 FPS（1フレーム 16.67 ms 以内）→ **達成済み（3 OS 実測 203〜587 FPS）** |
| 対象外 | ロボットのアーム・リフトの描画 |

---

## 2. クレート構成（Cargo Workspace）

CLIおよび将来のWASM・リアルタイムビューアをすべて「コアライブラリを利用するフロントエンド」として分離する。

```text
rubikviz/
├── Cargo.toml                  # workspace定義
├── LICENSE                     # MIT License
├── README.md                   # 使い方・生成例
├── docs/
│   ├── design.md               # 本設計書
│   └── examples/               # 生成例JSONおよびSVG/WebP出力
└── crates/
    ├── rubikviz/                # コアライブラリ（OS・I/O非依存、wasm32対応）
    ├── rubikviz-cli/            # CLIフロントエンド（render / animate、SVG/PNG/GIF/WebP出力、バイナリ名: rubikviz）
    └── rubikviz-wasm/           # cdylib + wasm-bindgen ラッパー＋ブラウザシミュレーターデモ
```

### コアライブラリ（`rubikviz`）の制約・feature構成
- `std::fs` や `std::time::Instant`、スレッドなどOS依存機能を持ち込まない。
- 入出力は構造体・`&str`・`String`・`impl Write`・バイト列で行い、ファイルパスに依存しない。
- `rubikviz-cli` の実行ファイル名は `[[bin]] name = "rubikviz"` とする。
- **feature構成**：
  - `serde`（デフォルト有効）：`SceneSpec` のJSONデシリアライズ／シリアライズ
  - `text-path`（オプショナル、CLIでは有効）：`ttf-parser` によるフォントのアウトライン（`<path>`）化
  - `raster`（オプショナル、CLIでは有効）：`tiny-skia` によるCPUラスタライズ（RGBA8 / PNG）
- コアは `cargo check -p rubikviz --target wasm32-unknown-unknown`（デフォルトおよび `--features text-path`）が通る状態を維持する。

### フォント供給とテキスト出力方式
- テキスト出力は `style.text_mode` により以下の2方式を切り替え可能とする：
  - **`text`（デフォルト）**：SVG `<text>` 要素＋`font-family` 指定で出力。依存ゼロ。
  - **`path`**：呼び出し側から `.ttf` / `.otf` / `.ttc` のバイト列（`&[u8]`）または事前パース済み `OutlineFont`（`build_draw_list_with_outline_font` / `OutlineFont::parse_index`）を注入し、`ttf-parser` でグリフの輪郭を取得して2D描画命令列の `Path`（SVG `<path>`）へ変換する。
- **CLI / JSONからのフォント指定**：
  - JSONの `style.font` にフォントファイルパス（記述元JSONからの相対パスまたは絶対パス。`.ttc` の直接パス指定時は face index 0）またはシステムフォントのファミリー名（大文字小文字無視）を指定可能。
  - CLI（`rubikviz-cli`）では `fontdb`（純Rust）により **`--font` > `style.font` > 環境変数 `RUBIKVIZ_FONT` > システムフォント自動検出（`style.font_family` 基準、`sans-serif` フォールバック）** の優先順で解決する。`.ttc`（TrueType Collection）の任意 face index はファミリー名解決経由で自動選択される。
- **エラー・境界方針**：
  - コア API で `text_mode: "path"` かつフォント未指定（`None`）、フォント読込失敗、欠落グリフ、または `text-path` feature無効時は明確なエラーを返す。CLI ではフォント未指定時に上記のシステムフォント自動検出へフォールバックし、明示指定したファイル／ファミリー名が存在しない場合や使用可能なシステムフォントが1つもない場合にエラーを返す。
  - CPUラスターバックエンド（`tiny-skia`）では描画命令に `DrawCommand::Text` が含まれる場合エラーを返す（ラベル付きシーンでは `text_mode: "path"` が必須。ラベルのないシーンは `text_mode: "text"` のままでもラスター描画可能）。
  - **初期レイアウト範囲**：英数字・記号（`0-9`, `U/D/F/R/B/L`, `'`, `+`, `-` 等）の単純横組み（`advance_width` 積み上げ、バウンディングボックス基準の中央揃え、フォント座標Y上向き→SVG座標Y下向きの反転、フォントサイズ換算）を対象とする。日本語や合字等の複雑なシェーピングは初期対象外（必要時に `rustybuzz` 等を検討）。

---

## 3. 座標系・面定義・パーツ番号

自動解法システム（`rubiks_cube_solver`）と直接連携・デバッグできるよう、面番号・基準配色・`cp/co/ep/eo`・回転記号の定義を一致させる。

### 3.1 3D座標系
右手系を採用する（キューブ中心を原点、1辺の長さを `3.0`、各キュービーを `1.0 × 1.0 × 1.0` とし、各軸 `-1, 0, +1` の3層に配置。層間の分離平面は各軸 `±0.5`）。

| 軸方向 | 面 | 面番号 | 基準色 | 色記号 |
| --- | --- | --- | --- | --- |
| `+Y` | `U` (Up) | `0` | 白 (White) | `w` |
| `-Y` | `D` (Down) | `1` | 黄 (Yellow) | `y` |
| `+Z` | `F` (Front) | `2` | 緑 (Green) | `g` |
| `+X` | `R` (Right) | `3` | 赤 (Red) | `r` |
| `-Z` | `B` (Back) | `4` | 青 (Blue) | `b` |
| `-X` | `L` (Left) | `5` | 橙 (Orange) | `o` |

> **Note**: `rubik_cube_core/cube.cpp` の操作テーブル `moves[]` の軸順は `U, D, R, L, F, B` であり、上表の面番号順（`U, D, F, R, B, L`）とは異なるため、移植・照合時は取り違えないこと。

### 3.2 展開図レイアウトと面内ステッカー番号（0..8）

```text
          +-------+
          | U (0) |
          |  白   |
  +-------+-------+-------+-------+
  | L (5) | F (2) | R (3) | B (4) |
  |  橙   |  緑   |  赤   |  青   |
  +-------+-------+-------+-------+
          | D (1) |
          |  黄   |
          +-------+
```

各面のステッカー番号は、展開図上で正面から見たときの**行優先（`row_major`：左上 `0` 〜 右下 `8`）**を標準とする。

```text
0 1 2
3 4 5
6 7 8
```

- `U`: 上=`B`, 下=`F`, 左=`L`, 右=`R`
- `D`: 上=`F`, 下=`B`, 左=`L`, 右=`R`
- `F`: 上=`U`, 下=`D`, 左=`L`, 右=`R`
- `R`: 上=`U`, 下=`D`, 左=`F`, 右=`B`
- `B`: 上=`U`, 下=`D`, 左=`R`, 右=`L`
- `L`: 上=`U`, 下=`D`, 左=`B`, 右=`F`

#### `rubiks_cube_solver` 内部配列との相互変換
`cube_transform.py` の内部配列（`solver`：角 `0..3`, 辺 `4..7`, 中央 `8`）とは以下の対応で相互変換し、往復テストで保証する。

```text
solver[j]    = row_major[[0, 2, 8, 6, 1, 5, 7, 3, 4][j]]
row_major[j] = solver[[0, 4, 1, 7, 8, 5, 3, 6, 2][j]]
```

### 3.3 パーツ番号（`cp / co / ep / eo`）とステッカー復元規則

`rubik_cube_core/cube.cpp` および `cube_transform.py` の定義に完全一致させる。
`cp[i]`・`ep[i]` は「**位置 `i` に現在入っているパーツ番号**」を表す。`co` は3値（`0, 1, 2`）、`eo` は2値（`0, 1`）をとる。

#### コーナー（8個：`0..=7`）
| 位置 `i` | 位置名 | 参照する3ステッカー順 (`k = 0, 1, 2`) | パーツ `i` の基準色順 (`corner_parts_color[i]`) |
| --- | --- | --- | --- |
| `0` | `UBL` | `U[0], B[2], L[0]` | `w, b, o` |
| `1` | `UBR` | `U[2], R[2], B[0]` | `w, r, b` |
| `2` | `UFR` | `U[8], F[2], R[0]` | `w, g, r` |
| `3` | `UFL` | `U[6], L[2], F[0]` | `w, o, g` |
| `4` | `DBL` | `D[6], L[6], B[8]` | `y, o, b` |
| `5` | `DBR` | `D[8], B[6], R[8]` | `y, b, r` |
| `6` | `DFR` | `D[2], R[6], F[8]` | `y, r, g` |
| `7` | `DFL` | `D[0], F[6], L[8]` | `y, g, o` |

※ 位置名の文字順（例：`1 = UBR`）ではなく、上表の `k = 0, 1, 2` の順序を正とする。

#### エッジ（12個：`0..=11`）
| 位置 `i` | 位置名 | 参照する2ステッカー順 (`k = 0, 1`) | パーツ `i` の基準色順 (`edge_parts_color[i]`) | 区分 |
| --- | --- | --- | --- | --- |
| `0` | `BL` | `B[5], L[3]` | `b, o` | 中段 (E層) |
| `1` | `BR` | `B[3], R[5]` | `b, r` | 中段 (E層) |
| `2` | `FR` | `F[5], R[3]` | `g, r` | 中段 (E層) |
| `3` | `FL` | `F[3], L[5]` | `g, o` | 中段 (E層) |
| `4` | `UB` | `U[1], B[1]` | `w, b` | 上段 (U層) |
| `5` | `UR` | `U[5], R[1]` | `w, r` | 上段 (U層) |
| `6` | `UF` | `U[7], F[1]` | `w, g` | 上段 (U層) |
| `7` | `UL` | `U[3], L[1]` | `w, o` | 上段 (U層) |
| `8` | `DB` | `D[7], B[7]` | `y, b` | 下段 (D層) |
| `9` | `DR` | `D[5], R[7]` | `y, r` | 下段 (D層) |
| `10` | `DF` | `D[1], F[7]` | `y, g` | 下段 (D層) |
| `11` | `DL` | `D[3], L[7]` | `y, o` | 下段 (D層) |

#### ステッカー復元式（ソルバー完全互換）
```text
corner_color[i][k] = corner_parts_color[cp[i]][(k + co[i]) % 3]   // k = 0, 1, 2
edge_color[i][k]   = edge_parts_color[ep[i]][(k + eo[i]) % 2]     // k = 0, 1
```

### 3.4 回転記号と右手系の角度符号規約

トークンは空白区切りとし、以下の両記法をパーサで受け付ける。
- **標準記法（WCA準拠）**：単面 `U, D, F, R, B, L`、中層 `M, E, S`、全体回転 `x, y, z`（各々サフィックスなし=`+90°`、`2`=`180°`、`'`=`-90°`）
- **ソルバー記法**：`U1, U2, U3`（`1`=+90°時計回り, `2`=180°, `3`=-90°反時計回り）および**対面同時回転**（`U1D1`, `R2L3`, `F1B2` 等）

#### 右手系の軸角対応
右手系の正角（軸の正方向から原点を見て反時計回り）との対応を以下で固定する。

| 操作 | 回転軸 | 対象層 | `1` / サフィックスなしの右手系角度 |
| --- | --- | --- | --- |
| `R` / `R1` | `X` | `+1` (`pos`) | `-90°` |
| `L` / `L1` | `X` | `-1` (`neg`) | `+90°` |
| `M` | `X` | `0` (`mid`) | `+90°`（`L` と同方向） |
| `x` | `X` | 全層 | `-90°`（`R` と同方向） |
| `U` / `U1` | `Y` | `+1` (`pos`) | `-90°` |
| `D` / `D1` | `Y` | `-1` (`neg`) | `+90°` |
| `E` | `Y` | `0` (`mid`) | `+90°`（`D` と同方向） |
| `y` | `Y` | 全層 | `-90°`（`U` と同方向） |
| `F` / `F1` | `Z` | `+1` (`pos`) | `-90°` |
| `B` / `B1` | `Z` | `-1` (`neg`) | `+90°` |
| `S` | `Z` | `0` (`mid`) | `-90°`（`F` と同方向） |
| `z` | `Z` | 全層 | `-90°`（`F` と同方向） |

- 例：`U1D1` の途中経過は `axis: Y` で `pos: -θ, neg: +θ`、`U1D3` は `pos: -θ, neg: -θ`。
- `LayerTurn` は視覚的な途中回転のみを表す。アニメーション等で**各操作の目標角**（例：`R1` は `-90°`、`R2` は `-180°`、`R2L1` は `pos: -180°, neg: +90°`）に到達した時点で、呼び出し側が離散操作を `CubeState` へ確定反映し、`LayerTurn` を `None` に戻す。

---

## 4. データモデル・責務境界・組み込みデフォルト

教材・論文での「物理的に成立しない配色」「一部パーツのグレーアウト・マスク」を自然に扱うため、**描画エンジンが受け取る正規表現は54枚のステッカー配列**とし、`cp/co/ep/eo` や回転記号列はその正規表現を生成・更新する入力ビルダーとして分離する。

### 変換順序
```text
CubeState → LayerTurn → Pose → View
```

- **全体回転 `x / y / z` の扱い**：`moves` 内に記述された `x/y/z` は、固定面フレーム（`U, D, F, R, B, L`）上での**54枚ステッカーの置換**（センター色も移動する）として処理する。後続の `R` 等は回転後の基準面に対して適用される。一方、`Pose` はキューブ全体の3D表示姿勢のみを変更し、`CubeState` は書き換えない。
- **`net2d`（展開図）モードの扱い**：`LayerTurn`・`Pose`・`camera`・`projection` は無視し、離散状態 `CubeState` を2D展開図として描画する。

### 構成要素

| 型 | 役割 | 主な内容・境界条件 |
| --- | --- | --- |
| `Sticker` | 1枚のステッカー状態 | `White`..`Orange` / `Gray` / `Hidden`(非表示) / `Rgb(u8, u8, u8)` |
| `CubeState` | 54枚のステッカー状態 | `[[Sticker; 9]; 6]`。`solved()`, `from_moves()`, `from_cubie(&CubieState)` / `from_cubie_parts(cp, co, ep, eo)` を提供 |
| `LayerTurn` | 途中の部分回転（任意） | 回転軸（`X`/`Y`/`Z`）と3層（`neg: -1, mid: 0, pos: +1`）の右手系回転角（deg） |
| `Pose` | キューブ全体の表示姿勢 | 排他的な3形式：`UpFront { up, front }`（有効な24姿勢）/ `Quat([x, y, z, w])` / `EulerDeg([rx, ry, rz])`（適用順 `Rz * Ry * Rx`） |
| `View` | 視点・投影・レイアウト | `mode`: `"3d"` / `"net2d"`、`projection`: `"orthographic"` / `"perspective"`。カメラ球面座標：`azimuth_deg`（`+Z` 正面を `0°` とし `+Y` 軸周りに `+X` 方向へ正）、`elevation_deg`（`XZ` 平面を `0°` とし `+Y` 方向へ正、`-90°..=+90°`）。上方向は `+Y`、`|dot(view_dir, +Y)| > 0.999` のとき `-Z` へフォールバック |
| `Style` | 外観設定 | パレット、線幅、ステッカー余白・角丸、背景色、サイズ、`text_mode`（`text` / `path`）、`font_family` / `font` |
| `Annotation` | 注釈・装飾 | `label`（ステッカー上文字）、`highlight`（ステッカー枠強調）、`face_arrow`（実回転角 +90°/`cw`, -90°/`ccw`, 180°/`180` に一致した面回転矢印＋任意の順番バッジ `label`・`color`）、`sticker_arrow`（置換矢印＋任意 `color`）。`label`・`highlight` は親ステッカーと**同一のBSP順**で描画し、他層に隠れる場合は正しく遮蔽する。矢印・バッジは前面のオーバーレイ層に描画する |
| `Scene` | 描画対象の集約 | `state`, `layer_turn`, `pose`, `view`, `style`, `annotations` |
| `AnimationTimeline` | アニメーション補間 | 開始 `Scene`（初期 `layer_turn` はクリアされる）・回転記号列・`AnimConfig`（`fps`, `move_duration_ms`, `pause_ms`, `start_hold_ms`, `end_hold_ms`, `easing`: `Linear`/`EaseInOut`, `reverse`）から任意のフレーム時点の `Scene` を O(log N) で生成。各位相は累積 ms から端数キャリーでフレーム数を算出（180°手は `×1.4` 時間延長）、目標角到達で離散状態を確定反映 |

### 組み込みデフォルト値
外部デフォルト・個別JSONで省略された項目は以下の値を採用する。

| 項目 | 組み込みデフォルト |
| --- | --- |
| `view.mode` / `projection` | `"3d"` / `"orthographic"` |
| `view.camera` | `azimuth_deg: 35.0`, `elevation_deg: 25.0`, `distance: 8.0`, `fov_deg: 35.0`, `near: 0.1` |
| `pose` | `up: "U"`, `front: "F"`（無回転） |
| `style.width` / `height` | `400` / `400` |
| `style.background` | `"transparent"` |
| `style.stroke_width` / `sticker_gap` / `corner_radius` | `2.0` / `0.08`（キュービー幅比）/ `0.06` |
| `style.text_mode` / `font_family` | `"text"` / `"sans-serif"` |
| `style.palette` | `w: #FFFFFF`, `y: #FFD500`, `g: #009B48`, `r: #B71234`, `b: #0046AD`, `o: #FF5800`, `gray: #9E9E9E`, `body: #1A1A1A` |

---

## 5. 描画パイプラインと遮蔽処理

```mermaid
flowchart LR
    A[Scene] --> B{レイアウト}
    B -->|3D立体図| C[キュービー形状生成<br/>LayerTurn / Pose 適用]
    C --> D[カメラ変換・投影<br/>BSP遮蔽ソート・背面カリング<br/>本体・ステッカー・ラベル統合]
    B -->|2D展開図| E[展開図2D配置<br/>ステッカー・ラベル]
    D --> F[前面オーバーレイ<br/>回転矢印・置換矢印]
    E --> F
    F --> G[2D描画命令列<br/>Polygon / Path / Text]
    G --> H[SVGバックエンド]
    G --> I["CPUラスターバックエンド<br/>(tiny-skia: RGBA8 / PNG)"]
    I --> J["CLIエンコーダ<br/>(静止画 WebP / 動画 GIF89a・WebP)"]
```

### 3Dフィット計算（固定カメラ）
- 3D立体図では、回転・姿勢変更によってキューブが画面内で伸縮・移動する「ブリージング」を防ぐため、毎フレームの実ポリゴン境界ではなく**回転不変のキューブ外接球（`r = 2.60`）**を基準にスケールとセンタリングを行う（前面オーバーレイが外接球を超える場合のみ対称拡張）。
- ※ 透視投影でカメラ距離が外接球半径以下（`distance <= 2.60`）の場合は外接球投影が成立しないため、実ポリゴン境界によるフィットへフォールバックする。

### 遮蔽処理（分離平面に基づくBSP方式）
同時に回転できる軸を**1軸まで**と制約することで、3つの層（`-1`, `0`, `+1`）は2枚の平行な分離平面（`coord = ±0.5`）で完全に分離される。**透視投影と平行投影で判定基準を分ける**ことで、どちらの投影でも厳密な描画順を保証する。

1. **透視投影（`perspective`）のBSP順**
   - カメラのキューブローカル座標の回転軸成分 `c` と分離平面 `±0.5` を比較する：
     - `c < -0.5`：`+1` → `0` → `-1`
     - `-0.5 <= c <= +0.5`：`-1` と `+1`（両外層）を先に描き、最後に `0`（中央層）を描く
     - `c > +0.5`：`-1` → `0` → `+1`
   - 各層内の9キュービーは、カメラ座標をその層の回転角だけ**逆回転**し、残り2軸の分離平面（`±0.5`）に対して上と同じ1D BSP規則を適用する。
2. **平行投影（`orthographic`）のBSP順**
   - 視点が無限遠にあるため、原点からカメラへ向かう単位方向ベクトル `v` の各成分の符号で決定する：
     - `v_axis >= 0`：`-1` → `0` → `+1`
     - `v_axis < 0`：`+1` → `0` → `-1`
   - 各層内の9キュービーも、方向ベクトル `v` をその層の回転角だけ**逆回転**し、残り2軸の符号で順序を決定する。
3. **面・切断面・ステッカー・ラベルの重なり規則**
   - 同一層内の隣接キュービー同士の共有面は生成しない。
   - 層間の切断面（`±0.5` 上の内側の黒い面）は、隣接層との相対角 `delta` を `((delta % 90.0) + 90.0) % 90.0` で正規化し、`eps = 1e-4°` 以内で90°の倍数でないときのみ**層ごとの3×3一体ポリゴン（1枚の黒い正方形）**として生成する。背面カリングは厳密不等号 `dot(normal, to_camera) > 0.0` を用い、分離平面上にカメラがある直交ケースは非描画とする。
   - 1つの可視面内での描画順は **「黒い本体面（＋隙間防止の同色極細ストローク）→ ステッカー面 → 輪郭線 → 枠強調・ステッカーラベル」** で固定する。
   - 角度 `0°` / `90°` / 負角 / `480°`、真横視点、分離平面 `±0.5` 上のカメラを境界テストとして検証する。

---

## 6. JSONスキーマ案・デフォルト継承と検証規則

論文やスライドで数十枚の図を統一デザインで管理しやすくするため、**組み込みデフォルトに加え、外部のデフォルト設定を別途指定・継承できる仕組み**を設ける。

### デフォルト設定の分離と3状態マージ規則
- **3状態パッチ（`Patch<T>`）**：JSON入力用DTO（`SceneSpec`）では、各オプショナル項目を「**省略（`Missing`：親を継承） / `null`（`Clear`：解除して未設定・組み込みデフォルトへ戻す） / 値（`Set(T)`：上書き）**」の3状態で保持する。これにより親の `layer_turn` や `mask`、`moves`、`annotations` を子JSONで明示的に解除できる。
- **排他グループ単位の置換**：
  - `state` の初期状態（`cubie` vs `stickers`）は排他グループとして扱い、同一JSON内では `Set` 同士の同時指定のみエラーとする（`null` による `Clear` と別メンバーの `Set` の併用は許可）。マージ時に子が一方を指定したら親の初期状態グループごと置換する。
  - `pose` の表現形式（`up/front` vs `quat` vs `euler_deg`）も同様に排他グループ単位で置換する（`up/front` 同士はフィールド単位マージ）。
- **コアとCLIの責務分離**：
  - `rubikviz`（コア）：ファイルI/Oを持たず、`SceneSpec` 同士のディープマージと `Scene` への解決ロジックのみを提供する。
  - `rubikviz-cli`（CLI）：ファイル読み込み、相対パス解決、循環参照チェックを担当する。
- **指定方法と優先順位（後勝ち）**：
  1. **CLIオプション**：`rubikviz render fig01.json --defaults thesis-defaults.json -o fig01.svg`（複数指定時は左から順に適用）
  2. **JSON内の `extends`**：単一文字列 `"extends": "./thesis-defaults.json"`（記述元ファイルからの相対パス解決、循環参照はエラー）
  ```text
  組み込みデフォルト < CLI --defaults < JSON内の extends（親→子） < 個別JSON本体 < CLI明示上書き（--font / --background 等）
  ```
- **フィールド単位のマージ**：`style` / `view` / `camera` / `palette` / `animation` 等のオブジェクトはフィールド単位でディープマージし、`annotations` や `state.moves` は明示指定時に置換（`null` で解除、省略で継承）する。

### `state` の適用順と検証規則
1. **初期状態（排他）**：`cubie`（`cp, co, ep, eo` の4配列すべて必須）または `stickers`（54文字文字列、または6×9配列。省略時は `solved`）。
   - 54文字文字列の面順は **`U, D, F, R, B, L`**（各面 `row_major` `0..=8`）、文字集合は `w, y, g, r, b, o`（6色）、`x`（グレー）、`.`（非表示）。任意RGBが必要な場合は6×9配列で `#RRGGBB` 文字列を指定できる。
2. **手順適用**：`moves` が指定されていれば初期状態へ順に適用する。
3. **マスク適用**：`mask` が指定されていれば最後に適用する（対象外ステッカーを `Gray` 化）：
   - `"oll"`：Uセンター色と同じステッカーのみ保持
   - `"pll"`：U面（9枚）＋上段側面（12枚）を保持
   - `"f2l"`：D面（9枚）＋下2段側面（24枚）を保持
   - `"cross"`：D面十字（5枚）＋隣接する下段中央側面（4枚）を保持

### `animation` セクション（`rubikviz animate`）
- `SceneSpec` にオプショナルな `animation` オブジェクト（`moves`, `reverse`, `fps`, `move_ms`, `pause_ms`, `start_hold_ms`, `end_hold_ms`, `easing`）を記述でき、`rubikviz render` では無視されるため1つのJSONから静止画・アニメーション双方を生成可能。
- CLIオプション（`--moves`, `--reverse`, `--fps` 等）が指定された場合はJSONの値を上書きする。GIF/WebPエンコード時は連続する同一静止フレームを1枚に統合し、表示時間を合算してファイルサイズを抑える。

### 検証の分離（構造検証 vs 物理的成立性検証）
- **構造検証（常に必須・未知フィールドは原則エラー `deny_unknown_fields`）**：
  - 配列長（コーナー8・エッジ12・ステッカー54）、番号範囲（`cp: 0..=7`, `co: 0..=2`, `ep: 0..=11`, `eo: 0..=1`）、注釈インデックス `0..=8`
  - 数値範囲：NaN/Inf 禁止、`width > 0`, `height > 0`, `stroke_width >= 0`, `0 <= sticker_gap < 0.5`, `0 <= corner_radius <= 0.5`, `0 < fov_deg < 180`, `distance > near > 0`, `-90 <= elevation_deg <= 90`
  - `pose` の `up/front` は同面・対面を禁止（有効な24姿勢のみ）
  - 文字集合・回転記号の構文
- **物理的成立性検証（オプショナル）**：
  - パーツの重複チェック、`sum(co) % 3 == 0`、`sum(eo) % 2 == 0`、置換パリティ一致。
  - 教材向けの不完全・非物理図を許容するため、デフォルトでは要求せず、明示的な `state.cubie` 初期状態に対して**マスク適用前**に実行する検証API（`validate_solvable()` / CLI `--validate-solvable`）として分離する（`state.stickers` には適用しない）。

### 最小記述の例
```json
{
  "state": {
    "moves": "R U R' U'"
  }
}
```

### フル指定のイメージ
```json
{
  "extends": "./thesis-defaults.json",
  "state": {
    "moves": "U1D3 R2",
    "mask": "oll"
  },
  "layer_turn": {
    "axis": "y",
    "angles_deg": { "pos": -35.0, "mid": 0.0, "neg": -35.0 }
  },
  "pose": {
    "up": "U",
    "front": "F"
  },
  "view": {
    "mode": "3d",
    "projection": "orthographic",
    "camera": { "azimuth_deg": 35.0, "elevation_deg": 25.0 }
  },
  "style": {
    "width": 400,
    "height": 400,
    "background": "transparent",
    "stroke_width": 2.0,
    "text_mode": "path",
    "font": "./fonts/Inter-Bold.ttf"
  },
  "annotations": [
    { "type": "label", "face": "U", "index": 4, "text": "U" },
    { "type": "highlight", "face": "U", "index": 2, "color": "#FF0000" },
    { "type": "face_arrow", "face": "U", "direction": "cw", "label": "1" },
    { "type": "face_arrow", "face": "R", "direction": "180", "label": "2" },
    { "type": "sticker_arrow", "from": ["U", 0], "to": ["U", 2] }
  ],
  "animation": {
    "moves": "U1D3 R2",
    "reverse": false,
    "fps": 30,
    "move_ms": 350,
    "pause_ms": 80,
    "start_hold_ms": 300,
    "end_hold_ms": 600,
    "easing": "ease-in-out"
  }
}
```

---

## 7. 開発ロードマップと性能実測結果

| 段階 | 状態 | 内容 | 完了条件・実績 |
| --- | :---: | --- | --- |
| 1 | 完了 | Workspace構築・データモデル・座標系・状態操作（回転記号・`cp/co/ep/eo`） | `rubik_cube_core` 全45手および `solver`↔`row_major` 往復変換テスト通過 |
| 2 | 完了 | 3D形状生成・座標投影・BSP遮蔽ソート（平行/透視）・展開図レイアウト | 2D描画命令列＋境界視点（0°/90°/負角/真横/分離平面上）テスト通過 |
| 3 | 完了 | SVGバックエンド | 完成・スクランブル・部分回転状態のSVG出力をプレビュー確認済み |
| 4 | 完了 | JSON入出力（`Patch<T>` マージ・`extends`・`--defaults`）・CLI（`rubikviz render`） | 共有デフォルト＋個別JSONからのSVG生成・循環検知テスト通過 |
| 5 | 完了 | マスク・注釈（文字・強調・実回転角矢印・バッジ）・フォントパス化（`ttf-parser`） | `<text>` 0個の環境非依存SVG出力をプレビュー確認済み |
| 6 | 準備完了 | 卒業論文の図の生成・Typst組み込み検証 | 必要機能は実装済み（実論文への組み込みは随時） |
| 7 | 完了 | CPUラスター描画（`tiny-skia`）・PNG出力・60 FPS 性能測定 | 下記実測で 60 FPS（16.67 ms/frame）を4倍以上の余裕で達成 |
| 8 | 一部完了 | アニメーション生成（GIF / WebP・`reverse`・JSON `animation`）および WASM クレート（`rubikviz-wasm` + ブラウザシミュレーターデモ）完了。リアルタイム通信・`rubiks_cube_solver` 連携は今後 | `rubikviz animate` / `rubikviz-wasm` (`wasm32-unknown-unknown` ビルド・ユニットテスト) 確認済み |

### 60 FPS 性能実測結果（段階7）
- 計測条件：`cargo run --release -p rubikviz --features "text-path raster" --example bench_raster`、AA ON、毎フレーム部分回転 `U1D3` 角度更新＋矢印（`OutlineFont` 再利用）、SVG/PNGエンコードなし、ウォームアップ100フレーム＋計測1000フレーム。

| 環境 | ケース | 平均 (ms) | p95 (ms) | FPS | 60 FPS目標 (≤16.67ms) |
| --- | --- | ---: | ---: | ---: | :---: |
| Windows x86_64（Core i9-13980HX） | 512×512 ラベルなし | 1.70 | 1.85 | 586.7 | PASS |
| Windows x86_64（Core i9-13980HX） | 512×512 ラベルあり（パス化・再利用） | 1.76 | 1.95 | 567.1 | PASS |
| Windows x86_64（Core i9-13980HX） | 800×800 ラベルなし | 2.67 | 2.90 | 374.4 | PASS |
| Windows x86_64（Core i9-13980HX） | 800×800 ラベルあり（パス化・再利用） | 2.76 | 2.99 | 363.0 | PASS |
| Linux x86_64（Core i3-12100F） | 512×512 ラベルなし | 1.97 | 2.14 | 509.0 | PASS |
| Linux x86_64（Core i3-12100F） | 512×512 ラベルあり（パス化・再利用） | 2.01 | 2.14 | 498.0 | PASS |
| Linux x86_64（Core i3-12100F） | 800×800 ラベルなし | 3.07 | 3.27 | 325.4 | PASS |
| Linux x86_64（Core i3-12100F） | 800×800 ラベルあり（パス化・再利用） | 3.17 | 3.36 | 315.4 | PASS |
| macOS aarch64（M1 MacBook Air） | 512×512 ラベルなし | 3.11 | 3.32 | 321.2 | PASS |
| macOS aarch64（M1 MacBook Air） | 512×512 ラベルあり（パス化・再利用） | 3.18 | 3.39 | 314.9 | PASS |
| macOS aarch64（M1 MacBook Air） | 800×800 ラベルなし | 4.88 | 5.21 | 205.1 | PASS |
| macOS aarch64（M1 MacBook Air） | 800×800 ラベルあり（パス化・再利用） | 4.92 | 5.27 | 203.1 | PASS |

---

## 8. 今後の課題（段階8後半）

- リアルタイム表示時の通信プロトコル（TCP / WebSocket / stdin、JSON / CBOR 等）とネイティブビューア実装
- `rubiks_cube_solver` とのリアルタイム連携

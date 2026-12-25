# LrcStudio

<p align="center">
  <strong>軽量な Windows デスクトップ逐字歌詞・漢字振り仮名・ローカル AI 歌詞スタジオ</strong>
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-Hans.md">简体中文</a> ·
  <a href="README.zh-Hant.md">繁體中文</a> ·
  <strong>日本語</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Built%20with-AI%20Generated-7c3aed?style=flat-square" alt="AI Generated" />
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078d4?style=flat-square" alt="Windows" />
  <img src="https://img.shields.io/badge/Backend-Rust%20%2B%20Tauri%20v2-orange?style=flat-square" alt="Rust + Tauri v2" />
  <img src="https://img.shields.io/badge/Frontend-React%20%2B%20TypeScript-61dafb?style=flat-square" alt="React + TypeScript" />
  <img src="https://img.shields.io/badge/License-MIT-22c55e?style=flat-square" alt="MIT License" />
</p>

> [!IMPORTANT]
> **AI 開発プロジェクトに関する明記（AI-Authored Project）**
> 本プロジェクトは、人間が手書きしたものではなく **AI によって設計・実装されたプロジェクト** です。要件定義・実機検証・動作確認は人間のメンテナーが行いましたが、アーキテクチャ設計、Rust バックエンド、React フロントエンド、およびテストの大半は AI によって生成・改善されています。ご利用や改変の際は重要なコードをご確認のうえお使いください。Issue や PR も歓迎します。

---

## 概要

**LrcStudio** は、**Rust + Tauri v2 + React** で構築されたオープンソースの Windows 向けデスクトップ歌詞＆ローカル歌詞管理ツールです。Windows ネイティブの **SMTC（システムメディアトランスポートコントロール）** を通じて **NetEase Cloud Music、QQ Music、Apple Music** などの再生情報をリアルタイムに取得し、逐字／同期歌詞と翻訳を AI フレンドリーなテキストファイルとしてローカル保存します。さらにオフラインの **日本語漢字振り仮名（ルビ）＆ヘボン式ローマ字生成エンジン** を内蔵しています。

---

## 主な機能

### 1. マルチプレイヤー SMTC 連携＆ 60fps 高精度補間
- **主要 Windows プレイヤーに対応**：WinRT SMTC（`windows` crate）から曲名・アーティスト・アルバム・ジャケット・再生位置を取得。「自動判定」モードでは音楽プレイヤーを優先し、ブラウザ動画による割り込みを防止します（QQ Music / NetEase / Apple Music の個別固定も可能）。
- **Apple Music 海外ストアの英訳・ローマ字曲名を自動解決**：日本以外のストアで `Show` → `唱`、`Spinning Globe` → `地球儀`、`Gurenge` → `紅蓮華` のように翻訳・ローマ字表記になる場合でも、再生時間とクロスリージョン検索で原題・原アーティストを自動解決してから歌詞を照合します。
- **60fps なめらかカラオケ表示**：SMTC のタイムライン基準点＋ローカル単調クロック補間で滑らかに描画。全体および曲単位のミリ秒オフセット補正に対応。

### 2. 逐字・翻訳優先のマルチソース歌詞取得
- **ローカルライブラリを最優先**：保存済みのローカル歌詞を常に優先し、ユーザーや AI が編集した内容を上書きしません。
- **優先ソース切替可能**：
  - デフォルトで **NetEase Cloud Music**（YRC 逐字 / LRC＋翻訳）を優先し、設定から **QQ Music**（純 Rust 製 QRC 復号器）優先へも切替可能；
  - 翻訳付きバージョンを優先し、タイムスタンプが一致する場合はクロスソースでの翻訳マージにも対応；
  - 手動検索では **LRCLIB** フォールバックや `.lrc` / Enhanced LRC / 平文 `.qrc` の直接インポートにも対応。
- **誤マッチ防止スコアリング**：アーティスト優先 → 再生時間照合 → アルバム一致で採点し、`Various Artists` / `群星` などのプレースホルダやタイムライン欠損データを自動除外します。

### 3. AI フレンドリーなローカル多ファイル保存＆ホットリロード
各曲は古い順に採番された 5 桁の数字フォルダ（`data/lyrics/00001/`、`00002/`…、`99999` を超えると自動で桁拡張）にプレーンテキストで保存され、ルート直下の `data/lyrics/index.json` で楽曲一覧を管理するため AI による番号指定・一括校正にも最適です。さらに **`notify` によるファイル監視**で外部エディタや AI による編集を即座に反映します：

```text
data/lyrics/
├── index.json                   # 楽曲マスター索引（番号 → 曲名・アーティスト・アルバム・種別・付随ファイル）
├── custom_readings.toml         # グローバルカスタム読み辞書
└── 00001/                       # 古い順に採番される 5 桁の連番フォルダ
    ├── lyric.lrc                # 原文歌詞（Enhanced LRC 逐字 / 標準 LRC）
    ├── trans.lrc                # 行単位の翻訳（AI 翻訳テンプレート生成＆自動コピー対応）
    ├── ruby.lrc                 # 漢字ルビ（人間・AI 双方に読みやすい {漢字|かんじ} 形式）
    ├── roma.lrc                 # ローマ字 / 音訳（ルビ再生成時に自動同期）
    └── meta.json                # 楽曲メタデータ・取得元・曲別オフセット
```

### 4. 誤表記を防ぐオフライン日本語振り仮名エンジン
- 内蔵 `lindera`（IPADIC）形態素解析＋`jmdict-furigana` 漢字単位マッピング＋送り仮名分離により、送り仮名をルビに含めず、中国語曲への誤付与も防ぎます。
- **Unicode 文字単位の厳密検証**：`ruby.lrc` 読み込み時に本文を復元し `lyric.lrc` と1文字ずつ照合。編集ミスで原文がずれた行は誤った文字へルビを振らず保護し、ワンクリック修復が可能です。
- **クリック編集＆カスタム辞書**：メイン画面の漢字をクリックして読みを編集でき、`custom_readings.toml` に登録できます（`{宇宙|そら}`、`{運命|さだめ}` など J-Pop 特有の当て字に便利）。

### 5. カスタマイズ可能なデスクトップ歌詞＆多言語 UI
- 枠なし透過・最前面表示・タスクバー非表示・クリックスルー対応。タスクバー上中央固定、画面上部中央固定、自由配置（位置記憶）を選べます。
- メイン歌詞・振り仮名・ローマ字・翻訳・次行プレビューごとに Windows システムフォントとサイズを個別設定可能。メイン画面の `85%–180%` ズーム、UI フォント設定、**ウィンドウを閉じる時にシステムトレイへ最小化 / 終了** 切替にも対応。
- **4 言語 UI（自動判定対応）**：Windows の表示言語を自動判別し、設定から **日本語 / English / 简体中文 / 繁體中文** をいつでも切り替えられます。

---

## プレイヤー設定（Windows SMTC の有効化）

| プレイヤー | 設定手順 |
| :--- | :--- |
| **NetEase Cloud Music** | 設定 → 一般 / 再生設定 →「システムメディアコントロール (SMTC)」をオン |
| **QQ Music** | 設定 → 一般設定 →「システムメディアトランスポートコントロール (SMTC)」をオンにして再起動 |
| **Apple Music (Windows)** | 標準で Windows SMTC に対応（設定不要・海外ストア曲名も自動解決） |
| **その他プレイヤー** | Spotify、Foobar2000（SMTC プラグイン併用）、MusicBee、YesPlayMusic などは「自動判定」でそのまま連携可能 |

---

## ショートカット

| ショートカット | 対象 | 機能 |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | グローバル | デスクトップ歌詞のクリックスルーロック切替 |
| `Ctrl + ホイール` / `Ctrl + ±` | メイン画面 | メイン UI のズーム（`85%–180%`） |
| `Ctrl + 0` | メイン画面 | メイン UI のズームを `100%` にリセット |
| システムトレイメニュー | グローバル | メイン画面表示、歌詞表示切替、ロック切替、フォルダを開く、終了 |

---

## ダウンロードと利用方法

1. [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) から **`LrcStudio-windows-x64-portable.zip`** をダウンロードします（MSVC 静的リンク版のため追加 DLL 不要）。
2. 任意のフォルダ（例：`D:\Apps\LrcStudio\`）に解凍し、**`lrc-studio.exe`** をダブルクリックして起動します（Windows 10/11 には WebView2 が標準搭載されています）。
3. 歌詞データや設定は実行ファイルと同じフォルダ内の `data\` にポータブル保存されます。

---

## ソースからのビルド

```powershell
# フロントエンド依存関係のインストール
npm install

# 開発モード起動
.\scripts\dev.ps1

# スタンドアロン Release バイナリのビルド（dist/ 内蔵）
.\scripts\build.ps1
```

出力先：`src-tauri\target\release\lrc-studio.exe`
*（注：`x86_64-pc-windows-gnu` でビルドした場合は同じフォルダの `WebView2Loader.dll` も併せて配置してください。MSVC ビルドおよび GitHub Releases 版では静的リンクされています。）*

---

## ライセンスと免責事項

- 本プロジェクトは [MIT License](LICENSE) の下で公開されています。
- 個人の学習・デスクトップ歌詞表示・ローカル歌詞整理を目的としています。歌詞・翻訳・ジャケット画像の著作権は各権利者および各プラットフォームに帰属します。
- 改めて明記します：本プロジェクトは主に **AI によって生成されたもの** であり、無保証（AS-IS）で提供されます。

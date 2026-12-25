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

### 1. マルチプレイヤー SMTC 連携・クロック平滑化・プレイヤー別オフセット
- **主要 Windows プレイヤーに対応**：WinRT SMTC（`windows` crate）から曲名・アーティスト・アルバム・ジャケット・再生位置を取得。「自動判定」モードでは音楽プレイヤーを優先しブラウザ動画による割り込みを防止します（QQ Music / NetEase / Apple Music の個別固定も可能）。
- **Apple Music 海外ストア曲名の自動解決**：`Show` → `唱`、`Spinning Globe` → `地球儀` のように翻訳・ローマ字表記になる場合も、再生時間照合とクロスリージョン検索で原題・原アーティストを自動解決します。
- **120fps 平滑補間＆曲切替 `0:00` ゲート**：曲切替直後に前曲の末尾タイムスタンプが残留して最終行が一瞬表示される現象を防止。**Apple Music / QQ Music / NetEase ごとに独立した全体オフセット**＋曲別オフセットを 400ms デバウンス付きで快適に調整できます。

### 2. 逐字・翻訳優先のマルチソース検索・プレビュー＆暗号化 QRC 自動復号
- **ローカル優先＆再生・編集の分離**：左リストをクリックしてもデスクトップ歌詞の再生を中断せず独立編集可能。再生切替ボタン `▶` や再生中の曲へジャンプするボタンも搭載。
- **優先ソース切替＆インラインプレビュー**：
  - デフォルトで **NetEase Cloud Music**（YRC 逐字 / LRC＋翻訳）を優先し、設定から **QQ Music**（純 Rust 製 QRC 復号器・孤立 `(ms,dur)` ゴミタグ自動除去付き）優先へ切替可能；
  - 手動検索では **LRCLIB** フォールバック・**折りたたみ式歌詞プレビュー＆品質バッジ**に対応し、`.lrc` / Enhanced LRC / 平文 `.qrc` に加え **QQ Music ローカル暗号化 `.qrc`（`_qm.qrc`）の自動復号インポート**（`QMC1 + 11B + 3DES + Zlib`）にも対応。
- **誤マッチ防止＆異常データ除去**：アーティスト優先 → 再生時間 → アルバム一致で採点し、`Various Artists` / `群星`、NetEase JSON メタ行、全 `00:00` テキスト、クレジットのみ歌詞を自動除外します。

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
    ├── roma.lrc                 # 日本語ヘボン式 / 韓国語標準ローマ字（自動同期対応）
    └── meta.json                # 楽曲メタデータ・取得元・曲別オフセット
```

### 4. オフライン日本語ルビ＆韓国語ローマ字エンジン
- **日本語振り仮名**：内蔵 `lindera`（IPADIC）＋`jmdict-furigana`＋送り仮名分離により、取得元の読みを尊重しつつ中国語曲への誤付与を厳格に防止します。
- **韓国語ローマ字（Revised Romanization）**：連音化・鼻音化・流音化・口蓋音化・激音化に対応した純 Rust 実装で、すっきりした下部ローマ字行（`roma.lrc`）のみを生成します。
- **Unicode 文字単位の厳密検証＆クリック編集**：`ruby.lrc` の原文ずれを検出・保護し、ワンクリック修復や `custom_readings.toml` へのカスタム読み登録が可能です。

### 5. 120fps Apple Music 風鑑賞モード・デスクトップ歌詞＆多言語 UI
- **120fps 鑑賞モード**：上部バーからワンクリックで切替。動的ブラー背景、臨界減衰スプリングによる波状スクロール、距離ブラー（ホバーで鮮明化）、ルビ同期スイープ、折りたたみ式 `<` / `×` ツールバー、ネイティブ 1:1 ズーム、および編集画面・デスクトップ歌詞から独立したメイン歌詞（`Ctrl + ホイール`）・翻訳フォントサイズ調整を備えます。
- **透過クリックスルー歌詞バー**：最前面表示・タスクバー上中央固定 / 上部固定 / 自由配置に対応し、レイヤー別にシステムフォントとサイズを指定可能。
- **4 言語 UI（自動判定対応）**：Windows の表示言語を自動判別し、**日本語 / English / 简体中文 / 繁體中文** をいつでも切り替えられます。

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

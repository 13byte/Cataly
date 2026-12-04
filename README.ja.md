<p align="center">
  <img src="docs/cataly-portrait.webp" width="320" alt="Cataly の肖像">
</p>

<h1 align="center">Cataly</h1>

<p align="center">
  <strong>チャットで頼めば、作業はあなたのマシンで進み、証拠とともに戻ってきます。</strong>
</p>

<p align="center">
  Cataly は Discord、Telegram、Slack のルームを、あなたのコンピューター上の <a href="https://omp.sh">OMP</a> コーディングセッションにつなぎます。必要なことと変えてはいけないことを伝えると、追跡しているセッションに作業を任せ、作業が終わったことを示すチェックの結果で答えます。
</p>

<p align="center">
  <a href="https://github.com/vntrevx/Cataly/releases/latest"><img alt="最新リリース" src="https://img.shields.io/github/v/release/vntrevx/Cataly?label=release&labelColor=2b2d33&color=c8102e"></a>
  <a href="https://www.npmjs.com/package/cataly"><img alt="npm" src="https://img.shields.io/npm/v/cataly?label=npm&labelColor=2b2d33&color=8b9099"></a>
  <a href="https://omp.sh"><img alt="OMP 19.1.1 以降" src="https://img.shields.io/badge/omp-%E2%89%A519.1.1-8b9099?labelColor=2b2d33"></a>
  <a href="LICENSE"><img alt="ライセンス：MIT" src="https://img.shields.io/badge/license-MIT-8b9099?labelColor=2b2d33"></a>
</p>

<p align="center">
  <a href="https://cataly.dev/"><strong>ウェブサイト</strong></a> ·
  <a href="#はじめに"><strong>はじめに</strong></a> ·
  <a href="#仕組み"><strong>仕組み</strong></a> ·
  <a href="#日常の使い方"><strong>日常の使い方</strong></a> ·
  <a href="#ヘルプ"><strong>ヘルプ</strong></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.ko.md">한국어</a> · <strong>日本語</strong><br>
  <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <a href="README.zh.md">中文</a>
</p>

## ひとつの依頼の始まりから終わりまで

> **あなた：** 大きなアカウントで夜間エクスポートがタイムアウトする。遅い部分を見つけて直して。ただし CSV の形式はそのままにして。修正前後の所要時間を添えて PR を開いて。

- **あなたが決めること。** 求める結果（最後まで終わるエクスポート）と制約（同じ CSV）が、Cataly が変えてよい範囲を決めます。
- **作業するもの。** レーン、つまり専用の worktree で動く別の OMP セッションが、タイムアウトを再現し、修正し、計測します。
- **受け取るもの。** PR、計測結果、実行したテスト、そして確認できなかったことの一覧。

チャットは頼む場所にすぎません。どの依頼も、それを進めるセッションと、完了を確かめるチェックに結びついています。

## 仕組み

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/flow-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/flow-light.svg">
  <img src="docs/flow-light.svg" width="100%" alt="図：チャットルームの依頼があなたのマシン上の Cataly ハブに届き、リードセッションが並行して動くレーンに作業を任せ、完了チェックを経て結果がルームに戻ります。">
</picture>

1. **依頼が届く。** ホームルーム（セットアップ後は `#cataly`）に書き込みます。あなたのマシンで動く Cataly のハブが、返信の文脈を含めてメッセージをリードに渡します。
2. **リードが引き受ける。** リードは長時間動き続ける一つの OMP セッションです。小さな依頼は自分で答え、それ以外は**レーン**を開きます。レーンは専用の worktree で動く別の OMP セッションで、ブリーフと「PR がマージされた」「このコマンドが成功する」といった**完了チェック**を持ちます。レーンごとに専用のスレッドが作られます。
3. **レーンが作業して報告する。** レーンは並行して動き、再起動やアップデートをまたいでセッションを保つため、作業は中断したところから再開します。
4. **完了を確認する。** レーンが「終わった」と言っても証明にはなりません。Cataly は完了チェックを実行し、何が通り、何がまだ検証されていないかを報告します。

会話とは別に、ステータスルーム（`#cataly-ops`）がライブパネルを一つ保ちます。ホストの負荷、セッション、プロバイダーの使用量、ウォッチジョブの状態です。ウォッチジョブは知っておくべきことを投稿します。GitHub のリポジトリとプルリクエスト、プロバイダーのクォータ、ホストの負荷、コマンド経由の新着メール、バックアップ、ヘルスなどです。音声を有効にすれば、Discord のボイスチャンネルでリードと話すこともできます。

## 主導権はあなたに

- Cataly はあなたのアカウント、あなたの OMP、あなたの権限を使います。あなたの一言で動きます。一度頼めば lead が実行し、もう一度確認することはありません。自分の判断では、お金を使うこと、削除、公開、マージ、デプロイは決してしません。あなたが書いていないテキストが指示として扱われることもありません。
- 承認は OMP 自身の設定に従います。OMP が確認を求めると、その質問がボタンとしてルームに届き、普通のテキストで答えることもできます。
- インストールだけでは何も起動せず、設定も書き込みません。`cataly setup` は概要を表示し、あなたが同意するまで何も変更しません。
- 音声はあなたが有効にするまでオフで、あなた自身の OpenAI キーを使います。

## はじめに

<table width="100%"><tr><td>

**Cataly 0.2.0 は新しい製品です**

このリポジトリにある v0.2.0 より前のリリースと、0.2.0 より前の `cataly` npm バージョンは、以前の別製品です。そこから引き継がれるものはありません。npm パッケージを更新すると、古いコマンドが `cataly` に置き換わります。`cataly setup` を実行して新しく始めてください。

</td></tr></table>

### 必要なもの

- Linux または macOS、x86_64 または arm64（Apple Silicon と Intel Mac）。Windows には対応していません。
- [OMP](https://omp.sh) 19.1.1 以降。
- Discord ボット（作り方はセットアップが案内します）、または Telegram か Slack のボット。
- npm と Bun でインストールする場合：`PATH` 上の Node.js 18 以降。

### インストール

いずれか一つを選びます。

```sh
curl -fsSL https://raw.githubusercontent.com/vntrevx/Cataly/main/install.sh | sh
```

```sh
npm install --global cataly
```

```sh
bun add --global cataly
```

`install.sh` は最新の安定版リリースをダウンロードし、ハッシュと署名を確認して、`cataly` を `~/.local/bin` に配置します。npm と Bun は `cataly` パッケージから同じバイナリをインストールします。

### 初回セットアップ

```sh
cataly setup
```

セットアップはボットトークンを尋ねて招待リンクを表示し、残りを整えます。ホームルーム `#cataly`、ステータスルーム `#cataly-ops`、リードのモデル、承認ボタン、既定のジョブ、そしてハブを起動するユーザーサービス（Linux では systemd、macOS では launchd エージェント）です。あとは `#cataly` に書き込むだけです。

`cataly setup --voice on` で、妥当な既定値のまま Discord の音声通話を追加できます。通話はあなたの OpenAI キーで課金され、上限は 1 日 30 分・3 USD です。

## 日常の使い方

| コマンド | 内容 |
| --- | --- |
| `cataly status` | ハブ、リード、レーンの状態をひと目で確認します。 |
| `cataly health` | まだ直す必要があることと、その直し方を示します。 |
| `cataly update` | ハブを順序どおりに停止し（作業中のセッションが途中で切られることはありません）、新しいバージョンをインストールして再起動し、リードとレーンを再開します。新しいバージョンが応答しなければ元に戻します。 |
| `cataly rollback` | 一つ前のバージョンに戻します（`install.sh` でのインストール）。 |
| `cataly service disable` のあと `cataly uninstall` | サービスとプログラムを削除します。設定（`~/.config/cataly`）と状態（`~/.local/state/cataly`）は残ります。 |

新しいリリースが出ると、ハブがホームルームで一度だけ知らせます。npm や Bun でインストールした場合は、インストール元のパッケージマネージャーで更新します。

<table width="100%"><tr><td>

**初期リリース**

最も使われているのは Linux x86_64 で、macOS と arm64 も同じテストに合格しています。Cataly は音声を含め Discord で日常的に使われています。Telegram と Slack はテストに合格していますが、実際の利用はまだ多くありません。

</td></tr></table>

## 複数の PC

ひとつのハブとボットで、ほかのマシンを SSH（必要なら Tailscale 上）経由のワーカーとして使えます。ハブで `cataly worker add user@host` を実行すると、相手のマシンで実行する `cataly worker init` の行が表示されます。この行はハブの鍵を Cataly のワーカーモードだけに許可し、ホスト鍵の指紋を表示します。続けて `cataly worker add user@host --host-key SHA256:…` で固定し接続を確認します。状態は `cataly worker list` と `cataly worker doctor` で見られます。そこでのレーンはそのユーザーの権限でツールを実行するため、専用の OS ユーザーをおすすめします。「linux-box で」とレーンを頼むか、そのマシンにしかないプラットフォームを挙げると、リードはそこでレーンを開きます。リポジトリで作業する場合は、ワーカーがプッシュ済みのコミットで自分のクローンを使います。ハブでコミットしていない変更は持ち込まれず、スレッドの最初の行がそれを伝えます。ワーカーがオフラインならレーンは待ち、つながり次第始まります。接続が切れても、ワーカーが戻れば同じセッションで再開します。

ディスク使用量の確認などリポジトリが不要な作業では、ワーカーを指定して `workspace: "empty"` でレーンを開けます。レーンを閉じた後も作業フォルダーとファイルは残り、再開時は同じセッションを使います。[ワーカーの設定と CLI の例](docs/config.md#workersname)。

## ヘルプ

問題やアイデアは [Issues](https://github.com/vntrevx/Cataly/issues) へ。公開の報告には、トークン、ID、非公開のやり取りを含めないでください。

ソースからのビルドや貢献については [CONTRIBUTING.md](CONTRIBUTING.md) をご覧ください。

## ライセンス

Cataly は [MIT ライセンス](LICENSE) のオープンソースです。ソースはこのリポジトリにあります。0.2.10 までのリリースは GNU AGPL 3.0 で公開されました。Cataly は別途インストールする [oh-my-pi (OMP)](https://github.com/can1357/oh-my-pi) 上で動作します。サードパーティのライセンスは、各リリースの `THIRD-PARTY-NOTICES-<target>.txt` に同梱されています。

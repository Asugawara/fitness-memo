# クローラ向けメタデータを本番 URL のハードコードで持ち、オフラインシェルから外す

- **状態**: 採用
- **日付**: 2026-08-09
- **カテゴリ**: seo
- **関連**: [Rust + Leptos (CSR) + trunk を採用する](../architecture/rust-leptos-csr-trunk.md), [Service Worker はシェル全体を BUILD_ID で原子的に入れ替える](../pwa/sw-atomic-shell-swap.md), [manifest の URL を全て相対にする](../pwa/manifest-relative-urls.md), [GitHub Pages の branch deploy（`release` / `docs`）を使う](../deploy/github-pages-branch-deploy.md), [静的メタデータを英語に統一し、`<html lang>` は実行時に切り替える](static-metadata-in-english.md)（メタデータの言語を改訂）

> **一部改訂。** 下の決定 3 と理由にある「**日本語**のキーワードは description /
> og:title / JSON-LD が担う」という前提は、アプリが日英を実行時に切り替えるようになった
> 時点で成立しなくなり、[静的メタデータを英語に統一し、`<html lang>` は実行時に切り替える](static-metadata-in-english.md) で
> **静的メタデータを英語に統一**した（`<html lang>` も `en` にし、実行時にアプリが上書きする）。
> 日本語は JSON-LD の `alternateName` と noscript 末尾の 1 段落にだけ残してある。
>
> **ハードコード origin の決定（決定 1・2）は無変更で有効。** canonical / og:url / og:image を
> 本番 URL の絶対値で持つことも、og.png をオフラインシェルから外すことも変えていない。

> **追記（マニュアル節の時点）— 除外の基準を改訂した。**
> 下の「結果（トレードオフ）」にある **「以後この `find` の除外に載せてよいのは
> アプリが一度も参照しないファイルだけ」は、この時点で狭すぎることが分かった。**
> [マニュアルの図は `public/` に配信するスクリーンショットにし、`<img>` で参照する](../architecture/manual-figures-as-served-screenshots.md)
> の `public/manual/**` は**アプリが `<img>` で参照する初のシェル外配信物**で、
> 旧基準に正面から当たる。
>
> **新基準**: 除外に載せてよいのは「アプリが一度も参照しないもの」、または
> 「**参照するが、欠けても本文だけで完結する補助資産**」。後者は次の 5 条件を
> **全部**満たすものに限る（主観判定にすると次に触る人が誤用するので、
> 検査できる条件に落とした。実装は `scripts/stamp-sw.sh` の `shell_files()` に
> 同じ 5 条件がコメントとして入っている）。
>
> 1. **起動経路・既定画面から参照されない**（利用者が明示的に開いたときだけ fetch される）
> 2. **`<img>` / `<a>` からの参照に限る**（script / style / wasm は SRI と起動に絡むので不可）
> 3. **SHELL と BUILD_ID の両方から外す**
> 4. **`sw.js` に載っていないことを E2E で固定する**
> 5. **オフラインで開いたときに本文が出て、欠けが利用者に伝わることを E2E で固定する**
>
> 条件 5 が新基準の中核である。旧基準が成立していたのは `og.png` について
> 「アプリが参照しない」を機械で確かめられたからで、参照するものを載せる以上、
> **欠けたときに何が起きるかを機械で押さえる**代替が要る
> （`e2e/manual.spec.mjs` の「オフラインで開くと本文は読めるが図は欠け、断りが伝わる」）。
>
> **`og.png` の扱いは 1 バイトも変わらない**（前者に該当したまま）。除外語が
> `og.png` の 1 語から `og.png` / `./manual/*` / dotfile の 3 語に増えたことは
> [GitHub の Social preview 画像を `assets/` に生成し、アップロードは手作業と割り切る](github-social-preview-image.md)
> にも追記した。

> **追記（2026-09-22。5 条件の 2 つ目の適用先が増えた）**
> [新機能のお知らせは「利用者の便益になる機能」だけを書き、画面に現れるものには図を付ける](../ux/whats-new-notes-are-user-facing-features-with-figures.md)
> の `public/whatsnew/**` が、`public/manual/**` に続く**2 つ目**の「参照するが、
> 欠けても本文だけで完結する補助資産」になった。上の 5 条件を全部満たしている
> （E2E 11 が条件 1、E2E 13 が条件 4、E2E 14 が条件 5 を固定する）。除外語は
> `og.png` / `./manual/*` / `./whatsnew/*` / dotfile の**4 語**に増えた
> （`scripts/stamp-sw.sh` の `shell_files()`）。
>
> **BUILD_ID は毎リリース変わる。** 測ったのは「同一ビルド入力で `public/whatsnew/`
> だけ足し引きしたときの不変性」であって、「BUILD_ID がリリースをまたいで固定である」
> ことではない（誤読しないこと）。実測: 除外を足す前後で同一ビルド入力に対して
> `fitness-memo-ff5d8b52eb44d198` のまま動かず、非ドットのダミー
> `public/whatsnew/ja/probe.webp` を追加してビルドし直しても同じ値だった。

## 背景

公開先は <https://asugawara.github.io/fitness-memo/> だが、**SEO 資産が一度も存在しなかった**。配信されていたのは HTML / js / wasm / css / manifest / sw / アイコンだけで、`description` も OGP も無い。

結果として次の 2 つが起きていた。

- **SNS / Slack / LINE にリンクを貼ってもカードにならない。** `<title>fitness-memo</title>` の 1 行しか読むものがない
- **検索結果にスニペットが出ない。** CSR（[Rust + Leptos (CSR) + trunk を採用する](../architecture/rust-leptos-csr-trunk.md)）なので配信 HTML の `<body>` にはテキストが 1 文字も無く、`description` も無いので拾える文が存在しない

一方で、この構成には SEO のメタデータを足すときに素直にはいかない事情が 3 つある。

1. **絶対 URL が必要なタグがある。** `canonical` / `og:url` / `og:image` は相対 URL ではスクレイパが解決できない。だがこのアプリはローカル（`localhost:4173/`）と本番（`/fitness-memo/`）の 2 つのベースパスで動き、[manifest の URL を全て相対にする](../pwa/manifest-relative-urls.md) は「相対 URL に統一してベースパスの差を吸収する」と決めている。**trunk の `--public-url` が書き換えるのは trunk 自身が生成した行だけ**なので、手書きの meta は書き換え対象外になる
2. **`public/` に足したものは自動でオフラインシェルに載る。** `scripts/stamp-sw.sh` は `$TRUNK_STAGING_DIR` 配下を `find` で全列挙して Service Worker の precache SHELL と BUILD_ID を作る（[Service Worker はシェル全体を BUILD_ID で原子的に入れ替える](../pwa/sw-atomic-shell-swap.md)）。現状のシェル総量は約 1.0MB（1,022,587 B。wasm 885KB + js 42KB + css 39KB + アイコン 4 枚 47KB + HTML と manifest）
3. **アプリ名が 4 箇所で固定されている。** `<title>` / `apple-mobile-web-app-title` / manifest の `name` / `short_name` を `fitness-memo` に揃えてあり、`e2e/pwa.spec.mjs` がそれを回帰テストとして握っている

## 決定

### 1. `canonical` / `og:url` / `og:image` は本番 URL をハードコードする

```html
<link rel="canonical" href="https://asugawara.github.io/fitness-memo/">
<meta property="og:url" content="https://asugawara.github.io/fitness-memo/">
<meta property="og:image" content="https://asugawara.github.io/fitness-memo/og.png">
```

### 2. OGP 画像は SW の SHELL と BUILD_ID の**両方**から外す

`scripts/stamp-sw.sh` の `find` 2 箇所に `! -name og.png` を足す。

### 3. `<title>` は `fitness-memo` のまま据え置き、日本語のキーワードは `description` / `og:title` / JSON-LD が担う

アプリ名 4 点セットには一切触らない。

## 理由

- **canonical / og を読むのは検索エンジンと SNS のスクレイパだけで、どちらも本番しか見に来ない。** ローカルビルドに本番の絶対 URL が焼き込まれていても実害がゼロである。[manifest の URL を全て相対にする](../pwa/manifest-relative-urls.md) が相対を選んだのは **manifest をブラウザがローカルでも本番でも読むから**であり、対象が違う。同じ「絶対 URL 禁止」を機械的に当てはめる場面ではない。
- **置換機構を 2 本目に増やさない。** [manifest の URL を全て相対にする](../pwa/manifest-relative-urls.md) は「置換対象が増えるほど置換漏れで壊れる経路が増える」を理由に manifest の後処理置換を却下している。`stamp-sw.sh` という置換機構がすでに 1 本走っている状況で、SEO のために 2 本目を足すのは同じ理由で割に合わない。
- **ハードコードの副作用として E2E の期待値が環境非依存の定数になる。** `e2e/seo.spec.mjs` は `dist`（`E2E_BASE=/`）でも `dist-release`（`E2E_BASE=/fitness-memo/`）でも同じ文字列を assert でき、重い側 E2E がサブパス配信での正しさを自動的に確認する。
- **OGP 画像はアプリが一度も参照しない。** 取りに来るのはクローラと SNS のスクレイパのサーバだけで、オフラインのユーザーが要求することは原理的にない。参照しないものを precache するのはカテゴリエラーであり、約 1.0MB のシェルに 21KB を恒久的に上乗せするのは、オフライン起動の速さがこの PWA の存在理由であることと矛盾する。
- **BUILD_ID からも外すのは「シェルに入らないものはシェルの同一性にも影響させない」ため。** SHELL だけ外して BUILD_ID に残すと、`og.png` を差し替えたときに**中身が同一のシェル**に対して新しいキャッシュ世代が切られ、全クライアントが約 1.0MB を無駄に再ダウンロードする。除外を片方だけにすると、除外した意味が逆転する。
- **`<title>` を変える必要がない。** 揃えた 4 箇所のうち、**実機のホーム画面に出るアプリ名を決めるのは `short_name` と `apple-mobile-web-app-title` の 2 つだけ**で、`<title>` は検索結果とタブの見出しにしか出ない。つまり日本語化しても実機の見え方は変わらないが、**変えたことで得られるものも `description` / `og:title` / JSON-LD の `alternateName` が既に持っている**。据え置きが最も安く、効果を実測してから再検討できる。
- **`og:title` にだけ日本語の説明を足す。** OGP 画像をアイコンのみにした結果、カードで「何のアプリか」を伝えるのは見出し文だけになった。`og:title` は 4 点セットに含まれないタグなので、`fitness-memo — オフラインで使える筋トレ記録アプリ` としてブランド表記を先頭に残したまま説明を足せる。Google がタイトルリンクを書き換えるときに `og:title` を採ることがあり、その経路でも効く。

## 結果（トレードオフ）

- **ローカルで開いた HTML にも本番の URL が出る。** DevTools で見ると `canonical` が `localhost` を指していないので一瞬混乱する。`index.html` のコメントと `e2e/seo.spec.mjs` にこれが意図であることを書いてある。
- **公開先の URL を変えると 3 箇所を手で直すことになる。** GitHub Pages のサブパスは `deploy` の決定（[GitHub Pages の branch deploy（`release` / `docs`）を使う](../deploy/github-pages-branch-deploy.md)）に紐づいており、変わるとしても稀。`e2e/seo.spec.mjs` の `SITE` 定数が落ちるので、直し漏れは検知できる。
- **`stamp-sw.sh` の除外は `find` の 1 語で、消えても挙動は正常なまま**（クローラ専用の画像が全ユーザーのシェルに載って太るだけ）。目視では絶対に気づけないので、`e2e/seo.spec.mjs` の「og.png は SW のオフラインシェルに入っていない」で機械的に固定した。
- **[Service Worker はシェル全体を BUILD_ID で原子的に入れ替える](../pwa/sw-atomic-shell-swap.md) の「precache 一覧を staging 全走査で作っているので漏れは構造的に起きない」に、初めて例外を作った。** 保証は「全走査」から「全走査 − 明示除外リスト」になる。以後この `find` の除外に載せてよいのは**アプリが一度も参照しないファイルだけ**で、それ以外を足すとオフライン起動が壊れる。[Service Worker はシェル全体を BUILD_ID で原子的に入れ替える](../pwa/sw-atomic-shell-swap.md) の決定そのものは生きているので置換扱いにはしない。
- **Google の Software App リッチリザルトには乗らない。** 必須プロパティが `name` / `offers` / **`aggregateRating` または `review`** で、自作アプリに自前の星を書くのはポリシー違反なので埋められない。Search Console の Software App レポートにエラーが 1 件常駐するのは織り込み済みである。この JSON-LD の実益は、検索エンジンのエンティティ理解と、**JS を実行しないクローラ（LLM 系を含む）が読める唯一の構造化された説明**であることに置いている。
- **`<title>` が英語のままなので、日本語クエリでタイトル側にヒットする語が無い。** スニペットの関連性は `description` に依存する。実測して足りなければ `<title>` の日本語化を再検討する余地は残る（そのときは 4 点セットの扱いを含めて改めて決める）。
- **CSR なので、検索エンジンが本文を読むには JS の実行が要る。** Googlebot は実行するので通常は成立するが、**JS を実行しないクローラ（LLM 系の多くを含む）にとっては `<noscript>` の中身がこのサイトの本文そのものになる**。Googlebot のレンダリングが失敗・タイムアウトしたときの保険でもある。この 2 つの役割を持つ以上、`<noscript>` は 1 行の断り書きではなく機能の要約まで書く。scripting 有効な文書では要素に parse されず `display:none` になるので、`mount_to_body`（append）とも既存のレイアウト検証（`e2e/pwa.spec.mjs` のボトムタブ `boundingBox`）とも競合しない。

## 検討した代替案

**`stamp-sw.sh` と同じ post_build フックで URL を置換する**: 絶対 URL の利点を保ちつつ環境差を吸収できる。しかし [manifest の URL を全て相対にする](../pwa/manifest-relative-urls.md) が同じ形の案を「置換漏れで壊れる経路が増える」で却下しており、置換しなくても実害がゼロな以上、機構を増やす理由がない。却下。

**`og.png` を SHELL に載せたまま運用する**: 除外を書かなくて済む。しかし約 1.0MB のオフラインシェルに、アプリが一度も参照しない 21KB を恒久的に足すことになる。却下。

**`<title>` を日本語化する（例: `筋トレメモ | オフラインで使える筋トレ記録アプリ`）**: 検索結果に出る唯一の見出しで、on-page で最も強いシグナル。実機のアイコン名にも書き出しファイル名にも影響しないことは確認済み。しかしアプリ名 4 点セットは明示的に揃えた決定であり、`description` / `og:title` / JSON-LD で日本語キーワードは持てる。今回は崩さない。却下（ただし将来の再検討は残す）。

**静的コンテンツを `<body>` に置き、wasm 起動後に JS で消す**: CSR の空 `<body>` を根本から埋められる。しかし `mount_to_body` は append なので静的ブロックはアプリの上に残り続け、wasm 885KB のロード完了まで実在する。視覚的な入れ替わり・レイアウトシフト・既存の `boundingBox` 検証との競合を新たに背負う一方、Googlebot は JS を実行するので得られる差分はほぼ無い。却下。

**manifest に `screenshots` を足す**: Chrome のリッチなインストールダイアログに効く。しかし `assets/` のスクショ 3 枚で 430KB を dist に配ることになり、`copy-file` 宣言が 3 本と SW の除外がさらに増える。**主対象の iPhone では完全に無視される**。却下。

**sitemap.xml を置く**: ルーターを持たず（[ルーターを使わずタブを enum signal で切り替える](../architecture/no-router-tab-enum-signal.md)）インデックス可能な URL が 1 本しか無いので、sitemap の役割（クロール対象の発見）が成立しない。しかも robots.txt から宣言する経路も無い（下記）。必要になれば Search Console に URL を直接送信すれば足りる。却下。

**robots.txt を置く**: サブパス配信（[GitHub Pages の branch deploy（`release` / `docs`）を使う](../deploy/github-pages-branch-deploy.md)）なので `/fitness-memo/robots.txt` はどのクローラも読まない。オリジンルートの `robots.txt` は本リポジトリの配信範囲外であり、ここからは配置できない。実測すると 404 が返る＝既定で全許可なので、そもそも置く必要がない。却下。

**`Trunk.toml` の `minify` を有効にする**: Core Web Vitals は SEO のランキング要因なので HTML / CSS / JS の圧縮は理屈として効く。しかし SRI ハッシュと `stamp-sw.sh` の BUILD_ID に触るリスクを負うことになり、そもそも転送量は wasm 885KB が支配している。SEO を理由にこのリスクは取らない。却下（速度を詰めるなら wasm 側の別タスク）。（後に、許諾文をコメントの外へ出して release ビルドだけ有効にした。SRI と BUILD_ID は minify 後に計算されることを実測で確かめてある: [許諾文をコメントの外へ出して trunk の minify を解禁する](../architecture/minify-with-licenses-outside-comments.md)）

**`twitter:title` / `twitter:description` / `twitter:image` を個別指定する**: X の表示を独立して制御できる。しかし未指定なら `og:*` にフォールバックするので、二重管理が増えるだけになる。`twitter:card` のみ指定する。却下。

# CI と公開を GitHub Actions で行う（main への PR で重い検証、release への merge で公開）

- **状態**: 採用
- **日付**: 2026-12-22
- **カテゴリ**: deploy
- **関連**: [ワークフローファイルを書かない（ただし Actions 機能は無効化しない）](no-workflow-files.md), [GitHub Pages の branch deploy（`release` / `docs`）を使う](github-pages-branch-deploy.md), [CI を `.githooks/pre-commit` で回す](ci-in-pre-commit.md), [`release` を `main` から派生させ orphan 運用にしない](release-branch-from-main.md), [マージ方式を merge コミットのみに固定する](force-merge-commit-only.md), [UI 関連パスを触ったコミットでだけスクリーンショットを撮り直す](screenshots-in-pre-commit-on-ui-paths.md)

> **追記（2026-12-22。`e2e` に「本番からの更新」のジョブを足した）**
> - `ci.yml` の `e2e` に「本番からの更新」のジョブを足した。今の本番サイトから版を取り、その版から、この PR の版へ更新できるかを確かめる。
> - 本番の版を本番サイトから取るので、**本番サイトが落ちていると `main` へのマージが止まる**（[今の本番の版からの更新を、main への PR の CI で確かめる](../pwa/update-tested-from-the-live-version.md)）。

## 背景

2026-08-08 の 2 本の ADR は「`.github/workflows/` を書かない」を決めていた。CI は `.githooks/pre-commit` だけで回し、公開は手元で `scripts/release.sh` を実行したときだけ重い検証（WebKit・Pixel 7・図のずれ）を走らせていた。その結果:

- `SKIP_HOOKS=1`、rebase、GitHub 上のマージでは検証が走らない。PR #94 は GitHub 側の検証なしで main に入った。
- main に入った後で壊れていても、公開するまで分からなかった。
- 公開リポジトリでは標準の GitHub ホストランナーが無料で使える（公式ドキュメント）。課金が発生するのは larger runner と、リポジトリを private にしたときだけ。

## 決定

1. **ワークフローを 2 本書く。**
   - `.github/workflows/ci.yml`（main への PR）: `check`（fmt・clippy・test・`docs/` 混入の拒否）、`build`（本番と同じ release ビルド）、`e2e`（3 端末、Playwright 公式コンテナで実行。iPhone 15 Pro は 2 分割）、`ci-ok`。必須チェックは `ci-ok` の 1 つだけにする。
   - `.github/workflows/release.yml`（`release` への push）: マージ元が main の merge コミットで、`docs/` 以外の中身が main と同じことを確かめてから、ビルドして Pages に公開し、`scripts/verify-live.mjs` で本番の全ファイルを照合する。
2. **重い検証は main への PR だけ。** `release` では E2E を走らせない。`protect-main` に「main の最新を取り込んだ状態で `ci-ok` が成功していること」を必須にするので、main の中身は必ず検証を通ったものになる。`release` 側では、マージ元が main のコミットであることだけを確かめる。
3. **公開は `release` へのマージで行う。** main へのマージでは何も公開しない。main へのマージで自動公開する案は、公開のタイミングを `release` の PR で決めたいので却下した。
4. **図のずれ検査（`shots.mjs --check`）は CI に置かず、`.githooks/pre-push` に置く。** 理由は次の「理由」を見る。
5. **公開用の PR は `scripts/release.sh` が作るだけ。** `origin/main` を `release-<日時>` ブランチとして push し、`release` への PR を作る。手元ではビルドも E2E もしない。PR 本文には、今回公開される変更（main に merge コミットで入った PR の一覧）を入れる。
6. **版を固定する。** Rust は `rust-toolchain.toml` で 1.97.1、Playwright は `package.json` で 1.62.1（exact pin）、公式コンテナのイメージは `v1.62.1-noble`、trunk は 0.21.14。Playwright を上げるときは `package.json` とイメージを一緒に上げる（ずれると「ブラウザが見つからない」で落ちる）。アクションはコミット SHA で固定し、更新は Dependabot（`github-actions`、月 1 回、1 PR にまとめる）に任せる。

### release.yml が公開の前に確かめること

- `HEAD` に 2 番目の親（`HEAD^2`）があること（merge コミットであること）
- `HEAD^2` が `origin/main` の履歴に含まれること
- `HEAD^2` と `HEAD` の差が `docs/` だけであること

どれかが違えば公開せずに失敗する。通ったあと、ビルド → Pages の成果物として保存 → 公開 → 照合の順に進む。

### 公開後の照合（verify-live.mjs）

- まず `sw.js` が一致するまで最大 15 分待つ。
- 次に全ファイルを取り直して比べ、違ったものだけを期限まで再取得する。期限まで違いが残れば、そのファイルを列挙して exit 1 にする。
- 待つ理由: Pages の配信は Fastly のキャッシュ（`cache-control: max-age=600`）越しで、URL に `?v=` を付けても HIT した（実測）。切れる時刻はファイルごとに違うので、`sw.js` が新しくても他のファイルが最大 10 分古いことがある。

### リポジトリの設定

ワークフローを書くだけでは効かないので、次の設定とセットで成り立つ。

- ルールセット `protect-main`: 必須チェックは `ci-ok` だけ。main の最新を取り込んだ状態を必須にする。管理者の常時バイパスは外す（残すと、CI が落ちていても自分の権限でマージできてしまう）。緊急時はルールセットを編集して戻す。
- Pages の配信元を GitHub Actions に変える: `gh api -X PUT repos/Asugawara/fitness-memo/pages -f build_type=workflow`。切り替え直後に本番の URL が 200 を返すことを確かめる。
- マージ方式は前の ADR のとおり merge コミットのみ（`allow_squash_merge=false`、`allow_rebase_merge=false`、`allow_merge_commit=true`）。

## 理由

- **無料になる条件**: 公開リポジトリで、標準ランナー（`ubuntu-24.04` と `macos-15`）を使う場合だけ。larger runner と private 化は課金対象になるので使わない。
- **重い検証を main への PR だけに置く理由**: 検証の対象は「main に入る中身」であり、`release` は main の merge コミットを取り込むだけなので同じ中身になる。同じ検証を 2 回走らせる理由がない。
- **E2E を公式コンテナで走らせる理由**: ランナーに直接 `playwright install --with-deps webkit` を入れると、apt の 221MB の取得が 176kB/s まで落ち、24 分かかった（1 回目の実測）。公式イメージにはブラウザと OS の依存が入っているので、取得は要らない。
- **日本語フォントの差**: iPhone 15 Pro のラベル折り返しテストは、ランナーの代替フォント（DejaVu Sans と推定）では落ちた。公式コンテナのフォント（WenQuanYi Zen Hei）では、テストを変えずに通る。
- **図のずれ検査を CI の必須にしない理由**: 図は手元の macOS のフォントで撮っている。同じコミットでも、手元では全枚が一致し、ランナーでは画面の寸法が違って撮影中の検査で止まった（1 回目）。仮に一致させても、OS の更新で無関係に落ちる。そのため検査は、図が必ず撮られる手元の `pre-push` に置く（[UI 関連パスを触ったコミットでだけスクリーンショットを撮り直す](screenshots-in-pre-commit-on-ui-paths.md)）。
- **`release` に `docs/` を残す理由**: 配信するのは `release.yml` の成果物で、`docs/` はもう配信に使わない。最後に手動で公開した版のまま残しておけば、Pages の設定を 1 つ戻すだけでその版の配信に戻れる。残す代わりに、`main` へ `docs/` を入れないガードは引き続き要る。

## 結果（トレードオフ）

- **1 回目の CI の実測**（ランナーにブラウザを直接入れた構成）: check 1 分 42 秒 / build 1 分 40 秒 / chromium + harness 3 分 43 秒 / Pixel 7 3 分 15 秒。iPhone 15 Pro は約 30 分で、うち 24 分が WebKit の install、テスト自体は 5.8 分。
- **手元の E2E**（macOS、`CI=1`、全 project）: 1214 件のうち成功 1204、skip 10、失敗 0、2.6 分。
- **今の構成（公式コンテナ、iPhone 15 Pro を 2 分割）の実測**: 全体で 5 分。check 42 秒 / build 1 分 15 秒のあと、E2E の 4 ジョブが並列で 2 分 51 秒〜3 分 33 秒。件数は 410 + 402 + 402 = 1214 件で、手元の `npx playwright test --list` と一致する。
- Linux のランナーでしか出ないフォント・描画の差は、テストの期待値を緩めずに直す。その端末だけが直せない場合は、そのジョブだけ `macos-15` に移す（無料）。
- main への PR で通ったものが `release` で再検証されないので、`protect-main` の設定が外れると、検証なしの中身が公開されうる。設定の変更は手で確かめる。
- 公開されるまで最大 10 分ずれる（ビルドと CDN）。「マージしたのにまだ古い」は不具合ではない。
- **課金**: 公開リポジトリのまま標準ランナーを使う限り 0 のはず。Settings の Billing で、Actions の請求額が 0 のままであることを確かめる。

## 戻し方

- **中身を戻す**: revert の PR を main にマージし、`scripts/release.sh` で `release` への PR を作ってマージする。`release.yml` が公開し直す。
- **配信元を戻す**: Pages の配信元を `release` の `/docs` に戻す（`gh api -X PUT repos/Asugawara/fitness-memo/pages -f build_type=legacy -f 'source[branch]=release' -f 'source[path]=/docs'`）。`docs/` は最後に手動で公開した版のまま更新されないので、その後の公開はすべて巻き戻る。
- 配信元の切り替え直後に本番が 200 を返さなければ、すぐ配信元を戻す。

## 検討した代替案

- **main へのマージで自動公開する**: 公開のタイミングを `release` の PR で決めたいので却下。
- **図のずれ検査を CI の必須チェックにする**: ランナーの寸法の差で落ちるので却下（上記の理由）。
- **`release` でも E2E を走らせる**: 同じ中身を 2 回検証することになり、公開までの時間が延びるので却下。
- **private 化して larger runner を使う**: 課金対象になるので却下。

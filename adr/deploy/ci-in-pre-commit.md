# CI を `.githooks/pre-commit` で回す

- **状態**: 採用
- **日付**: 2026-08-08
- **カテゴリ**: deploy
- **関連**: [ワークフローファイルを書かない（ただし Actions 機能は無効化しない）](no-workflow-files.md), [UI 依存を wasm32 の target 別 dependencies に置く](../architecture/wasm-target-scoped-dependencies.md)

> **追記（2026-12-22。main への PR の CI を足した時点）**
> - pre-commit は「唯一の自動検証」ではなくなった。main への PR では `.github/workflows/ci.yml` が fmt・clippy・test・ビルド・3 端末の E2E を走らせ、`ci-ok` を必須チェックにする。`release` への公開は `release.yml` が行う（[CI と公開を GitHub Actions で行う](ci-and-deploy-in-github-actions.md)）。
> - pre-commit の処理は変えていない。決定と結果の「唯一の」「push 時に再検証する仕組みがない」は、この追記の時点では古い。push の時点の図の検査は `.githooks/pre-push` が受け持つ。
> - 下の「決定」の hook の丸写しは、この時点でも現物ではない（撮影ブロックが挟まっている。以前の追記を参照）。

> **追記（マニュアル節の時点）**
> - **下の「決定」に貼ってある hook の丸写しはもう現物ではない。**
>   `trunk build` と `npx playwright test` の間に撮影ブロックが挟まっている
>   （[UI 関連パスを触ったコミットでだけスクリーンショットを撮り直す](screenshots-in-pre-commit-on-ui-paths.md)）。
>   骨格（`docs/` ガード → fmt → clippy → test → build → playwright）は変わっていない
> - **脱出口が 2 つになった。** `SKIP_HOOKS=1` は全部飛ばす。**`SHOTS=0` は撮影だけを
>   飛ばす**（「撮り直したくないが fmt/clippy/test は通したい」に使う）。判定は
>   `!= "0"` — `= "1"` だと `SHOTS=yes` で黙って飛ぶ
> - **「実測が 60 秒を超えたら Playwright を release 側へ移す判断になる」の閾値は、
>   マニュアル PR より前から超えていた。** 実測（同 PR の 5 コミット）:
>
>   | 触ったパス | 撮影 | Playwright | hook 全体 |
>   |---|---|---|---|
>   | `src/`（章の骨格と文言） | なし | 247 件 | 1.6 分 |
>   | `scripts/shots.mjs` | なし | 247 件 | 1.8 分 |
>   | `src/views/` 他（マニュアル UI） | なし | 247 件 | 1.1 分 |
>   | `.githooks/`（hook 自身） | なし | 248 件 | 59.6 秒 |
>   | `public/manual/` `src/`（図 + 寸法） | **あり（10 枚）** | 248 件 | **57.6 秒** |
>   | 3 章 + 図 12 枚（rebase 後） | あり（12 枚） | 305 件 | **67 秒** |
>   | 全 12 章に図（24 枚） | あり（24 枚） | 310 件 | **2 分 38 秒** |
>
>   **超過の主因は撮影ではなく E2E の件数**である。撮影ありの 57.6 秒のうち
>   **Playwright が 52.2 秒**（262 件）を占めており、撮影の増分は差分ゼロのとき数秒に
>   留まる（`--only=manual` 単体で 3.4 秒）。**「撮影の増分」と「hook 全体」を混ぜて
>   読まないこと。** `src/` を触ると wasm の再ビルドが乗るので 1 分を超えるのは
>   撮影の有無と無関係である
> - **したがって「Playwright を release 側へ移す」判断は保留する。** 撮影を消しても
>   50 秒台は動かないので、移すなら E2E そのものを削る話になる。順序としては
>   (a) 図を 10 枚から減らす → (b) E2E を release 側へ寄せる、としていたが、
>   **rebase 後の実測では (a) は効かない**ことが分かった。図が 10 → 12 枚に増えても
>   撮影の増分は +0.14 秒（3.51s → 3.65s）しかなく、図を減らす方向へ動かしても
>   60 秒を割ることはない。**その後 12 枚 → 24 枚へ増えた際も撮影の増分は +1.1 秒
>   （5.42s → 6.53s）に留まり、同じ結論が繰り返された。** 効くのは (b) だけである。**判断そのものはこの PR では
>   下さない**（E2E の実行場所を動かすのは範囲外）
> - **`--check` が新しい網として増えた。** `scripts/shots.mjs --check` は一時
>   ディレクトリへ撮ってバイト比較する（13 枚で 4.1 秒）。rebase / マージでは
>   pre-commit が走らないので、その穴の唯一の受け皿になる
> - **rebase で `main` から 3 機能（ドロップセット・種目ごとのラベル・新機能のお知らせ）が
>   入り、図が 10 枚 → 12 枚になった時点の計測。**（章はその後さらに 1 つ増えて 12 章に
>   なったが、図を足していないので撮影の秒数は動いていない）
>   `node scripts/shots.mjs --only=manual` は **10 枚 3.51s → 12 枚 3.65s（+0.14s）**、
>   hook 全体は **67 秒（E2E 305 件・図 12 枚）**。**60 秒の閾値に到達した**が、
>   9 秒強の増分の帰属はほぼ全部 E2E の件数増加（248 → 305 件）であって、この PR の
>   図ではない

## 背景

本プロジェクトはワークフローファイルを書かない（[ワークフローファイルを書かない（ただし Actions 機能は無効化しない）](no-workflow-files.md)）。したがって自動検証はローカルの git hook に載せるしかない。

hook の有効化には仕組みが必要である。`.git/hooks/` はリポジトリに含まれないので、clone しただけでは効かない。

## 決定

**`.githooks/pre-commit` に検証を置き、`git config core.hooksPath .githooks` で有効化する。** 有効化は `scripts/setup.sh` が行う。

```sh
#!/bin/sh
set -eu
[ "${SKIP_HOOKS:-}" = "1" ] && exit 0

# main に docs/ を入れない（release 専用。混入するとマージが停止する）
if git diff --cached --name-only | grep -q '^docs/'; then
  echo "docs/ は release 専用。main にコミット禁止"; exit 1
fi

cargo fmt --all -- --check
cargo clippy --target wasm32-unknown-unknown --all-features -- -D warnings
cargo test                                    # core.rs の純ロジック（ホスト）
trunk build                                   # debug / 差分ビルド
npx playwright test --project=chromium --project=harness
```

重い検証（WebKit / iPhone エミュレーション / SW / オフライン）は `scripts/release.sh` が `main` → `release` の PR 作成前に実行する。

## 理由

- **`core.hooksPath` を使うのは、フック自体をリポジトリで管理するため。** husky のような追加ツールが不要で、`git config` 1 行で済む。フックの内容が git 管理下にあるので、変更が履歴に残る。
- **`docs/` ガードを最初に置いた。** `main` に `docs/` が混入すると 2 回目以降のマージが modify/delete コンフリクトで停止する（[GitHub Pages の branch deploy（`release` / `docs`）を使う](github-pages-branch-deploy.md)）。他の検証より先に、速く落ちる。
- **`--target wasm32-unknown-unknown` を clippy に必ず付ける。** UI 層は wasm32 専用に cfg gate してあるので（[UI 依存を wasm32 の target 別 dependencies に置く](../architecture/wasm-target-scoped-dependencies.md)）、付け忘れると `views` / `storage` を一切見ないまま「clippy が通った」状態になる。
- **`cargo test` はホストターゲットで走る。** target 別 dependencies により leptos の巨大な依存グラフをビルドしないので数秒で終わる。ここが遅いと pre-commit 全体が使われなくなる。
- **`trunk build` は debug の差分ビルドにする。** `--release` は `wasm-opt` が走るので数十秒かかる。debug でもコンパイルエラーと `view!` マクロの展開失敗は検出できるので、pre-commit の目的（壊れたコードをコミットさせない）には足りる。
- **Playwright は Chromium 1 ブラウザに絞る。** 想定所要時間は差分ビルド時で 25〜50 秒。ここに WebKit と iPhone エミュを足すと数分になり、コミットのたびに待てない。役割を分けて重い側を release 時に寄せた。
- **`SKIP_HOOKS=1` の脱出口を用意した。** WIP コミットやリベース中に検証を待てない場面がある。脱出口がないと `--no-verify` が習慣化し、フック全体が無効化されるほうが危険である。
- **`release.sh` 内の `git commit` は `--no-verify` を付ける。** 付けないとリリースのたびに fmt/clippy/test/trunk build/playwright が二重で走る。

## 結果（トレードオフ）

- **ローカルの pre-commit が唯一の自動検証になる。** ここをすり抜けたバグは誰も気づかない。この帰結として E2E を厚めに敷き（12 ケース）、**v1 で追加すると決めた機能とデータモデルの危険なエッジケースを必ず含める**ことにした。具体的には `at: Option` の検証（過去日バックフィルで「たった今」にならないこと）、flush の検証（`visibilitychange` 発火後にリロードして残ること）、`Kind` ごとの単位、1 日 1 種目 1 ログ、`type="text"` の中間状態。
- **`SKIP_HOOKS=1` や `--no-verify` で簡単に飛ばせる。** 強制力がない。個人プロジェクトなので許容するが、「CI が通っていないコードが `main` に入りうる」ことは事実である。**push 時に再検証する仕組みがない**ので、飛ばしたまま push すると誰も気づかない。
- **他のマシンで clone しても `scripts/setup.sh` を実行するまでフックが効かない。** `core.hooksPath` はローカル設定なので clone では引き継がれない。単一開発者・単一マシンの前提に依存している。
- **コミットのたびに 25〜50 秒待つ。** 細かくコミットする習慣とは相性が悪い。実測が 60 秒を超えたら Playwright を release 側へ移す判断になる（`sh .githooks/pre-commit` を直接実行すれば所要時間を測れる）。
- **`npx playwright test` が毎回静的サーバを起動する。** `playwright.config.mjs` の `webServer` が `reuseExistingServer: false` なので、古いビルドを掴んだまま使い回されない代わりに毎回起動コストがかかる。
- **`harness` project を別に走らせている。** `e2e/harness.spec.mjs` は `dist/` に依存せず自前で固定ポートのサーバを起動するので、他 project と並列させるとポートが衝突する。`--project=chromium --project=harness` と明示指定し、config 側で `testIgnore` / `testMatch` を切り分けた。テスト基盤自体の健全性を検証する層があるのは、pre-commit が唯一の防波堤である構成では妥当と判断した。

## 検討した代替案

**GitHub Actions で CI を回す**: 強制力があり、環境も再現される。push すれば必ず走るので飛ばせない。**ワークフローファイルを書かない方針のため採らない**（[ワークフローファイルを書かない（ただし Actions 機能は無効化しない）](no-workflow-files.md)）。

**pre-push フックにする**: コミットは速いまま、push 前に検証できる。飛ばしにくさも同等。しかし「壊れたコミットが履歴に残る」ことを許すので、`git bisect` が効きにくくなる。壊れたコミットを作らないほうを採った。

**husky などのツールでフックを管理する**: `npm install` で自動的に有効化されるので `setup.sh` の実行忘れが起きない。しかし Node の依存が 1 つ増え、`core.hooksPath` で同じことができる。却下。

**pre-commit に全ブラウザの E2E を入れる**: 検出力は最大。しかし数分かかるのでコミットのたびに待てず、結果として `--no-verify` が習慣化する。検証の総量ではなく「実際に走る検証の量」を最大化するため、軽い側と重い側に分けた。

**フックを使わず手動で `sh .githooks/pre-commit` を実行する運用にする**: 柔軟だが、忘れる。自動化する価値が明確なので却下。

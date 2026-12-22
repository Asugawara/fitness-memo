// README の「画面」セクションと、設定タブのマニュアル / お知らせの図を撮り直す。
//
//   trunk build
//   node scripts/shots.mjs                          # README 3 枚 + マニュアル 24 枚 + お知らせの図
//   node scripts/shots.mjs --only=manual            # マニュアルだけ（★ pre-commit は --only=manual,whatsnew）
//   node scripts/shots.mjs --only=readme            # README 3 枚だけ（UI を触った PR の最後に手で叩く）
//   node scripts/shots.mjs --only=whatsnew          # お知らせの図だけ
//   node scripts/shots.mjs --only=manual,whatsnew   # 種別をカンマ区切りで複数（pre-commit が呼ぶ形）
//   node scripts/shots.mjs --only=manual:copy-last  # 1 図だけ（ja / en 両方）。種別が 1 つのときだけ id を付けられる
//   node scripts/shots.mjs --check                  # 一時ディレクトリに撮ってバイト比較。差があれば exit 1
//
// 環境変数は scripts/static-server.mjs と同名同義にしてある:
//   SHOT_PORT … 撮影用サーバのポート（既定 4274）
//   DIST_DIR  … 配信するディレクトリ名（既定 dist。CI と release.yml の dist-release 用）
//   E2E_BASE  … 配信のベースパス（既定 /。Pages 相当は /fitness-memo/）
//
// ★ 手で撮らないのは、撮り直しのたびに端末・データ・テーマがばらつくから。
//   タブ構成や UI を変えたら同じコマンドでまとめて更新できるようにしてある。
//
// ★ **決定性がこのスクリプトの設計の中心。** マニュアルの図は pre-commit が撮り直して
//   自動で stage するので、UI を 1 文字も変えていないのに違うバイト列が出ると、
//   コミットのたびに blob が積まれて git が膨張し始める。だから次を全部固定する:
//   時計（`SHOT_NOW`）/ タイムゾーン / locale / colorScheme / deviceScaleFactor /
//   `package.json` の `@playwright/test` の exact pin（Chromium が上がると全枚数 churn する）。
//
// - 端末は E2E と同じ iPhone 15 Pro
// - display-mode: standalone を偽装する。ホーム画面から起動した状態が本来の姿で、
//   ブラウザで開いたときだけ出る「ホーム画面に追加してください」のバナー
//   （calendar.rs の is_standalone 分岐）は図に写すと嘘になる
// - 記録は localStorage へ直接注入する（E2E の seedPastLogs と同じ手口）。
//   空のアプリを撮ってもカレンダーのドットもグラフも出ない

import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { chromium, devices } from '@playwright/test';

const REPO_ROOT = join(fileURLToPath(new URL('.', import.meta.url)), '..');
const PORT = Number(process.env.SHOT_PORT || 4274);
// static-server.mjs:18-22 と同じ正規化。ここが食い違うと goto だけが 404 になる
const BASE_PATH = (() => {
  let b = process.env.E2E_BASE || '/';
  if (!b.startsWith('/')) b = `/${b}`;
  if (!b.endsWith('/')) b += '/';
  return b;
})();
const BASE = `http://localhost:${PORT}${BASE_PATH}`;

/**
 * 撮影時の「今」。**これが全体を成立させる。**
 *
 * ★ 下の SEED は `daysAgo` 基準なので、時計を固定しないと **UI を 1 文字も変えていない
 *   「日を跨いだコミット」でも**カレンダーの当日位置・経過表示・X 軸の右端が動く。
 *   pre-commit が自動 stage する設計なので、それは毎日のノイズ diff になる。
 *
 * ★ **オフセット（+09:00）を必ず付ける。** 付けないと Node のローカル TZ で解釈され、
 *   マシン TZ が UTC のとき JST 19:30 になって `at` と経過表示が動く。
 *
 * 木曜・月半ば（28 日前が前月に入る日）を選んである。
 */
const SHOT_NOW = '2026-03-12T10:30:00+09:00';

/** `SHOT_NOW` から見た `daysAgo` 日前の日付キー。**JST 固定**（マシン TZ に依らない）。 */
const JST_DAY = new Intl.DateTimeFormat('en-CA', {
  timeZone: 'Asia/Tokyo',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
});
const dayKey = (daysAgo) => JST_DAY.format(new Date(Date.parse(SHOT_NOW) - daysAgo * 86_400_000));

/** 撮影日そのもの。記録タブの図はここを選ぶ */
const DAY_TODAY = dayKey(0);
/**
 * **体重だけがあってセットが無い日。** `empty-day` の被写体。
 *
 * ★ SEED は `daysAgo` 1 にログを持たず、BODY_WEIGHTS は 0〜28 の毎日を持つ。
 *   カードが 1 枚でもあると候補リストは消える（day.rs:404-414 の `candidates`）ので、ここが唯一の穴。
 */
const DAY_WEIGHT_ONLY = dayKey(1);

/**
 * 撮る画面。ファイル名の連番は README の並び順。
 *
 * `center` は「この要素が画面の中央に来るまでスクロールしてから撮る」指定。
 * 記録タブだけ指定があるのは、先頭で撮るとカレンダーしか入らず、この画面の要である
 * 「カレンダーと入力欄が縦に並んで 1 画面」（adr/ux/record-tab-calendar-with-day-editor.md）が写らないため。
 *
 * `settleChart` は折れ線の描き終わりを待つ指定。**README でだけ残している一律待ち**で、
 * マニュアルの図は全部条件待ちにしてある。
 *
 * ★ 設定タブは**トップ（節の一覧）をそのまま撮る**。タップして最初に出るのがこれで、
 *   各節の件数まで写る（adr/ux/settings-as-a-list-of-sections.md）。かつては部位を 1 つ
 *   開いた絵にしていたが、その一覧は節の中へ移ったので、開いた絵は「設定」の代表では
 *   なくなった。中身は README の本文が説明する。
 */
const SHOTS = [
  { file: '1-record.png', testid: 'tab-record', screen: 'screen-record', center: 'today-date' },
  { file: '2-progress.png', testid: 'tab-progress', screen: 'screen-progress', settleChart: true },
  { file: '3-menu.png', testid: 'tab-settings', screen: 'screen-settings' },
];

/**
 * 撮影用の記録。3〜4 日おきに部位を回す、ありがちな 4 週間分。
 * 当日ぶんも入れて「記録タブに入力済みのカードが並んでいる」状態にする。
 *
 * セットは `[weight, reps]`、段を持つセットだけ 3 要素目に `[[weight, reps], …]` を足す
 * （投入側で `drops` に変換する。`SetEntry::drops` は空なら**キーごと出さない**）。
 */
const SEED = [
  { daysAgo: 25, name: 'ベンチプレス', sets: [[50, 10], [50, 8], [50, 8]] },
  { daysAgo: 24, name: '懸垂', sets: [[0, 8], [0, 7], [0, 6]] },
  { daysAgo: 21, name: 'スクワット', sets: [[60, 10], [60, 10], [60, 8]] },
  { daysAgo: 18, name: 'ベンチプレス', sets: [[52.5, 10], [52.5, 9], [52.5, 8]] },
  { daysAgo: 17, name: 'ショルダープレス', sets: [[20, 12], [20, 10], [20, 10]] },
  { daysAgo: 14, name: '懸垂', sets: [[0, 9], [0, 8], [0, 7]] },
  { daysAgo: 11, name: 'ベンチプレス', sets: [[55, 10], [55, 9], [55, 8]] },
  { daysAgo: 10, name: 'スクワット', sets: [[70, 10], [70, 9], [70, 8]] },
  { daysAgo: 7, name: 'ベンチプレス', sets: [[57.5, 10], [57.5, 9], [57.5, 7]] },
  { daysAgo: 6, name: '懸垂', sets: [[0, 10], [0, 9], [0, 8]] },
  { daysAgo: 3, name: 'ベンチプレス', sets: [[60, 10], [60, 9], [60, 8]] },
  { daysAgo: 2, name: 'ラットプルダウン', sets: [[45, 12], [45, 10], [45, 10]] },
  // ★ `times` は当日ぶんのセットだけが持つ `SetEntry::at`（JST の "HH:MM"、`dayKey` と
  //   同じ JST 固定で組む）。過去日のセットには付けない
  //   （adr/data-model/set-at-typed-today-only.md）。
  {
    daysAgo: 0,
    name: 'ベンチプレス',
    sets: [[60, 10], [60, 10], [60, 8]],
    times: ['09:58', '10:04', '10:10'],
  },
  // ★ 段は**最終セット**に付ける。最後のセットだけ重量を落として追い込む、が実際の使い方。
  //   図 `drop-sets` の被写体（段を持たないセット行と持つセット行が 1 枚に並ぶ）
  {
    daysAgo: 0,
    name: 'ダンベルプレス',
    sets: [[22.5, 12], [22.5, 10], [22.5, 8, [[17.5, 8], [15, 6]]]],
    times: ['10:16', '10:22', '10:28'],
  },
];

/**
 * 図 `exercise-memo` の被写体。**ピンとインターバルは種目に貼り付く設定**なので
 * （adr/ux/machine-pins-on-the-exercise.md / adr/ux/interval-seconds-on-the-exercise.md）
 * UI 操作ではなくシードで立てる。打鍵で作ると 1 文字ごとに db が動いて絵が揺れる。
 *
 * ★ 当日にカードがある種目を選ぶ。無いと `note-toggle` が画面に出ない。
 * ★ 閉じていても薄字（`.pin-read` / `.interval-read`）で読めるので、
 *   **README の記録タブにもこの 2 行が写る**。章 4 が説明する挙動そのものなので許容する。
 */
const PINNED = { name: 'ベンチプレス', pins: ['3', '7'], interval_sec: 90 };

/**
 * 撮影用のラベル（adr/ux/label-chips-switch-the-history-and-the-copy.md /
 * adr/ux/label-colour-on-the-progress-dots.md）。図 `labels` と `progress-labels` の被写体。
 *
 * ★ **ベンチプレスに付ける。** 当日にカードがあり（チップ行が写る）、履歴が 6 回あって
 *   （推移タブで色の違いがグラフから読める）を両方満たすのはこの種目だけ。
 * ★ `name_en` を持つのは `Label.name` が**言語追従しないから**（`Routine.name` と同じ。
 *   利用者が付けた名前なので素通しで描かれる）。差し替えないと en の図に日本語が写る。
 * ★ 色は `presets::LABEL_COLOR_CHOICES` の先頭 2 つをそのまま書く。`core::clean_labels` は
 *   **不正な色だけ**を既定色で埋めて有効な色には触らないので、明示しておけば採番規則が
 *   変わっても図の色は動かない。
 * ★ ID は ROUTINES と同じく予約領域（1024 未満）の外に固定で書く（12 文字 base32）。
 *   **`i` / `l` / `o` / `u` は使えない** — `model.rs:46` の ALPHABET が
 *   `0123456789abcdefghjkmnpqrstvwxyz` で、紛らわしい 4 文字を落としてある。
 *   1 文字でも外れると `Id::from_str` が弾き、`Db` が丸ごと読めずプリセットへ戻る
 *   （**シードが消えるだけで例外は出ない**ので、静かに違う絵が撮れる）。
 */
const LABELS = {
  name: 'ベンチプレス',
  defs: [
    { id: '00000000zzy1', name: '高重量', name_en: 'Heavy', color: '#e0524a' },
    { id: '00000000zzy2', name: '高回数', name_en: 'Reps', color: '#e0912a' },
  ],
  // どの日にどのラベルを付けるか（daysAgo → `defs` の添字）。交互にして
  // 「すべて」の図で 2 色が混ざって出るようにする
  on: { 25: 0, 18: 1, 11: 0, 7: 1, 3: 0, 0: 1 },
};

/**
 * 撮影用のトレーニングメニュー（adr/ux/start-from-a-saved-routine.md）。
 *
 * ★ 置かないと設定タブに「まだありません」の 1 行しか写らず、この画面の目玉が
 *   README から読めない。上の SEED と同じ分割（胸 / 背中）で 2 本だけ置く。
 *
 * ★ ID は予約領域（1024 未満）の外に固定で書く。撮り直しても同じ絵になるように
 *   するためで、`IdGen` を通さないのはここが撮影用の直接注入だから（実アプリの
 *   採番経路ではない）。12 文字の base32 でないと `core::migrate` が弾く。
 *
 * ★ `name_en` を持つのは **`Routine.name` が言語追従しないから**。利用者が付けた名前
 *   なので `src/views/day.rs:419` が素通しで描く。差し替えないと `empty-day` の
 *   en の図に「胸の日」が日本語で写る（種目と部位は `ex_name` / `grp_name` を通るので英語になる）。
 */
const ROUTINES = [
  {
    id: '00000000zzz1',
    name: '胸の日',
    name_en: 'Chest day',
    names: ['ベンチプレス', 'ダンベルプレス', 'チェストフライ'],
  },
  {
    id: '00000000zzz2',
    name: '背中の日',
    name_en: 'Back day',
    names: ['懸垂', 'ラットプルダウン', 'デッドリフト'],
  },
];

/**
 * 撮影用の体重（`daysAgo` 28 → 0 の毎日）。推移タブの第2軸に出る（adr/ux/body-weight-second-axis-always-on.md）。
 *
 * ★ 記録日だけでなく**毎日**入れる。体重は毎日でトレーニングは週数回、という
 *   実際の使い方でしか X 軸の合併ドメイン（最後にトレした日より後の計量まで軸が
 *   伸びる）が絵に出ない。値は乱数にせず直書きして、撮り直しても同じ絵になるようにする。
 */
const BODY_WEIGHTS = [
  68.4, 68.6, 68.3, 68.5, 68.9, 68.7, 68.6, 69.0, 68.8, 69.1,
  68.9, 69.2, 69.4, 69.1, 69.3, 69.6, 69.4, 69.2, 69.5, 69.8,
  69.6, 69.9, 70.1, 69.8, 70.0, 70.3, 70.1, 70.4, 70.2,
].map((kg, i, all) => ({ daysAgo: all.length - 1 - i, kg }));

/** マニュアルの図を出す言語。`public/manual/<lang>/<id>.webp` の `<lang>` になる */
const LANGS = ['ja', 'en'];

/**
 * WebP の品質。**明示が必須。**
 *
 * ★ 省略すると Playwright の既定 100 = lossless になり、Chromium の lossless WebP は
 *   **PNG の約 2 倍**（実測 1179×600: PNG 45,169 / lossless 88,950 / q90 前後で 2 万台）。
 *   README の PNG を pre-commit から外した理由（1 回 383KB の churn）と同じ規模の
 *   膨張がそのまま戻る。
 */
const WEBP_QUALITY = 90;

/**
 * `reorder` の pad。**setup と `FIGS` の両方が要る**ので定数で持つ — 持ち上がった行は
 * 地色と角丸を持って兄弟より前へ出る（`styles.css` の `[data-drag="lift"]`）ので、
 * 縁が切れないようにする。同じセット行を撮る `drop-sets` と同じ 8px にしてあり、
 * これ以上広げると上の「前回までの記録」と下の「＋ セット」が半端に写り込む。
 * setup 側は自前でスクロールするときの余白に使う（`scroll: false`。理由は
 * `setupReorder` の doc）。
 */
const REORDER_PAD = 8;

/**
 * `reorder` で掴んだ後に指を動かす量（px、上向き）。
 *
 * ★ セット行は隙間なく積まれているので、10px 上げるとそのぶん**上の行へ食い込む**。
 *   `[data-drag="lift"]` は `z-index: 1` で兄弟より前に出るため、この重なりが
 *   「持ち上がって指について来ている」を 1 枚で見せる。
 * ★ **隣の箱の中心（`reorder::Slot::mid`）より小さいこと。** 越えると入れ替わりが
 *   起きて、`teardownReorder` の `mouse.up()` が並び順を db へ書く。行の高さは 46px 前後で
 *   中心まで 23px なので、10px なら倍の余裕がある。
 */
const LIFT_PX = 10;

/**
 * `reorder` で掴む位置を弾く帯の幅。`src/reorder.rs` の `EDGE_BAND` と同じ値
 * （**あちらが正**。ここは撮影が静かに壊れるのを防ぐための写し）。
 */
const EDGE_BAND_PX = 72;

/**
 * `whats-new` で書く既読番号。**1 固定**（理由は `setupWhatsNew` の doc）。
 * お知らせ番号は 1 から始まる単調増加なので、これで「2 番目以降が未読」になる。
 */
const WHATS_NEW_SEEN = 1;

/**
 * マニュアルの図。`targets` の外接矩形 + `pad` を `clip` に渡して撮る。
 * こうすると **`src/` に撮影専用の testid を 1 つも足さずに済む**。
 *
 * 全 12 章が 1 枚ずつ持つ（`src/manual.rs` の `MANUAL_CHAPTERS` と 1 対 1）。
 *
 * ★ **順序に意味がある。** 後ろの 2 つは page を汚すので、汚さないものより後に置く:
 *   - `copy-last` … UI 操作で当日に空のカードを 1 枚生やす
 *   - `whats-new` … `release_seen` を上書きして `reload()` する（以後の全図に効く）
 *   `empty-day` は別の日を選ぶが、次に当日へ戻ると `load_cards` が db から引き直して
 *   空カードが消える（`pick()` は db を書かない）。
 *
 * ★ **`reorder` は当日のカードを撮る図なので、当日の枚数と高さを動かす図より前に置く。**
 *   `copy-last` の後だと 3 枚目（空の懸垂）が生え、`exercise-memo` の後だとベンチプレスの
 *   カードが 4 つの入力欄ぶん伸びる。どちらも**全枚数撮影のときだけ**起きるので、
 *   単発撮影と絵が食い違う。`teardown` で pointer を離すので、後ろに置く必要は無い。
 *
 *   この順なら `--only=manual:<id>` の単発撮影と全枚数撮影が同じバイト列になる。
 */
const FIGS = [
  { id: 'progress-target', pad: 10, setup: setupProgressTarget },
  // ★ **`chart-readout` より前**。あちらは読み取り点を最新から動かし、`Chart` は
  //   ラベル行が増減しても作り直されない（`views/progress.rs` の `.selectors` の ★）ので、
  //   選んだ点がそのまま残る。後ろに置くと全枚数撮影のときだけカーソルが真ん中に写り、
  //   単発撮影と絵が食い違う
  { id: 'progress-labels', pad: 10, setup: setupProgressLabels },
  { id: 'chart-readout', pad: 10, setup: setupReadout },
  { id: 'labels', pad: 8, setup: setupLabels },
  // ★ db を書き換えないのでどこでもよいが、`setupMemoOpen` より前に置いて
  //   ベンチプレスのカードが畳まれた状態で撮る
  { id: 'drop-sets', pad: 8, setup: setupDropSets },
  { id: 'reorder', pad: REORDER_PAD, scroll: false, setup: setupReorder, teardown: teardownReorder },
  // ★ 上寄せ。中央寄せだと下端が sticky の「種目を追加」の帯（画面下 528px 付近に
  //   貼り付く）に潜り込む
  { id: 'exercise-memo', pad: 10, align: 'top', setup: setupMemoOpen },
  { id: 'empty-day', pad: 8, setup: setupEmptyDay },
  // ★ シートは position: fixed で画面幅いっぱい（styles.css の `.sheet`）なので
  //   pad を足すと必ず viewport の左右をはみ出す。ここだけ 0。
  //   スクロールしても動かないので中央寄せもしない（背後だけが動いて無駄）
  { id: 'accordions', pad: 0, scroll: false, setup: setupAccordions },
  { id: 'backup', pad: 0, scroll: false, setup: setupBackup },
  { id: 'copy-last', pad: 8, setup: setupCopyLast },
  // ★ 当日に 1 枚足す図。`copy-last` の後・`whats-new` の前（`whats-new` は FIGS の最後）
  { id: 'cardio', pad: 8, setup: setupCardio },
  // ★ 帯は画面幅いっぱいなので `accordions` / `backup` と同じく pad 0（足すと左右が
  //   はみ出す）。setup が自分で先頭へ戻すので中央寄せもしない
  { id: 'whats-new', pad: 0, scroll: false, setup: setupWhatsNew },
];

/**
 * 「新機能のお知らせ」の図。マニュアルの `FIGS` とは**別コンテキスト（ctx D/E）**で撮る
 * （`setupWeightLine` の doc を見よ。マニュアルの `FIGS` は順序依存で、混ぜると単発撮影と
 * 全枚数撮影の絵が食い違いうる）。
 *
 * 既存 id 1〜4 は図の基準（`adr/ux/whats-new-notes-are-user-facing-features-with-figures.md`）
 * より前なので図を付けない。id 5（体重の線）・id 7（有酸素）・id 8（休憩タイマー・±）に付く。
 */
const WN_FIGS = [
  { id: 'weight-line', pad: { top: 4, right: 4, bottom: 0, left: 4 }, setup: setupWeightLine, teardown: teardownWeightLine },
  // ★ `rest-timer` / `stepper` は `cardio-card` より前。`setupCardio` がトレッドミルの行を
  //   SHOT_NOW に打ち、休憩タイマーの起点（全日で最も新しい `at`）がそちらへ移るため
  { id: 'rest-timer', pad: { top: 8, right: 8, bottom: 0, left: 8 }, setup: setupRestTimer },
  { id: 'stepper', pad: 8, setup: setupStepper, teardown: teardownStepper },
  // ★ `rest-bottom` も `cardio-card` より前（起点を `rest-timer` と同じ種目に保つ）。
  //   帯は固定要素なので scroll: false。帯は画面幅いっぱい・下端がビューポートの下端に付くので、
  //   左右と下の pad は 0（足すとビューポートをはみ出す）
  { id: 'rest-bottom', pad: { top: 8, right: 0, bottom: 0, left: 0 }, scroll: false, setup: setupRestBottom, teardown: teardownRestBottom },
  { id: 'cardio-card', pad: 8, setup: setupCardio },
  // ★ id 10（記録テーブルのページ送り）。何も押さない（db も UI 状態も汚さない）。
  //   既定の対象（ベンチプレス・3M）のままの表の末尾と、その下のページ送りを 1 枚に写す
  { id: 'records-pager', pad: 8, setup: setupRecordsPager },
];

/**
 * 章「体重の線」。被写体は**設定の「体重の線」節（見出し + 3 本の行）**。
 *
 * ★ **`pad` は上・右・左 4、下だけ 0。** 上下左右 4 だった版は `weight-line-note`
 *   （`.settings > .settings-note` が `margin: 0 0 12px` で margin-top を 0 に潰す。
 *   `.settings-note` 単体の `margin: 6px 0` はここでは効かない）の 1 行目が数 px
 *   写り込んでいた。実測（ja、iPhone 15 Pro 相当 393 幅、dsf 2、CSS px）:
 *   最終行 `rows.last()` の下端 y=220（`.segmented` も同じ y=220 で行の箱と一致）、
 *   `weight-line-note` の上端 y=220 —— **隙間 0px。** `bottom = min(4, floor(0) - 1)`
 *   は負になるので 0 未満にはせず 0 とする。bottom 0 なら clip は行の下端で
 *   ぴったり止まり、note の文字は 1px も入らない。
 * ★ **上・左は 4 のまま。** `.settings-head` は `margin-left: -10px`
 *   （`styles.css:2098-2104`。`:first-child` のトップだけ 0）で `.screen` の左 padding
 *   14px（`:182`）に食い込み x ≈ 4px。left 8 だと `left = -4 < 0` で `clipOf` が
 *   「viewport をはみ出す」で throw する。left 4 なら left = 0、right ≈ 383 < 393。
 * ★ 見出し（h1「体重の線」/「Weight line」）を入れて図を自己完結させる。
 * ★ **セグメントは押さない。** `storage::save_weight_lines` が走って db を汚す
 *   （既定値 3M/6M 日ごと・1Y 週平均が被写体）。
 * ★ `weight-line-note` は入れない（長文で縦に伸びるだけ）。
 */
async function setupWeightLine(page) {
  await gotoTab(page, 'tab-settings', 'screen-settings');
  if ((await page.getByTestId('settings-back').count()) > 0) {
    await page.getByTestId('settings-back').click();
    await settle(page);
  }
  await page.getByTestId('settings-row-weight-line').click();
  const rows = page.getByTestId('weight-line-row');
  await waitFor(async () => (await rows.count()) === 3, '体重の線の行が 3 本出る');
  return [page.locator('.settings-head'), rows.first(), rows.last()];
}

/** [`setupWeightLine`] の後始末。設定ページの状態はタブ往復で保持されるので Root へ戻す */
async function teardownWeightLine(page) {
  await page.getByTestId('settings-back').click();
  await settle(page);
}

// ── 引数 ──────────────────────────────────────────────────────────────────────

const argv = process.argv.slice(2);
const check = argv.includes('--check');
const only = argv.find((a) => a.startsWith('--only='))?.slice('--only='.length) ?? null;
for (const a of argv) {
  if (a !== '--check' && !a.startsWith('--only=')) {
    throw new Error(`知らない引数: ${a}（--only=<kind>[,<kind>…] | <kind>:<id> / --check。kind は readme|manual|whatsnew）`);
  }
}

/**
 * `--only=` の種別リスト（カンマ区切り）を解く。
 *
 * ★ 既存の `--only=manual` / `--only=readme` / `--only=manual:<id>` の意味は変えない
 *   （後方互換）。`:<id>` は種別が 1 つのときだけ許す。`readme` に id は付かない。
 *   重複・複数種別 + id・未知 id は throw。
 */
let wantReadme = false;
let wantManual = false;
let wantWhatsnew = false;
let figFilter = null;
if (only === null) {
  wantReadme = true;
  wantManual = true;
  wantWhatsnew = true;
} else {
  const [kindsPart, idPart, ...rest] = only.split(':');
  if (rest.length > 0) throw new Error(`--only= の形が違う: ${only}`);
  const kinds = kindsPart.split(',');
  const seen = new Set();
  for (const kind of kinds) {
    if (seen.has(kind)) throw new Error(`--only= に種別が重複している: ${kind}`);
    seen.add(kind);
    if (kind === 'readme') wantReadme = true;
    else if (kind === 'manual') wantManual = true;
    else if (kind === 'whatsnew') wantWhatsnew = true;
    else throw new Error(`--only= は readme / manual / whatsnew のどれか: ${kind}`);
  }
  if (idPart) {
    if (kinds.length > 1) throw new Error('--only= に id を付けられるのは種別が 1 つのときだけ');
    if (kinds[0] === 'readme') throw new Error('--only=readme に図の指定は付かない');
    const list = kinds[0] === 'manual' ? FIGS : WN_FIGS;
    if (!list.some((f) => f.id === idPart)) {
      throw new Error(`知らない図: ${idPart}（${list.map((f) => f.id).join(' / ')}）`);
    }
    figFilter = idPart;
  }
}

const figs = FIGS.filter((f) => figFilter === null || f.id === figFilter);
const wnFigs = wantWhatsnew ? WN_FIGS.filter((f) => figFilter === null || f.id === figFilter) : [];

// ── 出力先 ────────────────────────────────────────────────────────────────────

// `--check` は**リポジトリに 1 バイトも書かない**。一時ディレクトリへ撮ってから比べる
const outRoot = check ? await mkdtemp(join(tmpdir(), 'fitness-memo-shots-')) : REPO_ROOT;
const readmeOut = (file) => join(outRoot, 'assets', file);
const manualOut = (lang, id) => join(outRoot, 'public', 'manual', lang, `${id}.webp`);
const manualRepo = (lang, id) => join(REPO_ROOT, 'public', 'manual', lang, `${id}.webp`);
const whatsnewOut = (lang, id) => join(outRoot, 'public', 'whatsnew', lang, `${id}.webp`);
const whatsnewRepo = (lang, id) => join(REPO_ROOT, 'public', 'whatsnew', lang, `${id}.webp`);

// ── ページ側に流し込む init script ────────────────────────────────────────────

/**
 * `display-mode: standalone` の偽装。
 *
 * ★ CDP の Emulation.setEmulatedMedia に display-mode を渡しても
 *   matchMedia('(display-mode: standalone)') は false のままだった。
 *   代わりにその問い合わせだけを常に真になるクエリ（'all'）へ差し替える。
 *   本物の MediaQueryList を返すので matches 以外の面も壊れない。
 */
function fakeStandalone() {
  const orig = window.matchMedia.bind(window);
  window.matchMedia = (q) =>
    (String(q).includes('display-mode: standalone') ? orig('all') : orig(q));
}

/**
 * `localStorage` への注入。init script は**文書ごとに毎回**走るので、reload しても
 * 同じ状態から始まる。
 *
 * ★ init script は `about:blank` の初期文書でも走る。そこは opaque origin なので
 *   `localStorage` へ触ると SecurityError を投げる。origin を見てから try/catch で囲む。
 */
function seedStorage({ ui, db }) {
  if (location.origin === 'null') return;
  try {
    // ★ storage.rs の UI_KEY / KEY と一致していること。schema 世代ごとにキーを切る運用
    //   （adr/storage/storage-key-per-schema-generation.md）なので、ここが古いと
    //   getItem が null を返して黙って落ちる
    localStorage.setItem('fitness-memo/ui/v1', ui);
    if (db) localStorage.setItem('fitness-memo/v3', db);
  } catch {
    // opaque origin。本物の文書で撮り直される
  }
}

/**
 * UI 状態。**`manual_hint_dismissed: true` を全 context に書く。**
 *
 * ★ このスクリプトは standalone を偽装するので `ManualHint` の出現条件
 *   （`applicable && !install_hint_dismissed()`）が真になり、記録タブの手掛かりが
 *   **図に焼き込まれる**。README の 1-record.png は `today-date` を中央に置く
 *   viewport 撮りなので、可視域に置いた手掛かりは確実に写り込む。
 *
 * ★ `fitness-memo/ui/v1` は `Db` とは別のキー（adr/storage/ui-state-in-separate-key.md）。
 *   `UiState` の全フィールドが `#[serde(default)]` なので、まだ実装されていない
 *   フィールドを先に書いても既存の版が黙って無視するだけで害はない。
 */
const UI_STATE = JSON.stringify({ manual_hint_dismissed: true });

// ── 小道具 ────────────────────────────────────────────────────────────────────

/** 条件が満たされるまで待つ。**一律待ちを置かないため**の道具 */
async function waitFor(fn, what, timeoutMs = 10_000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (await fn()) return;
    if (Date.now() > deadline) throw new Error(`待ち切れなかった: ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

/**
 * rAF を 2 フレーム待つ。
 *
 * ★ `pick()` は `scroll_to_id` → **rAF の次フレーム**で `scroll_into_view()` する
 *   （day.rs:385-394 の `pick` → `views::mod` の `scroll_to_id`）。そのフレームより先に `boundingBox()` を
 *   測ると座標が 1 フレームぶんずれ、run ごとに違う絵が出る。fake clock 下でも
 *   rAF は実時間で発火するので、待てば必ず追いつく。
 */
const settle = (page) =>
  page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

/**
 * 撮る対象の**外接矩形**を viewport の中央（`align: 'top'` なら上端 + `margin`）へ入れる。
 *
 * ★ 対象 1 つを `scrollIntoView({ block: 'center' })` するのでは足りない。図は複数の
 *   要素の外接矩形なので、真ん中の 1 つを中央に置いても上下がはみ出しうる。
 * ★ スクロール量を整数へ丸める。小数のスクロール位置はサブピクセルの描画差を生み、
 *   同じ UI から違うバイト列が出る。
 * ★ 端で止まって狙った位置に来ないことはある。その場合も clipOf の viewport 判定と
 *   assertNoStickyOverlap が守る。
 */
async function scrollUnion(page, targets, { align = 'center', margin = 0 } = {}) {
  const boxes = [];
  for (const t of targets) {
    const b = await t.boundingBox();
    if (!b) throw new Error('クリップの対象が画面に無い');
    boxes.push(b);
  }
  const top = Math.min(...boxes.map((b) => b.y));
  const bottom = Math.max(...boxes.map((b) => b.y + b.height));
  const delta =
    align === 'top'
      ? Math.round(top - margin)
      : Math.round((top + bottom) / 2 - (await page.evaluate(() => innerHeight)) / 2);
  if (delta !== 0) {
    await page.evaluate((d) => window.scrollBy({ top: d, behavior: 'instant' }), delta);
    await settle(page);
  }
}

/**
 * sticky な「種目を追加」の帯が図に被っていないこと。
 *
 * ★ `.add-wrap` は `bottom: タブバー + 8px` に貼り付く（styles.css:1020-1034）ので、
 *   viewport に収まっていても**下の方を撮ると帯の地色が図に焼き込まれる**。
 *   clipOf の viewport 判定では捕まらない静かな壊れ方なので、別に見る。
 * ★ シート（`<dialog>`）を撮る図は帯を手前から覆い隠すので対象外。
 */
async function assertNoStickyOverlap(page, clip, figId) {
  if ((await page.locator('dialog[open]').count()) > 0) return;
  const bar = page.locator('.add-wrap');
  // ★ **count() で先に確かめる。** 要素が無いまま boundingBox() を呼ぶと
  //   既定のタイムアウト 30 秒まで待ってから投げる（推移タブには帯が無いので、
  //   catch で握り潰すと撮影が黙って 30 秒延びる。実測で踏んだ）
  if ((await bar.count()) === 0) return;
  const box = await bar.boundingBox();
  if (!box) return;
  const hit =
    box.x < clip.x + clip.width &&
    box.x + box.width > clip.x &&
    box.y < clip.y + clip.height &&
    box.y + box.height > clip.y;
  if (hit) {
    throw new Error(
      `図 ${figId} に sticky の「種目を追加」の帯が被る: 帯 ${JSON.stringify(box)} / clip ${JSON.stringify(clip)}`,
    );
  }
}

/**
 * 開きっぱなしのシートを閉じる。
 *
 * ★ `Sheet` はネイティブ `<dialog>` を `show_modal()` で開くので、開いている間は
 *   **背後のタブもカレンダーも押せない**（top layer が pointer events を奪う）。
 *   図と図の間で状態を持ち越さないよう、タブへ移る前に必ず畳む。
 *   Esc は ✕ / 背景タップと同じ `on_close` に集まる（views/mod.rs の `Sheet`）。
 */
async function closeAnySheet(page) {
  const open = page.locator('dialog[open]');
  if ((await open.count()) === 0) return;
  await page.keyboard.press('Escape');
  await open.first().waitFor({ state: 'hidden' });
  await settle(page);
}

/**
 * シートが**登場アニメーションを終えて**下端に着くまで待つ。
 *
 * ★ `waitFor({ state: 'visible' })` では足りない。`.sheet` は `translate: 0 100%` から
 *   0.22s かけて上がってくる（styles.css の `.sheet` / `@starting-style`）ので、可視に
 *   なった直後に `boundingBox()` を測ると**まだ画面の下にはみ出している**。
 *   `animations: 'disabled'` は撮る瞬間にしか効かないので、clip の計算には間に合わない。
 * ★ 一律待ちにしない。`translate` が終端（`0 0`）に落ちたことをそのまま条件にする。
 *   Chromium は `0 0` を `0px` へ畳んで返すので、両方の綴りを終端として受ける。
 */
async function waitForSheetOpen(page, sheet) {
  await sheet.waitFor({ state: 'visible' });
  const settled = new Set(['none', '0px', '0px 0px']);
  await waitFor(
    async () => settled.has(await sheet.evaluate((el) => getComputedStyle(el).translate)),
    'シートが登場アニメーションを終えて下端に着く',
  );
  await settle(page);
}

/** タブを切り替えて先頭へ戻す。タブを跨いでもスクロール位置は持ち越されるので毎回戻す */
async function gotoTab(page, testid, screen) {
  await closeAnySheet(page);
  await page.getByTestId(testid).click();
  await page.getByTestId(screen).waitFor({ state: 'visible' });
  await page.evaluate(() => window.scrollTo(0, 0));
  await settle(page);
}

/** カレンダーの日を選ぶ */
async function selectDay(page, date) {
  const day = page.locator(`[data-testid="cal-day"][data-date="${date}"]`);
  await day.waitFor({ state: 'visible' });
  await day.click();
  await settle(page);
}

/**
 * `targets` の外接矩形 + `pad` を clip にする。
 *
 * ★ **自分で整数化してから渡す。** Playwright は `trimClipToSize` の後
 *   `enclosingIntSize`（= floor）で **width/height だけ**を丸め、**x/y は小数のまま**
 *   CDP へ渡す。右と下の pad が最大 1px 欠け、サブピクセルの揺れで寸法が 1px 動く。
 *   `enclosingIntRect` 相当（floor x/y, ceil x2/y2）にすれば入力が整数になって揺れない。
 *
 * ★ **viewport をはみ出したら落とす。** `trimClipToSize` は黙って切るので、
 *   欠けた図が静かにできる。左右も切られるので x も見る
 *   （既存の standalone 検証と同じ「撮ってから気づかない」ための作法）。
 *
 * ★ **`pad` は数値か `{ top, right, bottom, left }` を受ける。** 数値のときは
 *   4 辺とも同じ値になり、以前の挙動（マニュアル 24 枚・README 3 枚）から
 *   1px も変わらない（`{ top: pad, right: pad, bottom: pad, left: pad }` と等価）。
 *   辺ごとに変えたいのは、被写体のすぐ下にある別要素の一部が数px だけ写り込む
 *   場合（`weight-line` の bottom）のように、4 辺を揃えると削れないケースがあるため。
 */
async function clipOf(page, targets, pad, viewport) {
  const { top: padTop, right: padRight, bottom: padBottom, left: padLeft } =
    typeof pad === 'number' ? { top: pad, right: pad, bottom: pad, left: pad } : pad;
  const boxes = [];
  for (const t of targets) {
    const b = await t.boundingBox();
    if (!b) throw new Error('クリップの対象が画面に無い');
    boxes.push(b);
  }
  const left = Math.min(...boxes.map((b) => b.x)) - padLeft;
  const top = Math.min(...boxes.map((b) => b.y)) - padTop;
  const right = Math.max(...boxes.map((b) => b.x + b.width)) + padRight;
  const bottom = Math.max(...boxes.map((b) => b.y + b.height)) + padBottom;
  const x = Math.floor(left);
  const y = Math.floor(top);
  const clip = { x, y, width: Math.ceil(right) - x, height: Math.ceil(bottom) - y };
  const over =
    clip.x < 0 ||
    clip.y < 0 ||
    clip.x + clip.width > viewport.width ||
    clip.y + clip.height > viewport.height;
  if (over) {
    throw new Error(
      `クリップが viewport(${viewport.width}×${viewport.height}) をはみ出す: ${JSON.stringify(clip)}`,
    );
  }
  return clip;
}

/** 日本語（かな・カナ・漢字・半角カナ）が 1 文字でも含まれるか */
const JAPANESE = /[ぁ-ゟ゠-ヿ㐀-䶿一-鿿ｦ-ﾟ]/;

/**
 * **en の図に日本語が写らないこと**を図ごとに確かめる。
 *
 * ★ ctx C の `Db` は ja 由来（`Exercise.name` は日本語のまま保存されている）で、
 *   表示だけが `ex_name` / `grp_name` を通って英語になる。誰かが `Exercise.name` を
 *   素通しで描いたら en の図が黙って日本語になる。
 *
 * ★ `card-name` 1 本では足りない。あれは記録タブの見出しなので、`ex_name` / `grp_name`
 *   を通していない画面（`routine-candidate` の見出しなど）を捕まえられない。
 *   **撮る図に実際に写るものだけを、図ごとに見る。**
 */
async function assertEnglish(targets, figId) {
  for (const t of targets) {
    const text = (await t.evaluate((el) => el.textContent ?? '')).replace(/\s+/g, ' ').trim();
    const hit = text.match(JAPANESE);
    if (hit) {
      throw new Error(`en の図 ${figId} に日本語が写る（${hit[0]}）: ${text.slice(0, 120)}`);
    }
  }
}

/** 偽装が効いていないと「ホーム画面に追加してください」バナーが写り込む */
async function assertStandalone(page, label) {
  const ok = await page.evaluate(() => window.matchMedia('(display-mode: standalone)').matches);
  if (!ok) throw new Error(`${label}: display-mode: standalone の偽装が効いていない`);
}

// ── シードから引く ID とインデックス ──────────────────────────────────────────

/**
 * setup が使う ID を**シード JSON から引く**。
 *
 * ★ ID を手書きしない。12 文字 Crockford base32 のタイポが別の種目に当たると、
 *   誤った絵が黙って出る（落ちてくれない）。
 * ★ 名前でも引かない。ctx C は表示が英語なので、ラベル一致では解決できない。
 */
function seedIndex(json) {
  const db = JSON.parse(json);
  const byName = (name) => {
    const e = db.exercises.find((x) => x.name === name);
    if (!e) throw new Error(`プリセットに無い種目: ${name}`);
    return e;
  };
  /**
   * 「種目を追加」シートでの (部位, 種目) の並び順。
   *
   * ★ シートは**中身が 0 の部位を出さない**（day.rs:696）ので、出る部位だけを数える。
   *   部位は `order` 順、種目も部位内で `order` 順（day.rs:690）。
   */
  const pickIndex = (name) => {
    const ex = byName(name);
    const shown = [...db.groups]
      .sort((a, b) => a.order - b.order)
      .filter((g) => db.exercises.some((e) => e.group_id === g.id && !e.archived));
    const group = shown.findIndex((g) => g.id === ex.group_id);
    const inGroup = db.exercises
      .filter((e) => e.group_id === ex.group_id && !e.archived)
      .sort((a, b) => a.order - b.order);
    const exercise = inGroup.findIndex((e) => e.id === ex.id);
    if (group < 0 || exercise < 0) throw new Error(`シートに出ない種目: ${name}`);
    return { group, exercise };
  };
  return { byName, pickIndex };
}

/**
 * ctx C（en）へ流す JSON。**利用者が付けた名前だけ**を英語に差し替える —
 * `Routine.name`（`src/views/day.rs:419` が素通しで描く）と `Label.name`
 * （`src/views/day.rs` / `src/views/progress.rs` のチップが同じく素通し）の 2 つ。
 *
 * ★ 種目・部位の名前は差し替えない。`src/presets.rs:50-53` が「名前は言語で変わるが
 *   ID は変わらない」を保証し、`views::mod` の `ex_name` / `grp_name`（mod.rs:244, 249）が
 *   表示を `cur_lang()` に追従させる。**シードの英訳は要らない。**
 */
function englishNames(json) {
  const db = JSON.parse(json);
  const routines = new Map(ROUTINES.map((r) => [r.id, r.name_en]));
  for (const r of db.routines ?? []) {
    const name = routines.get(r.id);
    if (name) r.name = name;
  }
  const labels = new Map(LABELS.defs.map((l) => [l.id, l.name_en]));
  for (const e of db.exercises ?? []) {
    for (const l of e.labels ?? []) {
      const name = labels.get(l.id);
      if (name) l.name = name;
    }
  }
  return JSON.stringify(db);
}

// ── 図ごとの setup ────────────────────────────────────────────────────────────
//
// setup は「撮る直前の状態」を作り、clip の対象になる locator の配列を返す。
// スクロール（scrollUnion）とクリップ（clipOf）は shootFigs が共通に行うので、
// setup は**位置を決めない**。

/**
 * 章 1「推移タブの絞り込み」。被写体は**両方に値が入ったセレクタの行**。
 *
 * ★ **`selectOption` は value（ID 文字列）で指定する**（`setupReadout` と同じ理由 —
 *   ラベル「胸」は en コンテキストで解決できない）。
 * ★ 返すのは 2 つの `<select>` の union。`.target-row` の枠ではなく中身の外接矩形で
 *   切ると、章が言う「2 つのセレクタ」だけが図に残る。
 */
async function setupProgressTarget(page, { ids }) {
  await gotoTab(page, 'tab-progress', 'screen-progress');
  const bench = ids.byName(PINNED.name);
  const group = page.getByTestId('group-select');
  const exercise = page.getByTestId('exercise-select');
  await group.selectOption(String(bench.group_id));
  await exercise.selectOption(String(bench.id));
  // 種目まで入ると初めてグラフが出る。ここを待たないと下の要素が動いている途中で撮れる
  await page.getByTestId('chart').waitFor({ state: 'visible' });
  await settle(page);
  return [group, exercise];
}

/**
 * 章 2「グラフをタップすると別の点へ動く」。
 *
 * ★ **`selectOption` は value（ID 文字列）で指定する。** progress.rs:584-588 / 614 が
 *   `<option value=id.to_string()>` なので、ラベル「胸」は en コンテキストで解決できない。
 * ★ **`chart-hit` は band ごとに複数ある。** 素の `getByTestId('chart-hit').click()` は
 *   strict mode violation になるので中央の 1 本を押す。
 * ★ **読み取り欄は既定で出ている**（chart.rs:88-92 の Effect が最新点を選ぶ）ので、
 *   「可視待ち」では何も検証できない。`chart-cursor` の `line` の `x1` が動いたことを見る。
 */
async function setupReadout(page, { ids }) {
  await gotoTab(page, 'tab-progress', 'screen-progress');
  const bench = ids.byName(PINNED.name);
  await page.getByTestId('group-select').selectOption(String(bench.group_id));
  await page.getByTestId('exercise-select').selectOption(String(bench.id));
  const chart = page.getByTestId('chart');
  await chart.waitFor({ state: 'visible' });

  const cursorX = () => page.getByTestId('chart-cursor').locator('line').getAttribute('x1');
  const atLatest = await cursorX();
  const hits = page.getByTestId('chart-hit');
  await waitFor(async () => (await hits.count()) >= 3, 'chart-hit が 3 本以上出る');
  const n = await hits.count();
  await hits.nth(Math.floor(n / 2)).click();
  await waitFor(async () => (await cursorX()) !== atLatest, 'chart-cursor が最新点から動く');

  return [chart, page.getByTestId('chart-readout')];
}

/**
 * 章 5「ラベルで推移を絞る」。被写体は**チップ行と色の付いた点**。
 *
 * ★ **チップは押さない。** 「すべて」のままだと 2 色の点が混ざって出るので、
 *   1 枚で「チップ行が凡例」と「点に色が乗る」の両方が読める。
 * ★ **色が乗っていることを撮る前に確かめる。** `--dot` が載らないと点は `--accent`
 *   のままで、図としては「ラベル無しの推移タブ」と区別が付かない — 静かに壊れる。
 */
async function setupProgressLabels(page, { ids }) {
  await gotoTab(page, 'tab-progress', 'screen-progress');
  const bench = ids.byName(LABELS.name);
  await page.getByTestId('group-select').selectOption(String(bench.group_id));
  await page.getByTestId('exercise-select').selectOption(String(bench.id));
  const row = page.getByTestId('progress-label-row');
  await row.waitFor({ state: 'visible' });
  const chart = page.getByTestId('chart');
  await chart.waitFor({ state: 'visible' });
  const coloured = page.locator('.chart-dot[style*="--dot"]');
  await waitFor(async () => (await coloured.count()) >= 2, '色の付いた点が 2 個以上出る');
  await settle(page);
  return [row, chart];
}

/**
 * 章 4「種目ごとのラベル」。被写体は**カードのチップ行と、その下の履歴**。
 *
 * ★ **チップは押さない。** 既定の「指定なし」のままだと履歴が全部見えるので、
 *   「ラベル列（4 列目）がある」と「先頭は指定なし」が 1 枚で読める。
 * ★ `.lbl-row` / `.last-rows` には testid が無いので CSS で引く
 *   （`.add-wrap` / `.menu-copy-label` と同じ作法）。
 */
async function setupLabels(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const card = page.locator(`#card-${ids.byName(LABELS.name).id}`);
  await card.waitFor({ state: 'visible' });
  const chips = card.getByTestId('label-chip');
  // 「指定なし」+ 定義したぶん。定義が届いていないとチップ行ごと描かれない
  await waitFor(
    async () => (await chips.count()) === LABELS.defs.length + 1,
    'チップが「指定なし」+ 定義数だけ出る',
  );
  return [card.locator('.lbl-row'), card.locator('.last-rows')];
}

/**
 * 章「ドロップセット」。被写体は**段が 2 つ入ったセット行**。
 *
 * ★ 足す口（`drop-add`）は文字ラベルを持たないアイコンなので、
 *   「回数欄の右隣」という位置が図でしか伝わらない（adr/ux/drop-sets-as-a-box-under-the-main-set.md 決定 1）。
 * ★ 段はシードで入れる。UI 操作で足すと 1 打鍵ごとに db が動いて絵が揺れる
 *   （PINNED と同じ理由）。
 * ★ 対象は「1 本目のメインセット行」から「最後の段」まで。こうすると**段を持たない
 *   セット行と持つセット行が同じ図に並ぶ**ので、字下げと番号の有無の差が読める。
 */
async function setupDropSets(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const card = page.locator(`#card-${ids.byName('ダンベルプレス').id}`);
  await card.waitFor({ state: 'visible' });
  const rows = card.getByTestId('set-row');
  await waitFor(async () => (await rows.count()) === 3, 'セット行が 3 本出る');
  const drops = card.getByTestId('drop-row');
  await waitFor(async () => (await drops.count()) === 2, '段が 2 行出る');
  return [rows.first(), drops.last()];
}

/**
 * 章 4「＋ メモ 1 つで 4 つが一斉に開く」。**一番効く図。**
 *
 * ★ `note-toggle` は**カードごとにある**ので、必ずカードへスコープを絞ってから押す。
 */
async function setupMemoOpen(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const card = page.locator(`#card-${ids.byName(PINNED.name).id}`);
  await card.waitFor({ state: 'visible' });
  await card.getByTestId('note-toggle').click();
  for (const t of ['set-note', 'pin-box', 'interval-box', 'exercise-note']) {
    await card.getByTestId(t).first().waitFor({ state: 'visible' });
  }
  // ★ 開いた結果フッタが sticky の帯に隠れていれば rAF で隠れたぶんだけ見せる補正が
  //   入るようになった（adr/ux/viewport-after-card-height-changes.md）。scrollUnion が
  //   位置を測る前にその補正を着地させる（:409-418 の settle と同じ規約）
  await settle(page);
  // ★ **セット行から種目メモまで。** 4 つ目（セット行ごとのメモ欄）はセット行の中に
  //   あるので、`pin-box` / `interval-box` / `exercise-note` の 3 つだけでは章 4 の主張
  //   （1 つのトグルで 4 つが一斉に開く）が図に写らない。
  // ★ **フッタの「＋ メモ」までは伸ばせない。** カード全体は 635px で 393×659 に入らず、
  //   フッタ（540-593）は sticky の帯（528-594）の裏にある。押す場所は本文が説明する。
  // ★ 種目メモの「メモ」ラベルは入力欄と同じ行（.ex-note は flex）なので、
  //   入力欄を対象にすれば外接矩形に入る。
  return [card.getByTestId('set-row').first(), card.getByTestId('exercise-note')];
}

/**
 * 章 5「空の日だけ候補リストが出る」。
 *
 * ★ 体重だけの日を選ぶ。カードが 1 枚でもあると候補は消える（day.rs:404-414 の `candidates`）。
 */
async function setupEmptyDay(page) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_WEIGHT_ONLY);
  await page.getByTestId('menu-copy').waitFor({ state: 'visible' });

  // ★ **リストの末尾までは撮らない。** 「種目を追加」の帯は sticky で
  //   `bottom: タブバー + 8px` に貼り付く（styles.css の `.add-wrap`）ので、
  //   候補が 6 件並ぶこの日は**最後の 1 枚が帯の地色に半分隠れる**。
  //   そのまま撮ると図が壊れて見えるので、2 つの出所が読める最小限で切る。
  const recent = page.getByTestId('menu-candidate');
  await waitFor(async () => (await recent.count()) >= 2, '「最近の記録から」が 2 件以上出る');
  return [page.locator('.menu-copy .menu-copy-label').first(), recent.nth(1)];
}

/**
 * 章 6「部位の折りたたみは 1 つだけ開く」。被写体は**記録タブの「種目を追加」シート**。
 *
 * ★ メニュー編集シートは撮らない。あそこだけ `ex_name` / `grp_name` を通しておらず
 *   （別 PR で直す既存バグ）、en の図に日本語が写る。
 */
async function setupAccordions(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  await page.getByTestId('add-exercise').click();
  const sheet = page.getByTestId('add-sheet');
  // ★ 可視待ちだけでは足りない（`waitForSheetOpen` の doc）。この図は後続の
  //   待ちが偶然 0.22s を超えていて助かっていたが、条件で押さえておく
  await waitForSheetOpen(page, sheet);
  const { group } = ids.pickIndex(PINNED.name);
  await page.getByTestId('pick-group-toggle').nth(group).click();
  const opened = page.getByTestId('pick-group').nth(group).getByTestId('pick-exercise');
  await waitFor(async () => (await opened.count()) > 0, '部位が 1 つ開く');
  await settle(page);
  return [sheet];
}

/**
 * 章 3「前回をコピーはその日のセットが空のときだけ出る」。
 *
 * ★ **`sets: []` のログをシードする手口は使えない。** `storage::load` が必ず
 *   `core::migrate` → `normalize` → `dedupe_logs` を通し、`.filter(|l| !l.is_empty())`
 *   が**セット空・メモ空のログを落とす**ので、カードが生えず `copy-last` も出ない。
 *   `add-exercise` → `pick-exercise` の **UI 操作**で当日の空カードを作る。
 *
 * ★ **選ぶ種目は当日にセットを持たないもの**に限る。シードは当日にベンチプレスと
 *   ダンベルプレスを持つので、その 2 つでは `show_copy`（day.rs:943）が偽になる。
 *
 * ★ `pick()` の rAF スクロールと競合する。**2 フレーム待ってから** shootFigs の
 *   `scrollUnion` が位置を上書きするので、run ごとに絵が変わらない。
 */
async function setupCopyLast(page, { ids }) {
  const name = '懸垂';
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  await page.getByTestId('add-exercise').click();
  await page.getByTestId('add-sheet').waitFor({ state: 'visible' });
  const { group, exercise } = ids.pickIndex(name);
  await page.getByTestId('pick-group-toggle').nth(group).click();
  await page.getByTestId('pick-group').nth(group).getByTestId('pick-exercise').nth(exercise).click();
  await page.getByTestId('add-sheet').waitFor({ state: 'hidden' });
  await settle(page);

  const card = page.locator(`#card-${ids.byName(name).id}`);
  await card.getByTestId('copy-last').waitFor({ state: 'visible' });
  return [card];
}

/**
 * 章 12「有酸素を記録する」と新機能のお知らせの図。被写体は**記録タブのトレッドミルのカード**
 * （区間 2 行と、距離・時間を出す合計の行）。
 *
 * ★ 有酸素の種目は `SEED` に無いので、`setupCopyLast` と同じく種目シートから UI で足して打つ。
 *   区間の値は `setupCopyLast` の懸垂と違い、行ごとに打つ（「+ 区間」が直前の行を写す）。
 */
async function setupCardio(page, { ids }) {
  const name = 'トレッドミル';
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  await page.getByTestId('add-exercise').click();
  await page.getByTestId('add-sheet').waitFor({ state: 'visible' });
  const { group, exercise } = ids.pickIndex(name);
  await page.getByTestId('pick-group-toggle').nth(group).click();
  await page.getByTestId('pick-group').nth(group).getByTestId('pick-exercise').nth(exercise).click();
  await page.getByTestId('add-sheet').waitFor({ state: 'hidden' });
  await settle(page);

  const card = page.locator(`#card-${ids.byName(name).id}`);
  const rows = card.getByTestId('set-row');
  await rows.first().getByTestId('cardio-min').fill('15');
  await rows.first().getByTestId('cardio-kmh').fill('4.8');
  await rows.first().getByTestId('cardio-incline').fill('12');
  await card.getByTestId('add-set').click();
  await waitFor(async () => (await rows.count()) === 2, '区間の行が 2 本出る');
  // 2 行目は直前の行（15 分・4.8 km/h・12%）を写したまま。傾斜だけ 15 % に変える
  await rows.nth(1).getByTestId('cardio-incline').fill('15');
  // フォーカスが入力欄に残ると `.kb-open` が付いて下の図の並びが変わるので外す（e2e と同じ）
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await waitFor(async () => (await card.getByTestId('cardio-total').count()) === 1, '合計の行が出る');
  return [card];
}

/**
 * 新機能のお知らせ id 8 の「休憩タイマー」の図。被写体は**ダンベルプレスのカードの見出し**
 * （種目名と「休憩 2:00」）。
 *
 * ★ 当日の最後のセットが 10:28、`SHOT_NOW` が 10:30 なので、経過が 2:00 で出る。
 *   起点はダンベルプレス（記録の最後に打った種目）。ベンチプレスは `PINNED` で
 *   見出しにピンが付くので、休憩タイマーの図には使わない。
 * ★ 下だけ 0（見出しの直下の行が写り込むため）。
 */
async function setupRestTimer(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const card = page.locator(`#card-${ids.byName('ダンベルプレス').id}`);
  await card.getByTestId('rest-timer').waitFor({ state: 'visible' });
  await settle(page);
  return [card.locator('.card-head')];
}

/**
 * 新機能のお知らせ id 8 の「± ボタン」の図。被写体は**ベンチプレスの 3 行目のセット行の
 * 重さの欄を開いたときに、その上に出る − / ＋ の箱**と、その行。
 *
 * ★ 欄をタップすると `stepper` が出る。箱はその欄の上に付くので、行も一緒に入れて
 *   「どの欄の上に出ているか」が 1 枚で分かるようにする（union の clip）。
 */
async function setupStepper(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const card = page.locator(`#card-${ids.byName('ベンチプレス').id}`);
  const row = card.getByTestId('set-row').last();
  await row.getByTestId('set-weight').click();
  // ★ `stepper` は欄ごとに DOM にあり（重さ・回数の 2 種 × 全行）、見えるのは開いた欄の 1 つ。
  //   `getByTestId('stepper')` 単独では strict mode で落ちるので、行の中の最初（重さ）で待つ
  const box = row.getByTestId('stepper').first();
  await box.waitFor({ state: 'visible' });
  await settle(page);
  return [box, row];
}

/**
 * 新機能のお知らせ id 10 の図。被写体は**推移タブの記録テーブルの末尾の行**と、その下の
 * ページ送り（表示件数 + 範囲 + « ‹ › »）。
 *
 * ★ 何も押さない。既定の対象（ベンチプレス・3M）のまま撮る。ページ送りは行数に関係なく
 *   出るので、件数の多寡で図が変わらない。
 */
async function setupRecordsPager(page) {
  await gotoTab(page, 'tab-progress', 'screen-progress');
  const rows = page.getByTestId('record-row');
  await rows.last().waitFor({ state: 'visible' });
  await settle(page);
  return [rows.last(), page.getByTestId('records-pager')];
}

/**
 * 新機能のお知らせ id 9 の図。被写体は**タブバーの上に出た休憩タイマーの帯**と、その下の
 * タブバー（帯が何の上に乗るかを 1 枚で見せる）。
 *
 * ★ 設定の「休憩タイマー」を「画面の下」にしてから記録タブへ戻る。起点は `rest-timer` と
 *   同じ（ダンベルプレス）。`teardownRestBottom` で「カードの見出し」へ戻す（ctx 全体の
 *   設定を汚さないため）。
 */
async function setupRestBottom(page) {
  await gotoTab(page, 'tab-settings', 'screen-settings');
  if ((await page.getByTestId('settings-back').count()) > 0) {
    await page.getByTestId('settings-back').click();
    await settle(page);
  }
  await page.getByTestId('settings-row-rest-pos').click();
  await page.locator('[data-testid="rest-pos-btn"][data-pos="bottom"]').click();
  await settle(page);
  await page.getByTestId('settings-back').click();
  await settle(page);
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const strip = page.getByTestId('rest-strip');
  await strip.waitFor({ state: 'visible' });
  await settle(page);
  return [strip, page.getByTestId('bottom-tabs')];
}

/** [`setupRestBottom`] の後始末。設定を「カードの見出し」へ戻す（以後の図に帯を残さない） */
async function teardownRestBottom(page) {
  await gotoTab(page, 'tab-settings', 'screen-settings');
  if ((await page.getByTestId('settings-back').count()) > 0) {
    await page.getByTestId('settings-back').click();
    await settle(page);
  }
  await page.getByTestId('settings-row-rest-pos').click();
  await page.locator('[data-testid="rest-pos-btn"][data-pos="card"]').click();
  await settle(page);
  await page.getByTestId('settings-back').click();
  await settle(page);
}

async function teardownStepper(page) {
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await waitFor(
    async () => (await page.locator('[data-testid="stepper"]:visible').count()) === 0,
    '± の箱が消える',
  );
}

/**
 * 章 11「書き出しと読み込み」。被写体は**エクスポート / インポートのシート**。
 *
 * ★ `accordions` と同じく `pad: 0` / `scroll: false`。`.sheet` は `position: fixed` で
 *   画面幅いっぱいなので pad を足すと必ず viewport をはみ出し、スクロールしても
 *   シートは動かない（背後だけが動いて無駄）。
 */
async function setupBackup(page) {
  await gotoTab(page, 'tab-settings', 'screen-settings');
  await page.getByTestId('open-backup').click();
  const sheet = page.getByTestId('backup-sheet');
  await waitForSheetOpen(page, sheet);
  return [sheet];
}

/**
 * 章 10「並び替え」。被写体は**セット行を番号で掴んで持ち上げた状態**。
 *
 * ★ **カードではなくセット行を撮る。** 章がいちばん伝えたいのは「セット行だけは
 *   左端の番号を掴んだ瞬間に動き始める（待ち時間が無い）」で、その掴み口
 *   （`.set-no`）は**文字ラベルを持たない当たり判定**なので、位置を文章だけでは
 *   特定させられない — `drop-sets` の `drop-add` と同じ「図を持たせる基準」に当たる。
 *   行は 46px 前後なので、**持ち上がった行と上下の行が 1 枚に収まる**（カードは
 *   1 枚 400px 超で、上下と一緒には viewport に入らなかった）。
 *
 * 押しっぱなしのまま撮るので、`mouse.up()` は撮影の**後**（[`teardownReorder`]）。
 * `shootFigs` が `fig.teardown` を呼ぶ。
 *
 * ★ **待ち時間はゼロなので一律待ちを置かない。** `pointerdown` の中で
 *   `row_drag` が立つ（`views/day.rs` のセット行の `grab`。カードの `.card-head` と
 *   違って `PRESS_DELAY_CARD` を通らない）ので、`data-drag="lift"` の条件待ちだけで足りる。
 * ★ **スクロールは掴む前に自分で済ませる**（`FIGS` 側は `scroll: false`）。掴んだ後に
 *   `scrollUnion` が走ると、ドラッグ中に容器が動いて `Drag::advance` の基準がずれる。
 * ★ **掴む位置が端の自動スクロールの帯（`reorder::EDGE_BAND` = 上下 72px）に入って
 *   いないこと**を確かめる。入ると指が止まっていてもフレームごとにスクロールし続け、
 *   撮るたびに違う絵になる（`views::drag::edge_scroll_tick`）。3 行ぶんは 150px 前後なので
 *   中央寄せで両方の帯から遠いが、行が増えても静かに壊れないよう条件で押さえる。
 *
 * ★ **ベンチプレスのカードを使う。** 3 本とも段の付かない素のセット行なので
 *   「上・掴んだ行・下」の差が持ち上がりだけになる（ダンベルプレスは 3 本目に段が 2 行
 *   ぶら下がる）。ピン行は clip にも `targets` にも入らないので、そこだけ区切りが
 *   言語非依存の中黒（`views/day.rs` の `pins.join("・")`）でも en の図には写らない。
 */
async function setupReorder(page, { ids }) {
  await gotoTab(page, 'tab-record', 'screen-record');
  await selectDay(page, DAY_TODAY);
  const card = page.locator(`#card-${ids.byName(PINNED.name).id}`);
  await card.waitFor({ state: 'visible' });
  const rows = card.getByTestId('set-row');
  await waitFor(async () => (await rows.count()) === 3, 'セット行が 3 本出る');

  // 掴むのは真ん中。上下に 1 本ずつ残るので「並びの途中を動かしている」が読める
  const lifted = rows.nth(1);
  const targets = [rows.first(), rows.last()];
  await scrollUnion(page, targets, { margin: REORDER_PAD + 4 });

  const grab = await lifted.getByTestId('set-handle').boundingBox();
  if (!grab) throw new Error('掴む番号が画面に無い');
  const x = Math.round(grab.x + grab.width / 2);
  const y = Math.round(grab.y + grab.height / 2);
  const height = await page.evaluate(() => innerHeight);
  // 指が帯に入ると、止まっていてもフレームごとにスクロールし続けて絵が揺れる
  if (y - LIFT_PX < EDGE_BAND_PX || y > height - EDGE_BAND_PX) {
    throw new Error(`掴む位置 y=${y}（持ち上げ後 ${y - LIFT_PX}）が端の自動スクロールの帯に入る`);
  }

  await page.mouse.move(x, y);
  await page.mouse.down();
  // ★ 少しだけ動かす。**隣の箱の中心を越えない量**にすること（越えると入れ替わりが
  //   起き、`teardownReorder` の `mouse.up()` が db に並び順を書いてしまう）。
  //   持ち上がった行が上の行に食い込むのは、この変位がそのまま出たもの
  await page.mouse.move(x, y - LIFT_PX);
  await waitFor(
    async () => (await lifted.getAttribute('data-drag')) === 'lift',
    'セット行が持ち上がる（data-drag="lift"）',
  );
  await settle(page);
  return targets;
}

/** [`setupReorder`] の後始末。**撮影の後**に呼ばれる（`shootFigs`）。 */
async function teardownReorder(page) {
  await page.mouse.up();
  await settle(page);
}

/**
 * 章 12「新機能のお知らせ」。被写体は**画面最上段のお知らせの帯**。
 *
 * ★ **未読の状態を作る必要がある。** 既定の `UI_STATE` は `release_seen` を持たないので
 *   `whatsnew::bootstrap` が起動時に「全部既読」の基準値を書き、バナーが出ない。
 * ★ 書く値は **1 に固定**する。`i18n.rs` の `RELEASES` から 2 番目の id を読む形は
 *   お知らせが増えるたびに図の意味が動くが、1 なら「未読が複数件たまっている」絵の
 *   ままで壊れない（お知らせ番号は単調増加で、二度と振り直さない）。
 * ★ clip はバナーと**そのすぐ下の画面見出し**の union。バナーだけだと細すぎて
 *   「画面の一番上に出る」が読めない。
 * ★ **`page` を汚したまま終わる**（init script を足して `reload()` するので、以後
 *   この context の全ロードで未読が復活する）。だから `FIGS` の**最後**に置くこと。
 */
async function setupWhatsNew(page) {
  await closeAnySheet(page);
  await page.context().addInitScript((ui) => {
    // `seedStorage` と同じ作法。init script は about:blank でも走り、そこは
    // opaque origin なので localStorage が SecurityError を投げる
    if (location.origin === 'null') return;
    try {
      localStorage.setItem('fitness-memo/ui/v1', ui);
    } catch {
      // opaque origin。本物の文書で撮り直される
    }
  }, JSON.stringify({ manual_hint_dismissed: true, release_seen: WHATS_NEW_SEEN }));
  await page.reload();
  await page.getByTestId('screen-record').waitFor({ state: 'visible' });
  const banner = page.getByTestId('whatsnew-banner');
  await banner.waitFor({ state: 'visible' });
  await page.evaluate(() => window.scrollTo(0, 0));
  await settle(page);
  // `.screen-title` は記録タブと推移タブにあり、記録タブでは月見出し（`cal-title`）。
  // 記録タブに戻った直後なので必ず 1 つ
  return [banner, page.locator('.screen-title')];
}

// ── 撮影 ──────────────────────────────────────────────────────────────────────

async function shootReadme(page) {
  const out = [];
  for (const { file, testid, screen, center, settleChart } of SHOTS) {
    await gotoTab(page, testid, screen);
    if (center) {
      await page
        .getByTestId(center)
        .first()
        .evaluate((el) => el.scrollIntoView({ block: 'center', behavior: 'instant' }));
      await settle(page);
    }
    // ★ ここだけ一律待ちを残す。折れ線の落ち着きに条件を書けるフックが無い
    if (settleChart) await page.waitForTimeout(300);
    const path = readmeOut(file);
    await page.screenshot({ path, animations: 'disabled' });
    out.push({ shot: path, repo: join(REPO_ROOT, 'assets', file), label: `assets/${file}` });
    if (!check) console.log(`撮影: assets/${file}`);
  }
  return out;
}

/**
 * `figs` を 1 つずつ撮る。マニュアル / お知らせの両方が使う共通の撮影ループ。
 * `outFn(lang, id)` が撮影先、`repoFn(lang, id)` がリポジトリの手元ファイル、
 * `labelFn(lang, id)` が `--check` に出すラベルを返す。
 */
async function shootFigs(page, cx, figs, outFn, repoFn, labelFn) {
  const out = [];
  for (const fig of figs) {
    const targets = await fig.setup(page, cx);
    if (fig.scroll !== false) {
      // `fig.pad` は数値か辺ごとのオブジェクト。margin は align: 'top' のときだけ
      // 使われる値なので、辺ごとの最大値を取っておけば数値のときと同じ意味になる
      const padMargin =
        typeof fig.pad === 'number'
          ? fig.pad
          : Math.max(fig.pad.top, fig.pad.right, fig.pad.bottom, fig.pad.left);
      await scrollUnion(page, targets, { align: fig.align, margin: padMargin + 4 });
    }
    if (cx.lang === 'en') await assertEnglish(targets, fig.id);
    const clip = await clipOf(page, targets, fig.pad, cx.viewport);
    await assertNoStickyOverlap(page, clip, fig.id);
    const path = outFn(cx.lang, fig.id);
    await page.screenshot({
      path, // 拡張子 .webp から type を推論する
      clip,
      quality: WEBP_QUALITY,
      // ★ `.sheet` の 0.22s の translate と backdrop のフェードが途中で写るのを止める
      animations: 'disabled',
    });
    // ★ **撮った後に呼ぶ。** `reorder` は押しっぱなしの状態そのものが被写体なので、
    //   setup の中で `mouse.up()` できない
    await fig.teardown?.(page);
    const label = labelFn(cx.lang, fig.id);
    out.push({ shot: path, repo: repoFn(cx.lang, fig.id), label });
    if (!check) console.log(`撮影: ${label}（${clip.width}×${clip.height}）`);
  }
  return out;
}

// ── 実行 ──────────────────────────────────────────────────────────────────────

/**
 * ★ **子プロセスの終了で fail-fast にする。** `static-server.mjs` は EADDRINUSE で
 *   即死するが、ここが子の終了を見ずに `fetch` だけ回すと、**先に居た別のサーバ**
 *   （他 worktree の pre-commit 等）から 200 をもらって**別の dist を撮ってしまう**
 *   （一致 / 不一致がどちらも起こりうる、静かな壊れ方）。子が先に死んだら reject する。
 */
async function waitForServer(url, child, timeoutMs = 10_000) {
  let exited = null;
  const onExit = (code) => {
    exited = code;
  };
  child.once('exit', onExit);
  try {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      if (exited !== null) {
        throw new Error(`static-server がポート待受け前に終了した（exit ${exited}）`);
      }
      try {
        const res = await fetch(url);
        if (res.ok) return;
      } catch {
        // まだ listen していない
      }
      if (Date.now() > deadline) throw new Error(`static-server が ${url} で応答しない`);
      await new Promise((r) => setTimeout(r, 150));
    }
  } finally {
    child.off('exit', onExit);
  }
}

const server = spawn(process.execPath, [join(REPO_ROOT, 'scripts/static-server.mjs')], {
  cwd: REPO_ROOT,
  env: {
    ...process.env,
    PORT: String(PORT),
    E2E_BASE: BASE_PATH,
    DIST_DIR: process.env.DIST_DIR || 'dist',
  },
  stdio: 'inherit',
});
// 例外で落ちてもサーバを残さない（孤児プロセスが次のビルドのポートを塞ぐ）
const stopServer = () => server.kill();
process.on('exit', stopServer);
process.on('SIGINT', () => process.exit(130));

/**
 * コンテキストを 1 つ作る。**全 context で共通に固定するもの**をここに集める
 * （1 つでも忘れると、その言語の図だけが違う条件で撮られる）。
 */
async function newContext(browser, { locale, deviceScaleFactor, db }) {
  const context = await browser.newContext({
    ...devices['iPhone 15 Pro'],
    ...(deviceScaleFactor === undefined ? {} : { deviceScaleFactor }),
    // ★ locale を固定する。既定の en-US だとアプリが英語 UI + 英語プリセットで起動し、
    //   SEED が日本語の種目名で引いているので**撮影自体が落ちる**
    locale,
    // ★ 現状は locale だけを固定していて TZ はマシン依存だった。`at` と経過表示が動く
    timezoneId: 'Asia/Tokyo',
    // ★ 既定に頼らない。dark で撮れる事故を塞ぐ
    //   （adr/ux/declare-color-scheme-for-ua-widgets.md が「shots.mjs はライトで撮る」）
    colorScheme: 'light',
  });
  // ★ `goto` より前。context 単位に効き、init script として登録される
  await context.clock.setFixedTime(new Date(SHOT_NOW));
  await context.addInitScript(fakeStandalone);
  await context.addInitScript(seedStorage, { ui: UI_STATE, db: db ?? null });
  const page = await context.newPage();
  await page.emulateMedia({ colorScheme: 'light' });
  return { context, page };
}

let browser;
let failed = false;
try {
  await waitForServer(BASE, server);
  browser = await chromium.launch();

  // ── ctx A: シード投入 + README ──────────────────────────────────────────────
  // deviceScaleFactor は devices の値（3）のまま。README は GitHub が任意サイズで
  // 描くので、マニュアルの図（dsf 2）とは事情が違う
  const { page: pageA } = await newContext(browser, { locale: 'ja-JP' });
  await pageA.goto(BASE);
  // プリセット投入 (App の Effect) が走った後でないと exercises が空
  await pageA.getByTestId('screen-record').waitFor({ state: 'visible' });
  await assertStandalone(pageA, 'ctx A');

  // 400ms debounce の保存を先に確定させてから読み書きする
  await pageA.evaluate(() => {
    Object.defineProperty(document, 'hidden', { value: true, configurable: true });
    document.dispatchEvent(new Event('visibilitychange', { bubbles: true }));
  });

  const seedJson = await pageA.evaluate(
    ({ seed, weights, routines, pinned, labels }) => {
      const KEY = 'fitness-memo/v3';
      const db = JSON.parse(localStorage.getItem(KEY));
      // Local::now().date_naive() と揃えるため UTC ではなくローカル日付で組み立てる
      // （時計は setFixedTime で、TZ は timezoneId で固定してある）
      const dateKey = (daysAgo) => {
        const d = new Date();
        d.setDate(d.getDate() - daysAgo);
        const p = (n) => String(n).padStart(2, '0');
        return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
      };
      for (const { daysAgo, name, sets, times } of seed) {
        const ex = db.exercises.find((e) => e.name === name);
        if (!ex) throw new Error(`プリセットに無い種目: ${name}`);
        const key = dateKey(daysAgo);
        const session = db.sessions[key] ?? { logs: [], body_weight: null, note: '' };
        session.logs.push({
          exercise_id: ex.id,
          sets: sets.map(([weight, reps, drops], i) => ({
            weight,
            reps,
            // ★ **段が無いセットは `drops` キーごと出さない。** `SetEntry::drops` は
            //   `skip_serializing_if = "Vec::is_empty"`（model.rs:444）なので、空配列を
            //   書くと `core::migrate` は通るが保存 JSON が実アプリと食い違う
            ...(drops ? { drops: drops.map(([w, r]) => ({ weight: w, reps: r })) } : {}),
            // ★ `SetEntry::at` も同じ理由でキーごと出さない。`times` が無い（過去日の）
            //   セットには付けない。TZ はブラウザ側の `timezoneId`（Asia/Tokyo）で固定して
            //   あるので、"HH:MM" をその日のローカル時刻として解釈すれば JST になる
            ...(times?.[i] ? { at: new Date(`${key}T${times[i]}:00`).getTime() } : {}),
          })),
          // at は当日ぶんだけ埋める（過去日バックフィルは null。ExerciseLog.at の意味）
          at: daysAgo === 0 ? Date.now() : null,
          // ★ **付かない日は `label` キーごと出さない。** `ExerciseLog::label` は
          //   `skip_serializing_if = "Option::is_none"`（model.rs:522）なので、
          //   `null` を書くと読めはするが保存 JSON が実アプリと食い違う（`drops` と同じ話）
          ...(name === labels.name && labels.on[daysAgo] !== undefined
            ? { label: labels.defs[labels.on[daysAgo]].id }
            : {}),
        });
        db.sessions[key] = session;
      }
      // トレーニングしていない日にも体重は入る（Session::is_empty はそれを空扱いしない）
      for (const { daysAgo, kg } of weights) {
        const key = dateKey(daysAgo);
        const session = db.sessions[key] ?? { logs: [], body_weight: null, note: '' };
        session.body_weight = kg;
        db.sessions[key] = session;
      }
      const pex = db.exercises.find((e) => e.name === pinned.name);
      if (!pex) throw new Error(`プリセットに無い種目: ${pinned.name}`);
      pex.pins = pinned.pins;
      pex.interval_sec = pinned.interval_sec;
      const lex = db.exercises.find((e) => e.name === labels.name);
      if (!lex) throw new Error(`プリセットに無い種目: ${labels.name}`);
      // ★ **`name_en` は JSON に入れない。** `Label` に無いフィールドなので、
      //   入れても serde が黙って捨てるだけ。en への差し替えは Node 側の
      //   `englishNames` が行う
      lex.labels = labels.defs.map(({ id, name, color }) => ({ id, name, color }));
      db.routines = routines.map(({ id, name, names }) => ({
        id,
        name,
        exercises: names.map((n) => {
          const ex = db.exercises.find((e) => e.name === n);
          if (!ex) throw new Error(`プリセットに無い種目: ${n}`);
          return ex.id;
        }),
      }));
      localStorage.setItem(KEY, JSON.stringify(db));
      // ★ Node 側へ返す。ctx B / C はこれを init script で流し込むので、
      //   boot → 注入 → reload の 2 ロードが 1 ロードで済む
      return localStorage.getItem(KEY);
    },
    { seed: SEED, weights: BODY_WEIGHTS, routines: ROUTINES, pinned: PINNED, labels: LABELS },
  );

  await pageA.reload();
  await pageA.getByTestId('screen-record').waitFor({ state: 'visible' });

  const ids = seedIndex(seedJson);
  const viewport = pageA.viewportSize();

  // ── ctx B / C: マニュアル ja / en ──────────────────────────────────────────
  //
  // ★ dsf 2 は README（devices 既定の 3）からの意図した逸脱。マニュアルの図は
  //   `.man-fig { max-width: 365px }` に収まり撮影幅も CSS 361px 前後なので、
  //   dsf 2 で既に 2 倍密度。dsf 3 は 2.25 倍のバイト数を払って画面上で区別が付かない。
  const manualCtx = [];
  if (wantManual) {
    for (const lang of LANGS) {
      const { page } = await newContext(browser, {
        locale: lang === 'ja' ? 'ja-JP' : 'en-US',
        deviceScaleFactor: 2,
        db: lang === 'en' ? englishNames(seedJson) : seedJson,
      });
      await page.goto(BASE);
      await page.getByTestId('screen-record').waitFor({ state: 'visible' });
      await assertStandalone(page, `ctx ${lang}`);
      manualCtx.push({ page, lang, ids, viewport });
    }
    // 言語の出し分けが効いていること。ここが偽なら figure ごとの assert 以前の問題
    const en = manualCtx.find((c) => c.lang === 'en');
    const first = await en.page.getByTestId('card-name').first().textContent();
    if (first?.trim() !== 'Bench Press') {
      throw new Error(`ctx en の表示が英語になっていない: ${first}`);
    }
  }

  // ── ctx D / E: お知らせ ja / en ──────────────────────────────────────────
  //
  // ★ マニュアルの `FIGS`（ctx B/C）とは別のコンテキストにする。`FIGS` は順序依存
  //   （`copy-last` / `whats-new` が db や storage を書き換える）ので、混ぜると
  //   `--only=whatsnew:<id>` の単発と全枚数の絵が食い違いうる。設定は ctx B/C と同じ
  //   （dsf 2・db は同じシード・UI_STATE も同じ）。`WN_FIGS` が空ならここも作らない。
  const whatsnewCtx = [];
  if (wnFigs.length > 0) {
    for (const lang of LANGS) {
      const { page } = await newContext(browser, {
        locale: lang === 'ja' ? 'ja-JP' : 'en-US',
        deviceScaleFactor: 2,
        db: lang === 'en' ? englishNames(seedJson) : seedJson,
      });
      await page.goto(BASE);
      await page.getByTestId('screen-record').waitFor({ state: 'visible' });
      await assertStandalone(page, `ctx whatsnew-${lang}`);
      whatsnewCtx.push({ page, lang, ids, viewport });
    }
  }

  // ── フェーズ 2 ────────────────────────────────────────────────────────────
  //
  // マニュアルの ja / en は完全に独立（別 storage・サーバはステートレス）なので並列に撮る。
  // 壁時計は最長の枝で決まる。
  //
  // ★ **README だけは並列に混ぜない。** 3 コンテキストを同時に走らせると
  //   `assets/1-record.png` が 2 種類のバイト列のあいだで揺れる（実測: マシンに負荷が
  //   かかっているときほど出やすく、単独で撮ると 3 回とも一致、並列だと 3 回中 2 回ずれた）。
  //   原因は README の 3 枚だけがフレームのタイミングに依存していること —
  //   `scrollIntoView` は端数のスクロール位置を作り、グラフの落ち着きは
  //   `waitForTimeout(300)` の一律待ちで見ている。他の 2 コンテキストが CPU を奪うと
  //   どちらも足りなくなる。マニュアルの図は `scrollUnion` が整数へ丸め、待ちは全部
  //   条件待ちなので同じ揺れ方をしない（実測 7 run で不一致ゼロ）。
  //
  // ★ **pre-commit はここを 1 秒も払わない。** `--only=manual` では `wantReadme` が
  //   偽なので、この直列化が効くのは全枚数撮影と `--check` のときだけ。
  //   決定性は `.githooks/pre-push` が呼ぶ `--check` が hard gate なので、速さより優先する。
  const readmeShot = wantReadme ? await shootReadme(pageA) : [];
  const manualLabel = (lang, id) => `public/manual/${lang}/${id}.webp`;
  const whatsnewLabel = (lang, id) => `public/whatsnew/${lang}/${id}.webp`;
  const shot = [
    readmeShot,
    ...(await Promise.all(
      manualCtx.map((cx) => shootFigs(cx.page, cx, figs, manualOut, manualRepo, manualLabel)),
    )),
    ...(await Promise.all(
      whatsnewCtx.map((cx) => shootFigs(cx.page, cx, wnFigs, whatsnewOut, whatsnewRepo, whatsnewLabel)),
    )),
  ].flat();

  // ── --check: バイト比較 ────────────────────────────────────────────────────
  if (check) {
    const diffs = [];
    for (const { shot: a, repo: b, label } of shot) {
      const [got, want] = await Promise.all([
        readFile(a).catch(() => null),
        readFile(b).catch(() => null),
      ]);
      if (!got) diffs.push(`${label}: 撮れていない`);
      else if (!want) diffs.push(`${label}: 手元に無い（コミットされていない）`);
      else if (!got.equals(want)) {
        diffs.push(`${label}: 内容が違う（撮影 ${got.length}B / 手元 ${want.length}B）`);
      }
    }
    // 図を消したのにファイルが残っている場合も差分として扱う（全枚数を撮ったときだけ）。
    // ★ ドットファイル（`.DS_Store` 等）は skip する — 1 個で pre-push の `--check` が止まる
    if (wantManual && figFilter === null) {
      for (const lang of LANGS) {
        const dir = join(REPO_ROOT, 'public', 'manual', lang);
        for (const f of await readdir(dir).catch(() => [])) {
          if (f.startsWith('.')) continue;
          if (!FIGS.some((fig) => `${fig.id}.webp` === f)) {
            diffs.push(`public/manual/${lang}/${f}: 図の一覧に無い（孤児）`);
          }
        }
      }
    }
    if (wantWhatsnew && figFilter === null) {
      for (const lang of LANGS) {
        const dir = join(REPO_ROOT, 'public', 'whatsnew', lang);
        for (const f of await readdir(dir).catch(() => [])) {
          if (f.startsWith('.')) continue;
          if (!WN_FIGS.some((fig) => `${fig.id}.webp` === f)) {
            diffs.push(`public/whatsnew/${lang}/${f}: 図の一覧に無い（孤児）`);
          }
        }
      }
    }
    if (diffs.length > 0) {
      console.error('スクリーンショットが実装とずれています:');
      for (const d of diffs) console.error(`  ${d}`);
      console.error('`node scripts/shots.mjs` で撮り直してコミットしてください');
      failed = true;
    } else {
      console.log(`--check: ${shot.length} 枚とも一致`);
    }
  }
} finally {
  await browser?.close();
  stopServer();
  if (check) await rm(outRoot, { recursive: true, force: true });
}

if (failed) process.exit(1);

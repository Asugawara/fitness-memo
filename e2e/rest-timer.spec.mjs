import { test, expect } from '@playwright/test';

// 休憩タイマー（adr/ux/rest-timer-in-the-card-head.md）の E2E。
//
// ここでしか見られないのは、時計（`page.clock`）を WASM の `Date` まで効かせたうえで
// 「起点の選び方・カードへの出し分け・1 秒ごとの描き直し・復帰時の即時更新」が
// 実際の DOM に出ること。数値の境界（599 / 600、負）と整形は `src/core.rs` の
// ユニットテストが持つ。

const STORAGE_KEY = 'fitness-memo/v3';
const WEEKDAY_JA = ['日', '月', '火', '水', '木', '金', '土'];
// 固定の起点。**今日の** 18:00（Node とブラウザの TZ は playwright.config.mjs が揃える）。
// ★ 日付を決め打ちしない。`daysAgo` / `openCalendarOn` / 日付キーは Node の `new Date()` から
//   取るので、ブラウザの「今日」もそれと同じ日にしないと、その日以外は暦がずれて落ちる
//   （2026-11-30 決め打ちだった版は 12/01 から試験 9 が落ちた）
const T0 = (() => {
  const d = new Date();
  return new Date(d.getFullYear(), d.getMonth(), d.getDate(), 18, 0, 0);
})();

// ── ヘルパ（共有モジュールは持たない。各スペックに複製する） ──────────────────

async function openApp(page) {
  // ★ `goto` の前に時計を入れる。WASM 側の `Local::now()` も同じ `Date` を見る
  await page.clock.install({ time: T0 });
  await page.goto('./');
  await expect(page.getByTestId('screen-record')).toBeVisible();
}

function exactText(s) {
  return new RegExp(`^${s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`);
}

function dateKey(d) {
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${d.getFullYear()}-${m}-${day}`;
}

function fmtDate(d) {
  return `${d.getMonth() + 1}/${d.getDate()} (${WEEKDAY_JA[d.getDay()]})`;
}

function fmtMonth(d) {
  return `${d.getFullYear()}年${d.getMonth() + 1}月`;
}

function daysAgo(n) {
  const d = new Date();
  d.setDate(d.getDate() - n);
  return d;
}

/** フォーカスを外す。入力欄に残ると `.app` に `kb-open` が付き、次の操作が詰まる。 */
async function blurActive(page) {
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
}

/** hidden への visibilitychange で pending の debounce 保存を即時 flush する。 */
async function flushToStorage(page) {
  await page.evaluate(() => {
    Object.defineProperty(document, 'hidden', { value: true, configurable: true });
    document.dispatchEvent(new Event('visibilitychange', { bubbles: true }));
  });
}

async function readDb(page) {
  const raw = await page.evaluate((key) => localStorage.getItem(key), STORAGE_KEY);
  expect(raw, 'localStorage に Db が保存されていること').not.toBeNull();
  return JSON.parse(raw);
}

async function openCalendarOn(page, date) {
  const now = new Date();
  const delta =
    (date.getFullYear() - now.getFullYear()) * 12 + (date.getMonth() - now.getMonth());
  const button = delta < 0 ? 'cal-prev' : 'cal-next';
  for (let i = 0; i < Math.abs(delta); i++) {
    await page.getByTestId(button).click();
  }
  await expect(page.getByTestId('cal-title')).toHaveText(fmtMonth(date));
}

async function openDay(page, date) {
  await openCalendarOn(page, date);
  await page
    .locator(`[data-testid="cal-day"][data-date="${dateKey(date)}"]`)
    .click();
  await expect(page.getByTestId('today-date')).toHaveText(fmtDate(date));
}

/** 種目の追加シート。部位は同時に 1 つしか開かないので、`aria-expanded` を見て開く。 */
async function pickFromAddSheet(page, name) {
  const sheet = page.getByTestId('add-sheet');
  const groups = sheet.getByTestId('pick-group');
  const n = await groups.count();
  expect(n, 'シートに部位が 1 つも出ていない').toBeGreaterThan(0);
  for (let i = 0; i < n; i++) {
    const group = groups.nth(i);
    const toggle = group.getByTestId('pick-group-toggle');
    if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
    await expect(group.getByTestId('pick-exercise').first()).toBeVisible();
    const pick = group.getByTestId('pick-exercise').filter({ hasText: exactText(name) });
    if (await pick.count()) return pick.click();
  }
  throw new Error(`「種目を追加」シートに ${name} が無い`);
}

async function addExercise(page, name) {
  await blurActive(page);
  await page.getByTestId('add-exercise').click();
  await pickFromAddSheet(page, name);
  return cardOf(page, name);
}

function cardOf(page, name) {
  return page
    .getByTestId('exercise-card')
    .filter({ has: page.getByTestId('card-name').filter({ hasText: exactText(name) }) });
}

/** 投入済みプリセットの Db に daysAgo 日前のセッションを足してから reload する。 */
async function seedPastLogs(page, entries) {
  await flushToStorage(page);
  await page.evaluate((entries) => {
    const KEY = 'fitness-memo/v3';
    const db = JSON.parse(localStorage.getItem(KEY));
    const dateKeyOf = (n) => {
      const d = new Date();
      d.setDate(d.getDate() - n);
      const m = String(d.getMonth() + 1).padStart(2, '0');
      const day = String(d.getDate()).padStart(2, '0');
      return `${d.getFullYear()}-${m}-${day}`;
    };
    for (const { daysAgo, exerciseName, sets } of entries) {
      const key = dateKeyOf(daysAgo);
      const session = db.sessions[key] ?? { logs: [], body_weight: null, note: '' };
      const ex = db.exercises.find((e) => e.name === exerciseName);
      if (!ex) throw new Error(`preset exercise not found: ${exerciseName}`);
      session.logs.push({ exercise_id: ex.id, sets, at: null });
      db.sessions[key] = session;
    }
    localStorage.setItem(KEY, JSON.stringify(db));
  }, entries);
  await page.reload();
  await expect(page.getByTestId('screen-record')).toBeVisible();
}

/** 休憩タイマーは画面に 1 個だけ。カードの中のものは `cardOf(...).getByTestId('rest-timer')`。 */
const restTimers = (page) => page.getByTestId('rest-timer');

// ── 1〜3. 起点・打ち直し・次の行 ────────────────────────────────────────────

test('1〜3. 回数を打つと 0:00 から進み、打ち直しでは戻らず、次の行の回数で 0:00 に戻る', async ({
  page,
}) => {
  await openApp(page);
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-weight').first().fill('60');
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);

  // 1. 打った直後は 0:00、83 秒後は 1:23
  await expect(restTimers(page)).toHaveText(/^休憩\s*0:00$/);
  await page.clock.fastForward(83_000);
  await expect(restTimers(page)).toHaveText(/^休憩\s*1:23$/);

  // 2. 同じ行の重量・回数を打ち直しても 1:23 のまま
  await card.getByTestId('set-weight').first().fill('62.5');
  await card.getByTestId('set-reps').first().fill('8');
  await blurActive(page);
  await expect(restTimers(page)).toHaveText(/^休憩\s*1:23$/);

  // 3. 次の行（+ セット）の回数を打つと 0:00 から数え直す
  await page.getByTestId('add-set').first().click();
  await card.getByTestId('set-reps').nth(1).fill('10');
  await blurActive(page);
  await expect(restTimers(page)).toHaveText(/^休憩\s*0:00$/);
});

// ── 4. 別の種目へ移る ──────────────────────────────────────────────────────

test('4. 別の種目で回数を打つとタイマーがそのカードへ移り、画面には 1 個だけ出る', async ({
  page,
}) => {
  await openApp(page);
  const bench = await addExercise(page, 'ベンチプレス');
  await bench.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(bench.getByTestId('rest-timer')).toHaveCount(1);

  const squat = await addExercise(page, 'スクワット');
  await squat.getByTestId('set-reps').first().fill('5');
  await blurActive(page);

  await expect(restTimers(page)).toHaveCount(1);
  await expect(squat.getByTestId('rest-timer')).toHaveCount(1);
  await expect(bench.getByTestId('rest-timer')).toHaveCount(0);
});

// ── 5. インターバル到達 ─────────────────────────────────────────────────────

test('5. インターバル 90 秒で到達すると data-ready=true と ✓、未設定の種目は false のまま', async ({
  page,
}) => {
  await openApp(page);
  const bench = await addExercise(page, 'ベンチプレス');
  await bench.getByTestId('note-toggle').click();
  await expect(bench.getByTestId('interval-box')).toBeVisible();
  await bench.getByTestId('interval-value').fill('90');
  await blurActive(page);
  await bench.getByTestId('set-reps').first().fill('10');
  await blurActive(page);

  await page.clock.fastForward(89_000);
  await expect(restTimers(page)).toHaveAttribute('data-ready', 'false');
  await page.clock.fastForward(1_000);
  await expect(restTimers(page)).toHaveAttribute('data-ready', 'true');
  await expect(restTimers(page)).toContainText('✓');

  // インターバル未設定の種目（スクワット）は、何秒経っても false
  const squat = await addExercise(page, 'スクワット');
  await squat.getByTestId('set-reps').first().fill('5');
  await blurActive(page);
  await page.clock.fastForward(120_000);
  await expect(restTimers(page)).toHaveAttribute('data-ready', 'false');
  await expect(restTimers(page)).not.toContainText('✓');
});

// ── 6. 10 分で消える ───────────────────────────────────────────────────────

test('6. 9:59 の 1 秒後に消える（0 個）', async ({ page }) => {
  await openApp(page);
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);

  await page.clock.fastForward(599_000);
  await expect(restTimers(page)).toHaveText(/^休憩\s*9:59$/);
  await page.clock.fastForward(1_000);
  await expect(restTimers(page)).toHaveCount(0);
});

// ── 7. 復帰時は次の tick を待たずに進む ───────────────────────────────────

test('7. visibilitychange で、tick を待たずに表示が進む', async ({ page }) => {
  await openApp(page);
  const card = await addExercise(page, 'ベンチプレス');
  // 先に時計を止めてから打つ（実時間で流れると 0:00 の確認が race する）。
  // 止める時刻はページ内の今の時刻から取る（pauseAt は未来にしか飛べない）
  const t = await page.evaluate(() => Date.now());
  await page.clock.pauseAt(t + 1_000);
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restTimers(page)).toHaveText(/^休憩\s*0:00$/);

  await page.clock.setSystemTime(t + 61_000);
  // 時計だけ進めた直後はまだ古い表示のまま（tick が来ない）
  await expect(restTimers(page)).toHaveText(/^休憩\s*0:00$/);

  // 復帰相当のイベントで即座に進む（60〜61 秒の経過）
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange', { bubbles: true })));
  await expect(restTimers(page)).toHaveText(/^休憩\s*1:0[01]$/);
});

// ── 8. 時刻を持たない行（前回コピー）では出ない ────────────────────────────

test('8. 前回コピーだけの行（時刻を持たない）ではタイマーが出ない', async ({ page }) => {
  await openApp(page);
  await seedPastLogs(page, [
    { daysAgo: 1, exerciseName: 'ベンチプレス', sets: [{ weight: 60, reps: 10 }] },
  ]);
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('copy-last').click();
  await expect(card.getByTestId('set-row')).toHaveCount(1);
  await blurActive(page);

  await expect(restTimers(page)).toHaveCount(0);
});

// ── 9. 過去日を開いても出ない ──────────────────────────────────────────────

test('9. 過去日を開いても、そのカードには出ない', async ({ page }) => {
  await openApp(page);
  const today = await addExercise(page, 'ベンチプレス');
  await today.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restTimers(page)).toHaveCount(1);

  await openDay(page, daysAgo(1));
  const past = await addExercise(page, 'ベンチプレス');
  await past.getByTestId('set-weight').first().fill('50');
  await past.getByTestId('set-reps').first().fill('10');
  await blurActive(page);

  await expect(past.getByTestId('rest-timer')).toHaveCount(0);
  await expect(restTimers(page)).toHaveCount(0);
});

// ── 10. 見出しの高さは変わらない ───────────────────────────────────────────

test('10. タイマーの有無で見出しの高さが変わらず、.card-head の button は 0 件のまま', async ({
  page,
}) => {
  await openApp(page);
  const card = await addExercise(page, 'ベンチプレス');
  const head = card.locator('.card-head');
  const before = (await head.boundingBox()).height;

  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restTimers(page)).toHaveCount(1);
  expect((await head.boundingBox()).height).toBe(before);

  await page.clock.fastForward(600_000);
  await expect(restTimers(page)).toHaveCount(0);
  expect((await head.boundingBox()).height).toBe(before);

  await expect(card.locator('.card-head button')).toHaveCount(0);
});

// ── 11. キーボード表示中は隠れる ───────────────────────────────────────────

test('11. 入力欄にフォーカスして kb-open が付いている間は隠れ、外すと戻る', async ({
  page,
}) => {
  await openApp(page);
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  // fill 直後はまだ回数欄にフォーカスがある
  await expect(page.locator('.app')).toHaveClass(/kb-open/);
  await expect(restTimers(page)).toBeHidden();

  await blurActive(page);
  await expect(page.locator('.app')).not.toHaveClass(/kb-open/);
  await expect(restTimers(page)).toBeVisible();
});

// ── 12〜19. 画面の下の帯（adr/ux/rest-timer-position-setting.md）────────────

/** 設定 › 休憩タイマーで 2 択のどちらかを押し、記録タブへ戻る。 */
async function setRestPos(page, pos) {
  await page.getByTestId('tab-settings').click();
  await page.getByTestId('settings-row-rest-pos').click();
  await page.locator(`[data-testid="rest-pos-btn"][data-pos="${pos}"]`).click();
  await page.getByTestId('settings-back').click();
  await page.getByTestId('tab-record').click();
  await expect(page.getByTestId('screen-record')).toBeVisible();
}

const restStrip = (page) => page.getByTestId('rest-strip');

/** 要素が今の画面（ビューポート）の中に全部見えているか。 */
async function expectInViewport(page, locator) {
  const box = await locator.boundingBox();
  const vh = await page.evaluate(() => window.innerHeight);
  expect(box, '要素の箱が取れる').not.toBeNull();
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(vh);
}

// ── 12. 「画面の下」にすると帯が出て、見出しからは消える ─────────────────────

test('12. 設定で「画面の下」にして回数を打つと、タブバーの上に種目名と休憩が出て、見出しには出ない', async ({
  page,
}) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);

  await expect(restStrip(page)).toHaveCount(1);
  await expect(restStrip(page).getByTestId('rest-timer-exercise')).toHaveText('ベンチプレス');
  await expect(restStrip(page)).toContainText(/休憩\s*0:00/);
  await expect(card.getByTestId('rest-timer')).toHaveCount(0);
});

// ── 13. リロードしても「画面の下」のまま ─────────────────────────────────────

test('13. リロードしても「画面の下」のまま（ui_state の rest_pos が "bottom"）', async ({ page }) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const raw = await page.evaluate(() => localStorage.getItem('fitness-memo/ui/v1'));
  expect(JSON.parse(raw).rest_pos).toBe('bottom');

  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restStrip(page)).toHaveCount(1);

  await page.reload();
  await expect(page.getByTestId('screen-record')).toBeVisible();
  await expect(restStrip(page)).toHaveCount(1);
});

// ── 14. 起点のカードを画面の外へ出しても、帯は画面の中に見えている ─────────────

test('14. 起点のカードを画面の外へスクロールしても、帯は画面の中に見えている', async ({
  page,
}) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const bench = await addExercise(page, 'ベンチプレス');
  await bench.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  // 起点は動かさずに、下に別の種目を足してベンチを画面の外へ押し出す。
  // 画面の高さは端末で違う（Pixel 7 は 839px）ので、外に出るまで最大 6 種目まで足す
  const extras = ['スクワット', 'デッドリフト', 'ダンベルプレス', 'レッグプレス', 'ショルダープレス', 'サイドレイズ'];
  const vh = await page.evaluate(() => window.innerHeight);
  const outside = async () => {
    await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
    const box = await bench.boundingBox();
    return box.y + box.height <= 0 || box.y >= vh;
  };
  let pushed = await outside();
  for (const name of extras) {
    if (pushed) break;
    await addExercise(page, name);
    pushed = await outside();
  }
  expect(pushed, '6 種目足してもベンチが画面の外に出ない').toBe(true);
  await expect(restStrip(page)).toBeVisible();
  await expectInViewport(page, restStrip(page));
});

// ── 15. 推移タブ・設定タブへ移っても帯が見える ───────────────────────────────

test('15. 推移タブ・設定タブへ移っても帯が見える', async ({ page }) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restStrip(page)).toBeVisible();

  await page.getByTestId('tab-progress').click();
  await expect(page.getByTestId('screen-progress')).toBeVisible();
  await expect(restStrip(page)).toBeVisible();

  await page.getByTestId('tab-settings').click();
  await expect(page.getByTestId('screen-settings')).toBeVisible();
  await expect(restStrip(page)).toBeVisible();
});

// ── 16. 過去日を開いても帯が出る（種目名が出るので何の休憩かは分かる） ────────────

test('16. 過去日を開いても帯が出る', async ({ page }) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const today = await addExercise(page, 'ベンチプレス');
  await today.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restStrip(page)).toHaveCount(1);

  await openDay(page, daysAgo(1));
  await expect(restStrip(page)).toHaveCount(1);
  await expect(restStrip(page).getByTestId('rest-timer-exercise')).toHaveText('ベンチプレス');
});

// ── 17. キーボード表示中（kb-open）は帯が隠れ、外すと戻る ────────────────────

test('17. 入力欄にフォーカスして kb-open が付くと帯は見えず、外すと戻る', async ({ page }) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  await expect(page.locator('.app')).toHaveClass(/kb-open/);
  await expect(restStrip(page)).toBeHidden();

  await blurActive(page);
  await expect(page.locator('.app')).not.toHaveClass(/kb-open/);
  await expect(restStrip(page)).toBeVisible();
});

// ── 18. 重ならない・末尾が隠れない ──────────────────────────────────────────

test('18. 帯の下端がタブバーの上端と一致し、「種目を追加」は帯の上にあり、末尾のカードは帯に隠れない', async ({
  page,
}) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const bench = await addExercise(page, 'ベンチプレス');
  await bench.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await addExercise(page, 'スクワット');
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));

  const strip = await restStrip(page).boundingBox();
  const tabs = await page.getByTestId('bottom-tabs').boundingBox();
  // `.bottom-tabs` は border-top 1px ぶん高い（56 + 1）。帯の下端の 1px はその線と重なり、
  // タブバーが上に描かれる。ボタン（.tab-btn）には被らない
  const btn = await page.locator('.tab-btn').first().boundingBox();
  expect(strip.y + strip.height).toBeGreaterThanOrEqual(tabs.y - 0.5);
  expect(strip.y + strip.height).toBeLessThanOrEqual(btn.y + 0.5);

  const addWrap = await page.locator('.add-wrap').boundingBox();
  expect(addWrap.y + addWrap.height).toBeLessThanOrEqual(strip.y + 0.5);

  // 末尾のカード（最後に足したスクワット）の下端は、帯の上端より上
  const last = await cardOf(page, 'スクワット').boundingBox();
  expect(last.y + last.height).toBeLessThanOrEqual(strip.y + 0.5);
});

// ── 19. 10 分で帯が消え、「種目を追加」が元の位置（タブバーの上 8px）へ戻る ────

test('19. 600 秒進めると帯が消え、.add-wrap の bottom が帯の分（32px）だけ下がって元に戻る', async ({
  page,
}) => {
  await openApp(page);
  await setRestPos(page, 'bottom');
  const card = await addExercise(page, 'ベンチプレス');
  await card.getByTestId('set-reps').first().fill('10');
  await blurActive(page);
  await expect(restStrip(page)).toHaveCount(1);

  // `.add-wrap` の bottom は `calc(var(--tabbar) + env(safe-area-inset-bottom) + var(--rest-strip) + 8px)`。
  // テスト環境の safe-area は 0。帯があるときは 56 + 32 + 8 = 96px、消えたあとは 56 + 8 = 64px
  const addWrapBottom = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('.add-wrap')).bottom);
  // 帯が出ている間は 32px 上がる
  expect(await addWrapBottom()).toBe('96px');

  await page.clock.fastForward(600_000);
  await expect(restStrip(page)).toHaveCount(0);
  // 消えると元の位置（タブバーの上 8px）に戻る
  expect(await addWrapBottom()).toBe('64px');
});

// 推移タブの記録テーブルのページ送り（adr/ux/progress-records-pager-with-rows-per-page.md）。
//
// 見ること:
// - 件数・範囲の表示と 4 つのボタンの端での disabled
// - 1 ページ目へ戻す操作（期間）と戻さない操作（指標）
// - 表示件数を変えたとき、今の先頭行を含むページへ移ること
// - 表示件数が UI 状態に残り、`Db` と他の設定を壊さないこと
// - 知らない保存値（15 / -1 / 9999）で既定の 10 件に倒れること
import { expect, test } from '@playwright/test';

const STORAGE_KEY = 'fitness-memo/v3';
const UI_KEY = 'fitness-memo/ui/v1';

test.beforeEach(async ({ page }) => {
  // ★ baseURL がサブパス（/fitness-memo/）を持つとき先頭 "/" はベースを丸ごと捨てる
  await page.goto('./');
  await expect(page.getByTestId('screen-record')).toBeVisible();
});

// ── ヘルパ ──────────────────────────────────────────────────────────────────

async function flushToStorage(page) {
  await page.evaluate(() => {
    Object.defineProperty(document, 'hidden', { value: true, configurable: true });
    document.dispatchEvent(new Event('visibilitychange', { bubbles: true }));
  });
}

/** 過去のログを localStorage へ直接注入する（progress.spec.mjs の同名ヘルパと同じ形）。 */
async function seedPastLogs(page, entries) {
  await flushToStorage(page);
  await page.evaluate(
    ({ entries, key }) => {
      const db = JSON.parse(localStorage.getItem(key));
      const dateKey = (n) => {
        const d = new Date();
        d.setDate(d.getDate() - n);
        const m = String(d.getMonth() + 1).padStart(2, '0');
        const day = String(d.getDate()).padStart(2, '0');
        return `${d.getFullYear()}-${m}-${day}`;
      };
      for (const { daysAgo, exerciseName, sets, label } of entries) {
        const k = dateKey(daysAgo);
        const ex = db.exercises.find((e) => e.name === exerciseName);
        if (!ex) throw new Error(`preset exercise not found: ${exerciseName}`);
        const session = db.sessions[k] ?? { logs: [], body_weight: null, note: '' };
        const log = { exercise_id: ex.id, sets, at: null };
        // ラベルは名前で引いて ID に直す（progress-label.spec.mjs と同じ形）
        if (label !== undefined) {
          const l = (ex.labels ?? []).find((x) => x.name === label);
          if (!l) throw new Error(`label not found on ${exerciseName}: ${label}`);
          log.label = l.id;
        }
        session.logs.push(log);
        db.sessions[k] = session;
      }
      localStorage.setItem(key, JSON.stringify(db));
    },
    { entries, key: STORAGE_KEY },
  );
  await page.reload();
  await expect(page.getByTestId('screen-record')).toBeVisible();
}

/** ベンチプレスを 23 件（0〜22 日前、重量 100 - 日数）。新しい行ほど重い。 */
async function seedBench23(page) {
  const entries = [];
  for (let d = 0; d <= 22; d++) {
    entries.push({ daysAgo: d, exerciseName: 'ベンチプレス', sets: [{ weight: 100 - d, reps: 5 }] });
  }
  await seedPastLogs(page, entries);
}

async function openProgress(page) {
  await page.getByTestId('tab-progress').click();
  await expect(page.getByTestId('screen-progress')).toBeVisible();
  await expect(page.getByTestId('records')).toBeVisible();
}

const range = (page) => page.getByTestId('records-range');
async function expectPage(page, text, rows) {
  await expect(range(page)).toHaveText(text);
  await expect(page.getByTestId('record-row')).toHaveCount(rows);
}

// ── 件数と端の disabled ───────────────────────────────────────────────────────

test('23 件は 10 件ずつ 3 ページで、端のボタンが disabled になる', async ({ page }) => {
  await seedBench23(page);
  await openProgress(page);
  const btn = (id) => page.getByTestId(id);

  await expectPage(page, /^1 – 10 \/ 全 23 件$/, 10);
  await expect(btn('records-first')).toBeDisabled();
  await expect(btn('records-prev')).toBeDisabled();
  await expect(btn('records-next')).toBeEnabled();
  await expect(btn('records-last')).toBeEnabled();

  await btn('records-next').click();
  await expectPage(page, /^11 – 20 \/ 全 23 件$/, 10);

  await btn('records-last').click();
  await expectPage(page, /^21 – 23 \/ 全 23 件$/, 3);
  await expect(btn('records-next')).toBeDisabled();
  await expect(btn('records-last')).toBeDisabled();

  await btn('records-prev').click();
  await expectPage(page, /^11 – 20 \/ 全 23 件$/, 10);

  await btn('records-first').click();
  await expectPage(page, /^1 – 10 \/ 全 23 件$/, 10);
});

test('ボタンは 4 つとも class を持ち、svg を 1 つずつ入れる', async ({ page }) => {
  await seedBench23(page);
  await openProgress(page);
  for (const id of ['records-first', 'records-prev', 'records-next', 'records-last']) {
    const b = page.getByTestId(id);
    await expect(b).toHaveClass(/pager-btn/);
    await expect(b.locator('svg')).toHaveCount(1);
  }
});

test('記録が 3 件なら 1 ページで、4 つのボタンがすべて disabled', async ({ page }) => {
  await seedPastLogs(page, [
    { daysAgo: 2, exerciseName: 'ベンチプレス', sets: [{ weight: 60, reps: 10 }] },
    { daysAgo: 1, exerciseName: 'ベンチプレス', sets: [{ weight: 62, reps: 10 }] },
    { daysAgo: 0, exerciseName: 'ベンチプレス', sets: [{ weight: 64, reps: 10 }] },
  ]);
  await openProgress(page);
  await expectPage(page, /^1 – 3 \/ 全 3 件$/, 3);
  for (const id of ['records-first', 'records-prev', 'records-next', 'records-last']) {
    await expect(page.getByTestId(id)).toBeDisabled();
  }
});

// ── 戻す操作と戻さない操作 ─────────────────────────────────────────────────────

test('2 ページ目で期間を変えると 1 ページ目に戻り、指標では戻らない', async ({ page }) => {
  await seedBench23(page);
  await openProgress(page);
  await page.getByTestId('records-next').click();
  await expectPage(page, /^11 – 20 \/ 全 23 件$/, 10);

  // 指標の切替では戻さない（行の数も並びも変わらない）
  await page.getByTestId('metric-btn').nth(1).click();
  await expect(range(page)).toHaveText(/^11 – 20/);

  // 期間の切替では 1 ページ目へ
  await page.getByTestId('period-btn').filter({ hasText: '6M' }).click();
  await expect(range(page)).toHaveText(/^1 – 10/);
});

// ── 表示件数 ────────────────────────────────────────────────────────────────

test('表示件数の変更は今の先頭行を含むページへ移り、1 ページ目へ戻さない', async ({ page }) => {
  await seedBench23(page);
  await openProgress(page);
  await page.getByTestId('records-last').click();
  await expectPage(page, /^21 – 23 \/ 全 23 件$/, 3);

  // 21 件目（先頭行）を含むのは 20 件のとき 2 ページ目（21–23）
  await page.getByTestId('records-size').selectOption('20');
  await expectPage(page, /^21 – 23 \/ 全 23 件$/, 3);

  // 50 件にすると 1 ページに全部入る
  await page.getByTestId('records-size').selectOption('50');
  await expectPage(page, /^1 – 23 \/ 全 23 件$/, 23);
  for (const id of ['records-first', 'records-prev', 'records-next', 'records-last']) {
    await expect(page.getByTestId(id)).toBeDisabled();
  }

  await page.getByTestId('records-size').selectOption('10');
  await expectPage(page, /^1 – 10 \/ 全 23 件$/, 10);
});

test('› を連打してもフォーカスが残り、件数はリロードしても残る', async ({ page }) => {
  await seedBench23(page);
  await openProgress(page);
  // ★ Safari（WebKit）は押しても button にフォーカスが付かないので、キーボードで送る
  await page.getByTestId('records-next').focus();
  await page.keyboard.press('Enter');
  await expect(range(page)).toHaveText(/^11 – 20/);
  await expect(page.getByTestId('records-next')).toBeFocused();

  await page.getByTestId('records-size').selectOption('20');
  await page.reload();
  await expect(page.getByTestId('screen-record')).toBeVisible();
  await openProgress(page);
  await expect(page.getByTestId('records-size')).toHaveValue('20');
  await expectPage(page, /^1 – 20 \/ 全 23 件$/, 20);
});

test('件数の保存は UI 状態だけに入り、既存の設定を壊さない', async ({ page }) => {
  await seedBench23(page);
  await openProgress(page);
  await page.getByTestId('records-size').selectOption('50');
  const ui = JSON.parse(await page.evaluate((k) => localStorage.getItem(k), UI_KEY));
  expect(ui.progress_page_size).toBe(50);
  const db = JSON.parse(await page.evaluate((k) => localStorage.getItem(k), STORAGE_KEY));
  expect(JSON.stringify(db)).not.toContain('progress_page_size');
});

test('知らない保存値（15 / -1 / 9999）は 10 件に倒れ、lang を巻き添えにしない', async ({ page }) => {
  await seedBench23(page);
  for (const bad of [15, -1, 9999]) {
    await page.evaluate(
      ({ key, bad }) => {
        const ui = JSON.parse(localStorage.getItem(key) ?? '{}');
        ui.progress_page_size = bad;
        ui.lang = 'en';
        localStorage.setItem(key, JSON.stringify(ui));
      },
      { key: UI_KEY, bad },
    );
    await page.reload();
    await expect(page.getByTestId('screen-record')).toBeVisible();
    await openProgress(page);
    await expect(page.getByTestId('records-size')).toHaveValue('10');
    await expectPage(page, /^1 – 10 of 23$/, 10);
    // 次のループのために英語のまま
  }
});

// ── 2 ページ目での操作（ラベル・種目） ──────────────────────────────────────────

/** ベンチプレスの胸に、ラベル H を 1 つ定義して記録タブへ戻る（progress-label.spec.mjs の形）。 */
async function defineBenchLabelH(page) {
  await blurActive(page);
  await page.getByTestId('tab-settings').click();
  const back = page.getByTestId('settings-back');
  if (await back.isVisible()) await back.click();
  await page.getByTestId('settings-row-exercises').click();
  const item = page.getByTestId('group-item').filter({
    has: page.getByTestId('group-name').filter({ hasText: exactText('胸') }),
  });
  const toggle = item.getByTestId('group-toggle');
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  await item.getByTestId('exercise-name').filter({ hasText: exactText('ベンチプレス') }).click();
  const sheet = page.getByTestId('settings-sheet');
  await expect(sheet).toBeVisible();
  // ★ on:change 書き込みなので fill だけでは足りない。blur まで通す
  await sheet.getByTestId('label-add').click();
  const input = sheet.getByTestId('label-name').nth(0);
  await input.fill('H');
  await input.blur();
  await expect(sheet.getByTestId('label-name')).toHaveCount(1);
  await blurActive(page);
  await page.getByTestId('settings-sheet-close').click();
  await expect(page.getByTestId('settings-sheet')).toBeHidden();
  await page.getByTestId('tab-record').click();
  await expect(page.getByTestId('screen-record')).toBeVisible();
}

function exactText(s) {
  return new RegExp(`^${s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`);
}

async function blurActive(page) {
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
}

test('2 ページ目でラベルのチップを押すと 1 ページ目へ戻る', async ({ page }) => {
  await defineBenchLabelH(page);
  // 23 件すべてに H を付ける（チップを押すと 23 件のまま、ページだけが 1 に戻る）
  const entries = [];
  for (let d = 0; d <= 22; d++) {
    entries.push({ daysAgo: d, exerciseName: 'ベンチプレス', label: 'H', sets: [{ weight: 100 - d, reps: 5 }] });
  }
  await seedPastLogs(page, entries);
  await openProgress(page);

  await page.getByTestId('records-next').click();
  await expectPage(page, /^11 – 20 \/ 全 23 件$/, 10);

  await page.getByTestId('progress-label-chip').filter({ hasText: exactText('H') }).click();
  await expect(range(page)).toHaveText(/^1 – /);
});

test('2 ページ目で種目を変えて戻すと 1 ページ目に戻っている', async ({ page }) => {
  const entries = [];
  for (let d = 0; d <= 22; d++) {
    entries.push({ daysAgo: d, exerciseName: 'ベンチプレス', sets: [{ weight: 100 - d, reps: 5 }] });
  }
  // 別の種目にも 1 件入れておく（種目を切り替えるための相手）
  entries.push({ daysAgo: 0, exerciseName: 'プッシュアップ', sets: [{ weight: 0, reps: 20 }] });
  await seedPastLogs(page, entries);
  await openProgress(page);

  await page.getByTestId('records-next').click();
  await expectPage(page, /^11 – 20 \/ 全 23 件$/, 10);

  await page.getByTestId('exercise-select').selectOption({ label: 'プッシュアップ' });
  await expectPage(page, /^1 – 1 \/ 全 1 件$/, 1);

  await page.getByTestId('exercise-select').selectOption({ label: 'ベンチプレス' });
  await expectPage(page, /^1 – 10 \/ 全 23 件$/, 10);
});

// ── スクロール ──────────────────────────────────────────────────────────────
//
// ★ 表の上端 `#progress-records` は `scroll-margin-top` を持つ（画面上端から 12px）。
//   送った後は新しいページの先頭が 0〜16px に出ること。見えているときは動かないこと。

test('表の上端が画面の上へ隠れた状態で送ると、表の上端を画面上端へ戻す', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  // ★ 10 件の表は約 376px で 600px の画面に収まり、上端は隠れない（ページ末尾で止まる）。
  //   20 件にすると表が約 750px になり、› を画面に入れたとき上端だけが画面の上へ出る。
  //   送った先も 20 件で残るよう、45 件入れる（23 件だと送った先が短く、上端を画面上端まで
  //   持ち上げられない — ページ末尾で止まる）
  const entries = [];
  for (let d = 0; d <= 44; d++) {
    entries.push({ daysAgo: d, exerciseName: 'ベンチプレス', sets: [{ weight: 100 - d, reps: 5 }] });
  }
  await seedPastLogs(page, entries);
  await openProgress(page);
  await page.getByTestId('records-size').selectOption('20');
  await expectPage(page, /^1 – 20 \/ 全 45 件$/, 20);

  const next = page.getByTestId('records-next');
  const table = page.locator('#progress-records');
  await next.scrollIntoViewIfNeeded();
  expect((await table.boundingBox()).y, '送る前に表の上端が画面の上へ隠れていない').toBeLessThan(0);
  const btn = await next.boundingBox();
  expect(btn.y + btn.height, '› が画面の外へ出た').toBeLessThanOrEqual(600);

  await next.click();
  // 次のフレームで scroll_to_id が走るまで待つ
  await expect
    .poll(async () => (await table.boundingBox()).y, { message: '表の上端が画面上端へ戻らない' })
    .toBeGreaterThanOrEqual(0);
  const y = (await table.boundingBox()).y;
  expect(y, `表の上端の y（0〜16 を期待）: ${y}`).toBeLessThanOrEqual(16);
  await expectPage(page, /^21 – 40 \/ 全 45 件$/, 20);
});

test('ページ先頭のまま表の上端が見えているときは、送ってもスクロールしない', async ({ page }) => {
  // ★ 表の上端と「›」の両方が、スクロールせずに画面へ入る高さにする。
  //   ボタンが画面外だと click が自動で scrollIntoView してしまい、この判定が意味を失う
  await page.setViewportSize({ width: 390, height: 1400 });
  await seedBench23(page);
  await openProgress(page);

  const table = page.locator('#progress-records');
  const next = page.getByTestId('records-next');
  const top = (await table.boundingBox()).y;
  expect(top, '送る前に表の上端が画面に見えていない').toBeGreaterThanOrEqual(0);
  const btn = await next.boundingBox();
  expect(btn.y + btn.height, '› が画面の外にある').toBeLessThanOrEqual(1400);

  const before = await page.evaluate(() => window.scrollY);
  expect(before, 'ページ先頭から始まっていない').toBe(0);

  await next.click();
  await expectPage(page, /^11 – 20 \/ 全 23 件$/, 10);
  // 次のフレームまで待ってから見る（scroll_to_id は rAF で走る）
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  expect(await page.evaluate(() => window.scrollY)).toBe(before);
});


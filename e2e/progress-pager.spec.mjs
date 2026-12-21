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
      for (const { daysAgo, exerciseName, sets } of entries) {
        const k = dateKey(daysAgo);
        const ex = db.exercises.find((e) => e.name === exerciseName);
        if (!ex) throw new Error(`preset exercise not found: ${exerciseName}`);
        const session = db.sessions[k] ?? { logs: [], body_weight: null, note: '' };
        session.logs.push({ exercise_id: ex.id, sets, at: null });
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


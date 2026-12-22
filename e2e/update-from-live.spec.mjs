import { test as base, expect } from '@playwright/test';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, readFileSync } from 'node:fs';
import { cp, mkdtemp, readFile, rename, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

// 利用者の端末では旧版が Service Worker にキャッシュされ、記録は localStorage にしかない。
// 更新が壊れると白画面や「記録が消えた」になり、公開を戻してもすぐには直らない。
// そこで「今の本番の版」を開いた端末に、配信を差し替えて実際に更新させる。
// 判断の経緯と、このテストで確かめられない範囲は adr/pwa/update-tested-from-the-live-version.md。
//
// 前準備（CI では ci.yml が行う。足りないとき、CI では落とし、手元では飛ばす）:
//   node scripts/fetch-live.mjs https://asugawara.github.io/fitness-memo/ dist-live
//   trunk build --release --locked --public-url /fitness-memo/ --dist dist-release
//   DIST_DIR=dist-release npx playwright test --project=update-chromium --project=update-webkit
//
// ★ **page.route を使わない。** 使うと Playwright がブラウザの HTTP キャッシュを無効にするので、
//   HTTP キャッシュが原因の白画面（adr/pwa/sw-atomic-shell-swap.md）を見逃す。
// ★ WebKit の Service Worker は Playwright の文書ではサポート外だが、1.62.1（WebKit 26.5）では
//   更新の流れが最後まで動く。ただし HTTP キャッシュが効かないので、それが関わる壊れ方は
//   update-chromium だけが見つける。

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const LIVE_DIR = join(REPO_ROOT, 'dist-live');
const BUILD_DIR = join(REPO_ROOT, process.env.DIST_DIR || 'dist');
// 本番の版はこのパス向けのビルドなので、E2E_BASE に関わらず固定する
const BASE = '/fitness-memo/';
// 本番（GitHub Pages）と同じ値。★ 付けずに配信すると、HTTP キャッシュが原因の白画面を見逃す（実測）
const CACHE_CONTROL = 'max-age=600';
// 同じオリジン（asugawara.github.io）に同居する別サイトのキャッシュの代わり
const OTHER_SITE = 'other-site';

/** index.html が指す、内容のハッシュ入りのファイル名。この集合が同じなら同じ版とみなす。 */
function hashedFiles(html) {
  return [...new Set(html.match(/e2e-next|[\w-]+-[0-9a-f]{16}(?:_bg)?\.(?:js|wasm|css)/g))].sort();
}

/** このテストを走らせられない理由。走らせられるなら null。 */
function notReady() {
  if (!existsSync(join(LIVE_DIR, 'sw.js'))) {
    return 'dist-live/ が無い（scripts/fetch-live.mjs で取る）';
  }
  // ★ canonical などに本番の URL が直書きしてあるので、BASE が含まれるかだけでは見分けられない
  const html = join(BUILD_DIR, 'index.html');
  const asset = new RegExp(`${BASE}[\\w-]+-[0-9a-f]{16}\\.js`);
  if (!existsSync(html) || !asset.test(readFileSync(html, 'utf8'))) {
    return `${BUILD_DIR} が ${BASE} 向けのビルドではない（trunk build --public-url ${BASE}）`;
  }
  return null;
}

/** static-server.mjs を専用ポートで起動し、応答するまで待つ。 */
async function startServer(port, root) {
  const proc = spawn(process.execPath, ['scripts/static-server.mjs'], {
    cwd: REPO_ROOT,
    env: {
      ...process.env,
      PORT: String(port),
      E2E_BASE: BASE,
      STATIC_ROOT: root,
      STATIC_CACHE_CONTROL: CACHE_CONTROL,
    },
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  let stderr = '';
  proc.stderr.on('data', (chunk) => {
    stderr += chunk;
  });

  const deadline = Date.now() + 5000;
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) {
      throw new Error(`static-server (port ${port}) が起動前に終了しました:\n${stderr}`);
    }
    try {
      await fetch(`http://localhost:${port}/`);
      return proc;
    } catch {
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  proc.kill();
  throw new Error(`static-server (port ${port}) が応答しませんでした:\n${stderr}`);
}

const test = base.extend({
  /** 本番と同じ条件で配信するサイト。deploy(版) で中身を差し替え、stop() で圏外にする。 */
  site: async ({}, use, testInfo) => {
    const work = await mkdtemp(join(tmpdir(), 'update-from-live-'));
    const root = join(work, 'root');
    // 4180 番台（harness）、4600 番台（pwa / manual）と重ならないように離す
    const port = 4700 + testInfo.parallelIndex;
    const url = `http://localhost:${port}${BASE}`;
    const proc = await startServer(port, root);

    const deploy = async (version) => {
      // シンボリックリンクの差し替えは rename 1 回で済むので、新旧の混ざった配信にならない
      await symlink(version.dir, `${root}.new`);
      await rename(`${root}.new`, root);
      // 前提の確認。差し替わっていない・max-age が無いまま進むと、壊れていても通ってしまう
      const res = await fetch(url);
      expect(res.headers.get('cache-control')).toBe(CACHE_CONTROL);
      expect(hashedFiles(await res.text())).toEqual(version.files);
    };
    const stop = async () => {
      if (proc.exitCode !== null || proc.signalCode !== null) return;
      const exited = once(proc, 'exit');
      proc.kill();
      await exited;
    };

    await use({ url, work, deploy, stop });
    await stop();
    await rm(work, { recursive: true, force: true });
  },
});

// SW の入れ替わりを最大 15 秒ずつ待つので、既定の 30 秒だと理由の分からない時間切れになる
test.describe.configure({ timeout: 60_000 });

test.beforeEach(() => {
  const reason = notReady();
  if (!reason) return;
  // ★ CI で飛ばすと、更新を確かめていないのに緑になる
  if (process.env.CI) throw new Error(reason);
  console.log(`更新のテストを飛ばします: ${reason}`);
  test.skip(true, reason);
});

/** ディレクトリを 1 つの版として読む。cache は SW のキャッシュ名、files は index.html が指すファイル。 */
async function readVersion(dir) {
  // ★ 旧版の端末は ./sw.js を見に来る。改名や削除をすると、以後の更新が二度と届かない
  if (!existsSync(join(dir, 'sw.js'))) throw new Error(`${dir} に sw.js が無い`);
  const sw = await readFile(join(dir, 'sw.js'), 'utf8');
  const cache = sw.match(/const CACHE = `([^`]+)`/)?.[1];
  const files = hashedFiles(await readFile(join(dir, 'index.html'), 'utf8'));
  if (!cache || !files.length) throw new Error(`${dir} の版を読み取れない`);
  return { dir, sw, cache, files };
}

/** 中身は同じで、版だけが違う写しを作る。 */
async function copyAsNext(version, dir) {
  await cp(version.dir, dir, { recursive: true });
  const replace = async (name, from, to) => {
    const text = await readFile(join(dir, name), 'utf8');
    if (!text.includes(from)) throw new Error(`${name} に ${from} が無い`);
    await writeFile(join(dir, name), text.replace(from, to));
  };
  await replace('sw.js', `\`${version.cache}\``, `\`${version.cache}-next\``);
  // 画面がどちらの版で動いているかの目印。minify で <head> タグは消えるので <title> を手がかりにする
  await replace('index.html', '<title>', '<meta name="e2e-next"><title>');
  return readVersion(dir);
}

/** アプリを起動する。閉じて開き直すのは page.close() とこれの組で表す。 */
async function launch(context, url) {
  const page = await context.newPage();
  await page.goto(url);
  return page;
}

/** アプリを裏に回す / 画面に戻す。保存は document.hidden、更新確認は visibilityState を見るので両方変える。 */
async function setVisibility(page, state) {
  await page.evaluate((s) => {
    Object.defineProperty(document, 'hidden', { value: s === 'hidden', configurable: true });
    Object.defineProperty(document, 'visibilityState', { value: s, configurable: true });
    document.dispatchEvent(new Event('visibilitychange', { bubbles: true }));
  }, state);
}

/** SW とキャッシュが version に入れ替わりきるまで待つ。別サイトのキャッシュは残っていること。 */
async function expectInstalled(page, version) {
  // ★ page.waitForFunction は使わない。async 関数を渡すと、false を返しても即座に成功になる（実測）
  await expect
    .poll(
      () =>
        page.evaluate(async () => {
          const reg = await navigator.serviceWorker.getRegistration();
          return {
            caches: (await caches.keys()).sort(),
            active: reg?.active?.state ?? null,
            installing: reg?.installing?.state ?? null,
            waiting: reg?.waiting?.state ?? null,
          };
        }),
      { message: `Service Worker が ${version.cache} に入れ替わらない`, timeout: 15_000 },
    )
    .toEqual({
      caches: [version.cache, OTHER_SITE].sort(),
      active: 'activated',
      installing: null,
      waiting: null,
    });
}

/** 画面が version で動いていること。SW の状態だけでは、古い index.html で起動したことに気づけない。 */
async function expectRunning(page, version) {
  expect(hashedFiles(await page.content()), '画面が別の版で起動した').toEqual(version.files);
  await expect(page.getByTestId('screen-record')).toBeVisible();
}

/**
 * 種目を 1 つ足して 1 セット記録し、アプリを裏に回す（保存は 400ms 遅れるが、裏に回ると即座に書く）。
 *
 * ★ **本番の版とこのビルドの両方で同じ関数を使う。** 画面を変えてこの操作が通らなくなる PR は、
 *   その PR の CI で落ちる。別々に書くと、公開した後に無関係な PR が突然落ちる。
 * ★ シートの開き方の正典は e2e/smoke.spec.mjs の `openPickGroupFor`（e2e は spec 単体で読める
 *   作法なのでコピーしてある）。
 */
async function record(page, name, weight, reps) {
  // 入力欄にフォーカスが残っていると「種目を追加」が隠れる（キーボードの裏に回るのを避ける仕様）
  await page.evaluate(() => document.activeElement?.blur?.());
  await page.getByTestId('add-exercise').click();
  const groups = page.getByTestId('add-sheet').getByTestId('pick-group');
  await expect(groups.first()).toBeVisible();
  const n = await groups.count();
  let picked = false;
  for (let i = 0; i < n && !picked; i++) {
    const toggle = groups.nth(i).getByTestId('pick-group-toggle');
    if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
    const picks = groups.nth(i).getByTestId('pick-exercise');
    await expect(picks.first()).toBeVisible();
    const pick = picks.filter({ hasText: new RegExp(`^${name}$`) });
    if (await pick.count()) {
      await pick.click();
      picked = true;
    }
  }
  expect(picked, `「種目を追加」シートに ${name} が無い`).toBe(true);

  const card = page.getByTestId('exercise-card').filter({ hasText: name });
  await card.getByTestId('set-weight').first().fill(weight);
  await card.getByTestId('set-reps').first().fill(reps);
  await setVisibility(page, 'hidden');
}

async function expectRecorded(page, entries) {
  const cards = page.getByTestId('exercise-card');
  await expect(cards).toHaveCount(entries.length);
  for (const [name, weight, reps] of entries) {
    const card = cards.filter({ hasText: name });
    await expect(card.getByTestId('set-weight').first()).toHaveValue(weight);
    await expect(card.getByTestId('set-reps').first()).toHaveValue(reps);
  }
}

test('今の本番の版から更新しても、記録が残り、続けて記録できる', async ({ context, browserName, site }) => {
  const live = await readVersion(LIVE_DIR);
  const build = await readVersion(BUILD_DIR);
  // アプリに変更の無い PR ではビルドが本番と同じになり、更新が起きない。飛ばすと、この流れが
  // 動くことを確かめないまま緑になるので、版だけを変えた写しで最後まで通す
  const next = build.sw === live.sw ? await copyAsNext(build, join(site.work, 'next')) : build;

  await test.step('本番の版で記録を付けて閉じる', async () => {
    await site.deploy(live);
    const page = await launch(context, site.url);
    await page.evaluate((name) => caches.open(name), OTHER_SITE);
    await expectInstalled(page, live);
    await expectRunning(page, live);
    await record(page, 'ベンチプレス', '60', '10');
    await page.close();
  });

  await test.step('配信が新しい版に変わったあとの 1 回目の起動で、裏で新しい版が入る', async () => {
    await site.deploy(next);
    const page = await launch(context, site.url);
    // 画面はまだ旧版でよい。反映は次の起動から（adr/pwa/sw-update-on-visible.md）
    await expectInstalled(page, next);
    await page.close();
  });

  await test.step('2 回目の起動は新しい版で、記録が残っていて、続けて記録できる', async () => {
    const page = await launch(context, site.url);
    await expectRunning(page, next);
    await expectRecorded(page, [['ベンチプレス', '60', '10']]);
    await record(page, 'スクワット', '100', '5');
    await page.close();
  });

  await test.step('圏外でも新しい版で起動し、記録が 2 件とも読める', async () => {
    await site.stop();
    const page = await context.newPage();
    if (browserName === 'chromium') {
      // ★ サーバーを止めた**後**に消す。HTTP キャッシュが残っていると、SW が index.html を
      //   返せなくてもそこから起動してしまい、圏外で開けない壊れ方を見逃す（実測）
      const cdp = await context.newCDPSession(page);
      await cdp.send('Network.clearBrowserCache');
    }
    await page.goto(site.url);
    await expectRunning(page, next);
    await expectRecorded(page, [
      ['ベンチプレス', '60', '10'],
      ['スクワット', '100', '5'],
    ]);
  });
});

// ★ 1 本目で更新を受け取るのは**本番の版の**仕組みなので、このビルドが更新の仕組みを壊していても通る。
//   そのまま公開すると、開いたままの iPhone に以後の版が届かなくなる。だから「このビルド → その次の版」も見る。
test('アプリを閉じずに画面へ戻しただけで、次の版が入る', async ({ context, site }) => {
  const build = await readVersion(BUILD_DIR);
  const next = await copyAsNext(build, join(site.work, 'next'));

  await site.deploy(build);
  const page = await launch(context, site.url);
  await page.evaluate((name) => caches.open(name), OTHER_SITE);
  await expectInstalled(page, build);

  await setVisibility(page, 'hidden');
  await site.deploy(next);
  await setVisibility(page, 'visible');
  await expectInstalled(page, next);
  await page.close();

  await expectRunning(await launch(context, site.url), next);
});

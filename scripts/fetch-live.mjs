// 今の本番の版を取ってくる。更新のテスト（e2e/update-from-live.spec.mjs）の「旧版」になる。使い方:
//   node scripts/fetch-live.mjs <公開 URL> <出力先>
//
// 環境変数（手元の確認で縮められるようにしてある）:
//   FETCH_LIVE_TIMEOUT_MS  … 揃うまで待つ上限（既定 11 分）
//   FETCH_LIVE_INTERVAL_MS … やり直しの間隔（既定 15 秒）
//
// ★ 取るのは sw.js と、その SHELL に載っているファイルだけ。端末がキャッシュして持っている範囲と同じ。
// ★ 待つ理由: 公開直後は CDN が新旧のファイルを混ぜて返しうる。キャッシュが切れる時刻は
//   ファイルごとに違い、最大 10 分ずれる（max-age=600。scripts/verify-live.mjs の冒頭）。
//   混ざったものを「本番の版」として使うと、どの端末にも無い版からの更新を試すことになる。
import { mkdir, readdir, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

const [urlArg, out] = process.argv.slice(2);
if (!urlArg || !out) {
  console.error('usage: node scripts/fetch-live.mjs <公開 URL> <出力先>');
  process.exit(2);
}
const base = urlArg.endsWith('/') ? urlArg : `${urlArg}/`;
const TIMEOUT = Number(process.env.FETCH_LIVE_TIMEOUT_MS ?? 11 * 60 * 1000);
const INTERVAL = Number(process.env.FETCH_LIVE_INTERVAL_MS ?? 15 * 1000);

// 出力先は作り直す（前の版のファイルを残さない）。別のものを消さないよう、配信物でなければ止まる
const existing = await readdir(out).catch(() => []);
if (existing.length && !existing.includes('sw.js')) {
  console.error(`${out} は空でも配信物でもありません。消さずに止まります`);
  process.exit(2);
}

async function get(rel) {
  const res = await fetch(new URL(rel, base), { signal: AbortSignal.timeout(20_000) });
  if (!res.ok) throw new Error(`${rel} が HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

// 内容のハッシュが入ったファイル名の集合。index.html と SHELL で同じなら同じ版
const hashed = (text) =>
  [...new Set(text.match(/[\w-]+-[0-9a-f]{16}(?:_bg)?\.(?:js|wasm|css)/g))].sort().join(' ');

async function fetchSite() {
  const sw = await get('sw.js');
  const cache = sw.toString().match(/const CACHE = `([^`]+)`/)?.[1];
  const list = sw.toString().match(/const SHELL = \[([^\]]*)\]/)?.[1].match(/"[^"]+"/g);
  if (!cache || !list) throw new Error('sw.js からキャッシュ名と一覧を読み取れない');
  const shell = list.map((s) => JSON.parse(s));
  const odd = shell.find((rel) => !rel.startsWith('./') || rel.includes('..'));
  if (odd) throw new Error(`一覧に想定外のパスがある: ${odd}`);

  const files = new Map([['sw.js', sw]]);
  await Promise.all(shell.map(async (rel) => files.set(rel, await get(rel))));

  const inHtml = hashed(String(files.get('./index.html')));
  const inShell = hashed(shell.join('\n'));
  if (!inHtml || inHtml !== inShell) {
    throw new Error(`index.html と sw.js の版が違う（index.html: ${inHtml} / sw.js: ${inShell}）`);
  }
  return { cache, files };
}

const deadline = Date.now() + TIMEOUT;
let site;
for (let n = 1; !site; n++) {
  try {
    site = await fetchSite();
  } catch (e) {
    const why = e.cause?.code ?? e.message;
    if (Date.now() + INTERVAL > deadline) {
      console.error(`本番の版を取れませんでした（${n} 回試行）: ${why}`);
      process.exit(1);
    }
    console.log(`${n} 回目: ${why}。${INTERVAL / 1000} 秒後にやり直します`);
    await new Promise((r) => setTimeout(r, INTERVAL));
  }
}

await rm(out, { recursive: true, force: true });
for (const [rel, body] of site.files) {
  const path = join(out, rel);
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, body);
}
console.log(`本番の版 ${site.cache}: ${site.files.size} ファイルを ${out} に保存しました`);

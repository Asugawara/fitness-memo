// 公開した成果物と本番 URL の中身を全ファイル照合する。使い方:
//   node scripts/verify-live.mjs <dist ディレクトリ> <公開 URL>
//
// 環境変数（手元の確認で縮められるようにしてある）:
//   VERIFY_TIMEOUT_MS  … 照合が全部一致するまで待つ上限（既定 15 分。sw.js の待ちと全ファイルの取り直しで 1 つの期限）
//   VERIFY_INTERVAL_MS … 待つ間の確認間隔（既定 20 秒）
//
// ★ 待つ理由: Pages の配信は Fastly のキャッシュ（max-age=600）越しで、URL に ?v= を付けても
//   HIT した（実測）。切れる時刻は**ファイルごとに違う**ので、sw.js が新しくても index.html や
//   manifest が最大 10 分古いことがある。だから全ファイルを期限まで取り直し、違いが残った
//   ものだけを失敗として列挙する。
// ★ sw.js を先に待つのは、BUILD_ID を含む sw.js が新しければ公開が切り替わった目印になり、
//   切り替わる前の全ファイル照合を省けるから。ただし public/manual や whatsnew の図だけが
//   変わったリリースでは sw.js が前の版と同一（シェルから外してある）で、この待ちは素通りする。
//   そのため sw.js だけでは足りず、全ファイルの取り直しが本体になる。
// ★ ドットファイル（.nojekyll など）は比べない。配信物としてアプリは参照しない。

import { readdir, readFile } from 'node:fs/promises';
import { join, relative, sep } from 'node:path';

const [dir, urlArg] = process.argv.slice(2);
if (!dir || !urlArg) {
  console.error('usage: node scripts/verify-live.mjs <dist ディレクトリ> <公開 URL>');
  process.exit(2);
}
const base = urlArg.endsWith('/') ? urlArg : `${urlArg}/`;
const TIMEOUT = Number(process.env.VERIFY_TIMEOUT_MS ?? 15 * 60 * 1000);
const INTERVAL = Number(process.env.VERIFY_INTERVAL_MS ?? 20 * 1000);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function list(d) {
  const out = [];
  for (const e of await readdir(d, { withFileTypes: true })) {
    if (e.name.startsWith('.')) continue;
    const p = join(d, e.name);
    if (e.isDirectory()) out.push(...(await list(p)));
    else if (e.isFile()) out.push(p);
  }
  return out.sort();
}

// 戻り値: { body: Buffer } か { error: 説明 }
async function fetchLive(rel) {
  try {
    const res = await fetch(new URL(rel.split(sep).map(encodeURIComponent).join('/'), base));
    if (!res.ok) return { error: `HTTP ${res.status}` };
    return { body: Buffer.from(await res.arrayBuffer()) };
  } catch (e) {
    return { error: String(e.cause?.code ?? e.message) };
  }
}

const files = (await list(dir)).map((p) => ({ path: p, rel: relative(dir, p) }));
if (!files.some((f) => f.rel === 'sw.js')) {
  console.error(`${dir} に sw.js がありません`);
  process.exit(2);
}
const sw = await readFile(join(dir, 'sw.js'));

const deadline = Date.now() + TIMEOUT;
const secs = (ms) => Math.round(ms / 1000);
for (let n = 1; ; n++) {
  const live = await fetchLive('sw.js');
  if (live.body?.equals(sw)) break;
  if (Date.now() >= deadline) {
    console.error(`sw.js が ${secs(TIMEOUT)} 秒待っても一致しません（${live.error ?? '内容が違う'}）。公開が反映されていません`);
    process.exit(1);
  }
  console.log(`sw.js はまだ一致しません（${live.error ?? '古い版'}）。${n} 回目。${secs(INTERVAL)} 秒後に再確認`);
  await sleep(INTERVAL);
}
console.log('sw.js が一致しました。全ファイルを照合します');

// 違ったものだけを期限まで取り直す。直ったものは外れる
let pending = files;
let bad = [];
for (let n = 1; ; n++) {
  bad = [];
  for (const f of pending) {
    const live = await fetchLive(f.rel);
    const local = await readFile(f.path);
    if (live.error) bad.push({ f, why: live.error });
    else if (!live.body.equals(local)) bad.push({ f, why: `内容が違う（本番 ${live.body.length} バイト / 成果物 ${local.length} バイト）` });
  }
  pending = bad.map((b) => b.f);
  if (!pending.length) break;
  if (Date.now() >= deadline) break;
  console.log(`${pending.length} 件がまだ違います。${n} 回目。${secs(INTERVAL)} 秒後に取り直し: ${pending.map((f) => f.rel).join(', ')}`);
  await sleep(INTERVAL);
}
if (bad.length) {
  console.error(`期限まで待っても違いが残るファイル ${bad.length} / ${files.length} 件:`);
  for (const b of bad) console.error(`  - ${b.f.rel}: ${b.why}`);
  process.exit(1);
}
console.log(`OK: ${files.length} ファイルすべて本番と一致`);

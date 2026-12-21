//! 推移タブ。対象セレクタ（部位 + 種目）+ 期間 + グラフ + 統計 + 記録テーブル。

use chrono::{Months, NaiveDate};
use leptos::prelude::*;

use crate::core;
use crate::core::{Drops, LabelFilter, Metric, Pick, WeightLine};
use crate::model::{Db, ExerciseId, GroupId, Label, LabelId};
use crate::storage;

use super::chart::Chart;
use super::icon::{self, icon};
use super::{
    cur_lang, ex_name, fmt_date, fmt_metric, fmt_set, fmt_value, grp_name, scroll_to_id, t,
    use_dates, use_db, use_drops, use_weight_lines, viewport_top,
};
use crate::i18n::Lang;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Period {
    M1,
    M3,
    M6,
    Y1,
    All,
}

impl Period {
    /// 期間セレクタの 5 択。
    ///
    /// ★ 1M / 3M / 6M / 1Y は**両言語で同じ**。記号に近い短縮なので、
    ///   日本語だけ「1ヶ月」に広げるとセグメントの幅が揃わなくなる。
    ///   最後の 1 つだけが語なので表から引く
    fn choices(lang: Lang) -> [(Period, &'static str); 5] {
        [
            (Period::M1, "1M"),
            (Period::M3, "3M"),
            (Period::M6, "6M"),
            (Period::Y1, "1Y"),
            (Period::All, lang.strings().progress.period_all),
        ]
    }

    fn months(self) -> Option<u32> {
        match self {
            Period::M1 => Some(1),
            Period::M3 => Some(3),
            Period::M6 => Some(6),
            Period::Y1 => Some(12),
            Period::All => None,
        }
    }
}

/// 画面の下半分に出すもの。
///
/// ★ `Memo` にして**この 3 値が変わったときだけ**下を作り直す。`pick` を直に
///   購読すると種目を切り替えるたびに [`Chart`] が破棄・再生成され、読み取り点
///   （`chart-readout`）の選択が毎回リセットされる
#[derive(Clone, Copy, PartialEq, Eq)]
enum Body {
    /// 記録が 1 件も無い（セレクタの上の空状態が既に説明している）
    NoRecords,
    /// 部位も種目も未選択 → 体重の推移だけ（指標・統計・記録表は出さない）
    Weight,
    Chart,
}

/// 種目セレクタの 1 項目。
///
/// ★ 部位ごとの入れ子（`Vec<(GroupId, Vec<..>)>`）にしない。部位で絞る操作は
///   フラットな並びを `filter` するだけで済み、部位が未選択のときは今までどおり
///   種目 / アーカイブ済み の 2 セクションがそのまま使える。入れ子にすると
///   アーカイブ済み種目を「所属部位の節」と「アーカイブ済みの節」のどちらに置くかで
///   表が二重化する。
#[derive(Clone, PartialEq)]
struct ExOption {
    id: ExerciseId,
    /// 所属部位。**`Db` から消えていれば `None`**（`core::Pick::with_exercise` と同じ規則）。
    /// `None` の種目は部位が未選択のときだけ並ぶ — 絞る部位が無いので当然。
    group: Option<GroupId>,
    name: String,
    archived: bool,
}

/// セレクタに出す選択肢。
///
/// **記録がある種目だけ**を出す。プリセットは 28 種目あるので、全部並べると
/// 一度も使っていない種目を選んで空グラフを眺める操作が普通に起きる。
///
/// **アーカイブ済みでも記録があれば末尾セクションに出す**（過去データが
/// 参照不能になるのを防ぐ）。部位は「記録のある種目を持つ部位」だけ。
///
/// 絞り込みと並べ替えの規則は [`core::progress_candidates`] にある。ここは
/// ID を表示名に写すだけ。
#[derive(Clone, PartialEq, Default)]
struct Options {
    groups: Vec<(GroupId, String)>,
    exercises: Vec<ExOption>,
}

impl Options {
    fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.exercises.is_empty()
    }

    /// 種目セレクタに出す並び。`group` が `Some` ならその部位だけに絞る。
    fn exercises_of(
        &self,
        group: Option<GroupId>,
        archived: bool,
    ) -> impl Iterator<Item = &ExOption> {
        self.exercises
            .iter()
            .filter(move |e| e.archived == archived)
            .filter(move |e| group.is_none_or(|g| e.group == Some(g)))
    }

    /// その組が今も候補として成立するか。**部位の一致まで見る**
    /// （種目だけ生きていて部位が食い違う組を通すと、2 つの select が食い違う）。
    fn is_live(&self, p: Pick) -> bool {
        match (p.group, p.exercise) {
            (None, None) => true, // 体重だけの表示は正当な状態なので既定へ寄せ直さない
            (Some(g), None) => self.groups.iter().any(|(id, _)| *id == g),
            (_, Some(ex)) => self
                .exercises
                .iter()
                .any(|e| e.id == ex && e.group == p.group),
        }
    }

    /// 既定の組。[`core::default_pick`] と同じ規則（`exercises` が
    /// `core::progress_candidates` をそのまま写しているので必ず一致する）。
    fn default_pick(&self) -> Pick {
        match self.exercises.first() {
            Some(e) => Pick {
                group: e.group,
                exercise: Some(e.id),
            },
            None => Pick::default(),
        }
    }
}

fn options(d: &Db) -> Options {
    Options {
        groups: core::progress_candidate_groups(d)
            .into_iter()
            .filter_map(|id| d.group(id).map(|g| (id, grp_name(g).to_string())))
            .collect(),
        exercises: core::progress_candidates(d)
            .into_iter()
            .filter_map(|id| d.exercise(id))
            .map(|e| ExOption {
                id: e.id,
                // 宙に浮いた `group_id` は `None`（`Pick::with_exercise` と同じ規則）
                group: d.group(e.group_id).map(|g| g.id),
                name: ex_name(e).to_string(),
                archived: e.archived,
            })
            .collect(),
    }
}

fn bounds(period: Period, today: NaiveDate, earliest: Option<NaiveDate>) -> (NaiveDate, NaiveDate) {
    let from = match period.months() {
        Some(m) => today.checked_sub_months(Months::new(m)).unwrap_or(today),
        None => earliest.unwrap_or(today),
    };
    (from.min(today), today)
}

fn earliest_session(d: &Db) -> Option<NaiveDate> {
    d.sessions.keys().find_map(|k| core::parse_date_key(k))
}

/// "+120 (+12%)" / "-80 (-8%)" / "±0" / "—"
fn fmt_delta(last: Option<f64>, prev: Option<f64>, unit: &str) -> String {
    let (Some(last), Some(prev)) = (last, prev) else {
        return "—".to_string();
    };
    let diff = last - prev;
    // 有酸素の分・km は小数 1 桁なので、整数の指標より細かい差まで見る
    let fine = fmt_value(1.5, unit) != fmt_metric(1.5);
    if diff.abs() < if fine { 0.05 } else { 0.5 } {
        return "±0".to_string();
    }
    let sign = if diff > 0.0 { "+" } else { "-" };
    let pct = if prev > 0.0 {
        format!(" ({sign}{:.0}%)", diff.abs() / prev * 100.0)
    } else {
        String::new()
    };
    format!("{sign}{}{pct}", fmt_value(diff.abs(), unit))
}

#[component]
pub fn Progress() -> impl IntoView {
    // 文言は本体の先頭で 1 回だけ引く（`views::t` の doc を参照）
    let t = t();
    let db = use_db();
    let dates = use_dates();
    let drops = use_drops();
    let lines = use_weight_lines();

    let opts = Memo::new(move |_| db.with(options));

    // ★ **タブ切替のたびに `Progress` は作り直される**（`App` の `match tab.get()`）。
    //   `OpenGroupCtx` のようにコンテキストへ載せるのではなく、保存値から読み直すことで
    //   記録⇄推移の往復に耐える。真実源が `localStorage` 1 箇所で済み、`App` に
    //   「`storage::load` の後で `Db` 依存の検証をやる」順序制約も作らない。
    //   読むのはマウント 1 回きりなので、打鍵ごとに走る `HistoryCtx` とは事情が違う
    let pick = RwSignal::new(db.with_untracked(|d| {
        let saved = storage::saved_progress_pick();
        let restored = core::restore_pick(d, saved.0.as_deref(), saved.1.as_deref(), saved.2);
        // ★ **候補から落ちた ID を保存値に残さない。** 残すと、その種目の記録を
        //   もう一度作った瞬間に選択が黙って戻る（消えたはずの対象が復活する）。
        //   一致していれば書かないので、ふつうのマウントで localStorage は触らない。
        //   体重だけの表示（未選択）の印も同じ比較に入れる
        if (restored.ids(), !restored.is_set()) != ((saved.0, saved.1), saved.2) {
            storage::save_progress_pick(restored);
        }
        restored
    }));
    let period = RwSignal::new(Period::M3);
    let metric_pref = RwSignal::new(Metric::default());
    // ラベルの絞り込み（adr/ux/label-colour-on-the-progress-dots.md）。
    //
    // ★ **保存しない**（`UiState` に足さない）。指標・期間と同じ「今の見方」で、
    //   対象（`pick`）のような「どこを見ているか」ではない。保存すると、次に開いた
    //   とき記録があるのにグラフが空、という行き止まりを作れる
    let label_sel: RwSignal<Option<LabelId>> = RwSignal::new(None);
    // 記録テーブルのページ送り（adr/ux/progress-records-pager-with-rows-per-page.md）。
    //
    // ★ `size` は端末に残す（`UiState::progress_page_size`）。`page` は残さない — 指標・期間・
    //   ラベルと同じ「今の見方」で、次に開いたとき 3 ページ目から始まると行き止まりになる。
    //   `page` を 0 に戻す操作は `commit` と期間・ラベルのクリックに置く（指標では戻さない）
    let size = RwSignal::new(storage::page_size());
    let page = RwSignal::new(0usize);

    // ★ **部位と種目を組で 1 回だけ set する唯一の経路。** 不変条件は `core::Pick` が
    //   持ち、ここは保存とシグナル更新に徹する。シグナルを 2 本に分けて `Effect` で
    //   追随させると循環し、2 回の set の間に食い違った中間状態が DOM に出る
    let commit = move |p: Pick| {
        if pick.get_untracked() == p {
            return; // 同値なら localStorage を無駄に叩かない（settings.rs の pick と同じ形）
        }
        // ★ **種目が変わったら絞りを落とす。** ラベルは種目ごとに独立した ID なので、
        //   持ち越すと門番が `Any` に倒して**チップは「すべて」以外が点いていないのに
        //   隠れた選択が残る**（次に元の種目へ戻すと絞りが蘇る）。部位だけ変えた
        //   ときは種目が据え置かれるので落とさない
        if p.exercise != pick.get_untracked().exercise {
            label_sel.set(None);
        }
        // 対象が変わったら 1 ページ目から。2 ページ目にいたまま別の種目へ移ると、
        // 新しい種目の記録が 0 件のページを見せることになる
        page.set(0);
        storage::save_progress_pick(p);
        pick.set(p);
    };

    // ★ 表示中の種目の記録を全部消すと、その種目は候補から外れるのに pick は残る。
    //   select は先頭項目を表示しているのにグラフは消えた種目の空系列、という
    //   食い違いが起きるので、候補の変化を購読して寄せ直す。
    //
    //   ★ **保存値に `Db` の ID を置ける根拠がこの受け皿**
    //     （adr/storage/db-ids-in-ui-state-behind-a-fallback.md）。宙に浮いた ID は
    //     ここで必ず既定へ倒れ、保存も同時に揃う
    Effect::new(move |_| {
        let opts = opts.get(); // 購読はここだけ（`db` を直に見ると打鍵ごとに走る）
        if opts.is_live(pick.get_untracked()) {
            return;
        }
        commit(opts.default_pick());
    });

    // 選んでいる種目のラベル定義。**チップ行・点の色・門番はすべてここから引く。**
    //
    // ★ 1 本にまとめるのは `db.with` を増やさないため。チップの中で `db` を引くと
    //   ラベル 1 本ごとに購読が生まれ、種目名を 1 文字直すだけで行が作り直される
    //
    // ★ 部位だけ選んでいるときは空。ラベルは種目ごとに独立した体系なので、
    //   複数種目の合算に載せられる `LabelId` が無い（`core::group_points` の ★）
    let ex_labels: Memo<Vec<Label>> = Memo::new(move |_| {
        let Some(ex) = pick.get().exercise else {
            return Vec::new();
        };
        db.with(|d| d.exercise(ex).map(|e| e.labels.clone()).unwrap_or_default())
    });

    // 門番。**`Only` を出すのは「種目を選んでいて、その ID が実在する」ときだけ。**
    //
    // ★ `label_sel` を直に使わない（`views::day` の同型の門番と同じ理由）。設定
    //   シートでラベルを消しても `label_sel` は `Some(消えた ID)` のまま残るので、
    //   素通しすると**記録があるのにグラフが永久に空**になり、チップ行からは
    //   どれも点いていないので戻し方も読めない。安全側の `Any` へ倒す
    let filter = Memo::new(move |_| {
        let Some(id) = label_sel.get() else {
            return LabelFilter::Any;
        };
        if pick.get().exercise.is_some() && ex_labels.get().iter().any(|l| l.id == id) {
            LabelFilter::Only(id)
        } else {
            LabelFilter::Any
        }
    });

    // 有酸素を見ているか。`pick` と `db` の両方に追随する
    let is_cardio = Memo::new(move |_| db.with(|d| pick.get().is_cardio(d)));
    // ★ 実際に使う指標。好み（`metric_pref`）は対象が変わっても書き換えない
    let metric = Memo::new(move |_| metric_pref.get().for_target(is_cardio.get()));

    // ★ 単位は選んだ指標だけで決まる（対象種目では決まらない）。
    //   対象を切り替えても軸の意味が変わらないのが、旧 Kind 方式との違い
    let unit = Memo::new(move |_| metric.get().unit(cur_lang()).to_string());

    // グラフの点。**`series` と `colors` はここから派生させる**（`pick_points` を
    // 2 度呼ばない = `db.with` も 1 回のまま）。
    let points = Memo::new(move |_| {
        let p = pick.get();
        let today = dates.today.get();
        let period = period.get();
        let m = metric.get();
        let drops = drops.get();
        let f = filter.get();
        db.with(|d| {
            let (from, to) = bounds(period, today, earliest_session(d));
            // 種目 / 部位 / どちらも未選択の分岐は `core::pick_points` に 1 本化してある
            let raw = core::pick_points(d, p, m, from, to, drops, f);
            // ★「全期間」は週単位集約（1 年分 100 点超をそのまま描くと潰れる）
            if period == Period::All {
                core::aggregate_weekly_points(&raw)
            } else {
                raw
            }
        })
    });

    let series = Memo::new(move |_| {
        points
            .get()
            .into_iter()
            .map(|p| (p.date, p.value))
            .collect::<Vec<_>>()
    });

    // 点の色。`series` と**添字一致**（`points` から同じ順で作る）。
    //
    // ★ **`is_hex_color` を通らない値は `None` に落とす。** `style="--dot:"` と空で
    //   載ると `var(--dot, var(--accent))` のフォールバックが**効かず点が黒くなる**
    //   （`var()` は「値が空」を「未定義」と見ない）。`core::clean_labels` が既定色を
    //   保証しているので通常は起きないが、描画の直前でも `Db` を信じきらない。
    //
    // ★ 色は `ex_labels` から解決する（`db` を引き直さない）。宙に浮いた `label`
    //   （定義を消したあとの過去ログ）は当たらず `None` = 既定色に落ちる
    let colors = Memo::new(move |_| {
        let labels = ex_labels.get();
        points
            .get()
            .into_iter()
            .map(|p| {
                let id = p.label?;
                labels
                    .iter()
                    .find(|l| l.id == id)
                    .map(|l| l.color.clone())
                    .filter(|c| core::is_hex_color(c))
            })
            .collect::<Vec<_>>()
    });

    // ★ 体重は「対象」でも「指標」でもなく常に重なる第2軸なので、pick / metric を
    //   購読しない。種目を切り替えても再計算されない
    let weight = Memo::new(move |_| {
        let today = dates.today.get();
        let period = period.get();
        db.with(|d| {
            let (from, to) = bounds(period, today, earliest_session(d));
            let raw = core::body_weight_series(d, from, to);
            // ★ 合計ではなく平均。`aggregate_weekly` に通すと「全期間」で 400kg になる。
            //   週キーは指標側と一致するので、2 本の線は同じ日付軸に並ぶ
            if period == Period::All {
                core::aggregate_weekly_avg(&raw)
            } else {
                raw
            }
        })
    });

    // 体重の破線を日ごとに描くか週平均に落とすか（adr/ux/weight-line-daily-or-weekly-per-period.md）。
    //
    // ★ 1M は常に日ごと。「全期間」は上の `weight` Memo が先に週平均へ落としている（読み取り欄も
    //   週平均になる既存挙動を変えない）ので、layout 側では触らない
    let weight_line = Memo::new(move |_| match period.get() {
        Period::M3 => lines.get().m3,
        Period::M6 => lines.get().m6,
        Period::Y1 => lines.get().y1,
        Period::M1 | Period::All => WeightLine::Daily,
    });

    // 画面の下半分に何を出すか。`pick` を直に購読しない理由は `Body` の doc を参照。
    // 体重の系列（`weight`）を見るので、その Memo の後ろに置く。
    //
    // ★ 記録が 1 件も無く、その期間の体重も無いときだけ `NoRecords`。体重だけあれば
    //   部位も種目も未選択でも体重の推移を出す。
    let body = Memo::new(move |_| {
        if pick.get().is_set() {
            Body::Chart
        } else if opts.get().is_empty() && weight.get().is_empty() {
            Body::NoRecords
        } else {
            Body::Weight
        }
    });

    // 集計から外したドロップセットがあるか。**外したことを黙らない。**
    //
    // ★ 記録タブは常に全部を数える（設定は「推移の見せ方」なので）。黙って外すと、
    //   同じ日なのに記録タブとセット数・合計が違う理由が画面のどこにも出ない。
    let hidden = Memo::new(move |_| {
        let p = pick.get();
        if !p.is_set() {
            return false;
        }
        let today = dates.today.get();
        let period = period.get();
        let drops = drops.get();
        db.with(|d| {
            let (from, to) = bounds(period, today, earliest_session(d));
            // ★ 「段が在るか」はデータの事実、それを注記にするかは画面の設定。
            //   合成をここでやる（`Period` を `(from, to)` に解くのと同じ線）
            drops == Drops::Exclude && core::any_drops_in_scope(d, p, from, to)
        })
    });

    let stats = Memo::new(move |_| {
        let s = series.get();
        let last = s.last().map(|(_, v)| *v);
        let prev = s
            .len()
            .checked_sub(2)
            .and_then(|i| s.get(i))
            .map(|(_, v)| *v);
        let best = s.iter().map(|(_, v)| *v).reduce(f64::max);
        let avg = if s.is_empty() {
            None
        } else {
            Some(s.iter().map(|(_, v)| *v).sum::<f64>() / s.len() as f64)
        };
        (last, prev, best, avg)
    });

    // 記録テーブルは集約せず生の記録を新しい順に出す
    let records = Memo::new(move |_| {
        let p = pick.get();
        if !p.is_set() {
            return Vec::new();
        }
        let today = dates.today.get();
        let period = period.get();
        let m = metric.get();
        let drops = drops.get();
        // ★ グラフと**同じ絞り**を掛ける。テーブルだけ全件のままだと、チップを押した
        //   ときにグラフの点数と行数が食い違い、`stats`（`series` 派生）とも噛み合わない
        let f = filter.get();
        db.with(|d| {
            let (from, to) = bounds(period, today, earliest_session(d));
            let unit = m.unit(cur_lang());
            let show = |v: f64| {
                let n = fmt_value(v, unit);
                if unit.is_empty() {
                    n
                } else {
                    format!("{n} {unit}")
                }
            };
            let mut rows: Vec<(NaiveDate, String, String)> = Vec::new();
            for (key, session) in &d.sessions {
                let Some(date) = core::parse_date_key(key) else {
                    continue;
                };
                if date < from || date > to {
                    continue;
                }
                // ★ 種目が入っていれば種目が勝つ。分岐は `core::pick_series` と同じ形に
                //   揃える（グラフとテーブルで違う対象を出さないため）
                match (p.exercise, p.group) {
                    (Some(ex), _) => {
                        let Some(log) = session
                            .log_of(ex)
                            .filter(|l| !l.sets.is_empty() && f.passes(l))
                        else {
                            continue;
                        };
                        // ★ 詳細列も設定に従う。数字だけ外して段を並べると、表の中で
                        //   「見えているセットの合計」と値が食い違う
                        let detail = log
                            .sets
                            .iter()
                            .map(|s| fmt_set(s, drops))
                            .collect::<Vec<_>>()
                            .join("  ");
                        rows.push((date, detail, show(core::log_value_of(m, log, drops))));
                    }
                    (None, Some(g)) => {
                        let ids = d.exercise_ids_of_group(g);
                        let mut names = Vec::new();
                        let mut total = 0.0;
                        let mut hit = false;
                        for log in &session.logs {
                            if ids.contains(&log.exercise_id) && !log.sets.is_empty() {
                                hit = true;
                                total += core::log_value_of(m, log, drops);
                                if let Some(e) = d.exercise(log.exercise_id) {
                                    names.push(ex_name(e).to_string());
                                }
                            }
                        }
                        if !hit {
                            continue;
                        }
                        rows.push((date, names.join("・"), show(total)));
                    }
                    (None, None) => continue, // 上で早期 return 済み
                }
            }
            rows.reverse(); // sessions は日付昇順なので反転して新しい順にする
            rows
        })
    });

    // 記録テーブルの窓。`records` を 1 回数えて、今のページの範囲を決める。
    // ★ `page` が最終ページを越えていれば `core::page_window` が最終ページへ寄せる
    let total = Memo::new(move |_| records.with(Vec::len));
    let window = Memo::new(move |_| core::page_window(total.get(), page.get(), size.get()));
    let records_empty = Memo::new(move |_| total.get() == 0);

    let period_button = move |p: Period, label: &'static str| {
        view! {
            <button
                class="seg-btn"
                class:active=move || period.get() == p
                data-testid="period-btn"
                on:click=move |_| {
                    period.set(p);
                    page.set(0);
                }
            >
                {label}
            </button>
        }
    };

    let metric_button = move |m: Metric, label: &'static str| {
        view! {
            <button
                class="seg-btn"
                class:active=move || metric.get() == m
                data-testid="metric-btn"
                on:click=move |_| metric_pref.set(m)
            >
                {label}
            </button>
        }
    };

    // 「全期間」だけ週単位に落ちることの断り。対象のグラフと体重だけの表示で共有する
    let week_note = move || {
        (period.get() == Period::All).then(|| {
            // 体重が 1 件も無い人に「体重は週平均」と言わない
            let note = if weight.get().is_empty() {
                t.progress.weekly_note
            } else {
                t.progress.weekly_note_with_weight
            };
            view! {
                <p class="muted note" data-testid="weekly-note">
                    {note}
                </p>
            }
        })
    };

    // 部位も種目も未選択のとき（体重の推移だけ）。指標・統計・記録表・「記録なし」の注記は出さない。
    //
    // ★ `Chart` には空の系列を渡す。体重だけがあると `Chart` は左軸を消して体重の破線だけを
    //   描く（chart_layout の `y_values: None`）。新しい描画は要らない。
    let no_series: Memo<Vec<(NaiveDate, f64)>> = Memo::new(move |_| Vec::new());
    let no_colors: Memo<Vec<Option<String>>> = Memo::new(move |_| Vec::new());
    let weight_body = move || {
        view! {
            <Chart series=no_series unit=unit weight=weight colors=no_colors weight_line=weight_line />

            {move || week_note()}

            <p class="muted note" data-testid="progress-weight-note">
                {t.progress.weight_only_note}
            </p>
        }
    };

    // 対象が選ばれているときだけ出す一式（グラフ / 週次注記 / 統計 / 記録テーブル）。
    //
    // ★ `body` の 3 値でだけ作り直す。`pick` を直に購読すると種目を切り替えるたびに
    //   `Chart` が破棄・再生成され、読み取り点の選択が毎回リセットされる
    let chart_body = move || {
        view! {
                <Chart series=series unit=unit weight=weight colors=colors weight_line=weight_line />

                {move || week_note()}

                // ★ **`weekly_note` の隣に無条件で置く。** 下の `chart-metric-empty` は
                //   「体重が 1 件でもある」で括られているので、その中に入れると体重を
                //   量っていない人には出ない。ドロップだけの種目でグラフが空になる
                //   行き止まりを説明するのもこの 1 行
                {move || {
                    hidden
                        .get()
                        .then(|| {
                            view! {
                                <p class="muted note" data-testid="drops-hidden">
                                    {t.progress.drops_hidden_note}
                                </p>
                            }
                        })
                }}

                // ★ その期間にその種目の記録が無くても体重の点線は出る。左軸が消えているので
                //   何のグラフか分からなくなるのを 1 行で補う
                //
                // ★ ドロップを外して空になったときは上の注記のほうが具体的なので出さない
                //   （「この種目の記録はありません」だけだと理由が嘘になる）
                {move || {
                    (series.get().is_empty() && !weight.get().is_empty() && !hidden.get())
                        .then(|| {
                            // ★ 絞っているときは「この種目の記録はありません」だと嘘に
                            //   なる（種目には在る）。**「すべて」に戻せば見える**ことが
                            //   読めないと行き止まりになる
                            let note = if filter.get() == LabelFilter::Any {
                                t.progress.empty_period_exercise
                            } else {
                                t.progress.empty_period_label
                            };
                            view! {
                                <p class="muted note" data-testid="chart-metric-empty">
                                    {note}
                                </p>
                            }
                        })
                }}

                <dl class="stats" data-testid="stats">
                    <div>
                        <dt>{t.progress.stat_delta}</dt>
                        <dd data-testid="stat-delta">
                            {move || {
                                let (last, prev, _, _) = stats.get();
                                fmt_delta(last, prev, &unit.get())
                            }}
                        </dd>
                    </div>
                    <div>
                        <dt>{t.progress.stat_best}</dt>
                        <dd data-testid="stat-best">
                            {move || {
                                let (_, _, best, _) = stats.get();
                                best.map_or_else(
                                    || "—".to_string(),
                                    |v| format!("{} {}", fmt_value(v, &unit.get()), unit.get()),
                                )
                            }}
                        </dd>
                    </div>
                    <div>
                        <dt>{t.progress.stat_average}</dt>
                        <dd data-testid="stat-avg">
                            {move || {
                                let (_, _, _, avg) = stats.get();
                                avg.map_or_else(
                                    || "—".to_string(),
                                    |v| format!("{} {}", fmt_value(v, &unit.get()), unit.get()),
                                )
                            }}
                        </dd>
                    </div>
                </dl>

                // 記録テーブルとページ送り。外側は「記録が空か」で分けるだけ（`records_empty`
                // が変わったときだけ作り直す）。表の行は `window` を読む内側だけで差し替え、
                // ページ送りのボタンと select は作り直さない（キーボードで › を連打できる）
                {move || {
                    if records_empty.get() {
                        // 理由が違うので文言も分ける（上の `chart-metric-empty` と同じ規則）
                        let note = if filter.get() == LabelFilter::Any {
                            t.progress.empty_period
                        } else {
                            t.progress.empty_period_label
                        };
                        return view! {
                            <p class="muted" data-testid="records-empty">{note}</p>
                        }
                            .into_any();
                    }
                    // 押す直前に表の上端が画面の上へ隠れていたか。隠れていたときだけ、
                    // ページを変えたあと表の上端へ戻す（見えていれば 1px も動かさない）
                    let page_to = move |to: usize| {
                        let off = viewport_top("progress-records").is_some_and(|y| y < 0.0);
                        page.set(to);
                        if off {
                            scroll_to_id("progress-records".into());
                        }
                    };
                    view! {
                        <table class="records" id="progress-records" data-testid="records">
                            <thead>
                                <tr>
                                    <th>{t.progress.col_date}</th>
                                    <th>{t.progress.col_content}</th>
                                    <th>{t.progress.col_metric}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {move || {
                                    let w = window.get();
                                    records
                                        .with(|rows| {
                                            // 範囲外（記録が減った直後の一瞬）は空にする
                                            rows.get(w.start..w.end)
                                                .unwrap_or_default()
                                                .iter()
                                                .cloned()
                                                .map(|(date, detail, metric)| {
                                                    view! {
                                                        <tr data-testid="record-row">
                                                            <td class="rec-date">{fmt_date(date, cur_lang())}</td>
                                                            <td class="rec-detail">{detail}</td>
                                                            <td class="rec-metric">{metric}</td>
                                                        </tr>
                                                    }
                                                })
                                                .collect::<Vec<_>>()
                                        })
                                }}
                            </tbody>
                        </table>

                        <nav class="pager" aria-label=t.progress.pager data-testid="records-pager">
                            <label class="pager-size">
                                {t.progress.page_size}
                                <select
                                    class="target-select pager-size-select"
                                    data-testid="records-size"
                                    on:change=move |ev| {
                                        let Ok(n) = event_target_value(&ev).parse::<usize>() else {
                                            return;
                                        };
                                        if n == size.get_untracked() {
                                            return;
                                        }
                                        storage::save_page_size(n);
                                        // 今のページの先頭行を含むページへ移る（21–30 を見ていて
                                        // 20 件にすると 21–40）。1 ページ目へ戻さない
                                        let start = window.get_untracked().start;
                                        let off = viewport_top("progress-records")
                                            .is_some_and(|y| y < 0.0);
                                        page.set(start / n);
                                        size.set(n);
                                        if off {
                                            scroll_to_id("progress-records".into());
                                        }
                                    }
                                >
                                    {core::PAGE_SIZES
                                        .into_iter()
                                        .map(|n| {
                                            view! {
                                                <option
                                                    value=n.to_string()
                                                    prop:selected=move || size.get() == n
                                                >
                                                    {n.to_string()}
                                                </option>
                                            }
                                        })
                                        .collect::<Vec<_>>()}
                                </select>
                            </label>
                            <span class="pager-range" aria-live="polite" data-testid="records-range">
                                {move || {
                                    let w = window.get();
                                    cur_lang().records_range(w.start + 1, w.end, total.get())
                                }}
                            </span>
                            <div class="pager-btns">
                                <button
                                    class="pager-btn"
                                    aria-label=t.progress.page_first
                                    data-testid="records-first"
                                    disabled=move || window.get().page == 0
                                    on:click=move |_| page_to(0)
                                >
                                    {icon(icon::CHEVRONS_LEFT)}
                                </button>
                                <button
                                    class="pager-btn"
                                    aria-label=t.progress.page_prev
                                    data-testid="records-prev"
                                    disabled=move || window.get().page == 0
                                    on:click=move |_| {
                                        let w = window.get_untracked();
                                        page_to(w.page.saturating_sub(1));
                                    }
                                >
                                    {icon(icon::CHEVRON_LEFT)}
                                </button>
                                <button
                                    class="pager-btn"
                                    aria-label=t.progress.page_next
                                    data-testid="records-next"
                                    disabled=move || {
                                        let w = window.get();
                                        w.page + 1 >= w.pages
                                    }
                                    on:click=move |_| {
                                        let w = window.get_untracked();
                                        page_to((w.page + 1).min(w.pages.saturating_sub(1)));
                                    }
                                >
                                    {icon(icon::CHEVRON_RIGHT)}
                                </button>
                                <button
                                    class="pager-btn"
                                    aria-label=t.progress.page_last
                                    data-testid="records-last"
                                    disabled=move || {
                                        let w = window.get();
                                        w.page + 1 >= w.pages
                                    }
                                    on:click=move |_| {
                                        let w = window.get_untracked();
                                        page_to(w.pages.saturating_sub(1));
                                    }
                                >
                                    {icon(icon::CHEVRONS_RIGHT)}
                                </button>
                            </div>
                        </nav>
                    }
                        .into_any()
                }}
        }
    };

    view! {
        <section class="progress" data-testid="screen-progress">
            <h1 class="screen-title">{t.progress.title}</h1>

            // 記録が 1 件も無いうちはセレクタも空になる。無言の空画面にしない
            {move || {
                (body.get() == Body::NoRecords)
                    .then(|| {
                        view! {
                            <p class="muted" data-testid="progress-empty">
                                {t.progress.empty_all}
                            </p>
                        }
                    })
            }}

            <div class="selectors">
            // ★ 部位と種目を**横に並べる**。縦に積むと 44px + gap ぶんグラフが下がり、
            //   この改修の起点（下の項目が押しにくい）をセレクタ 1 本増やして作り直す
            <div class="target-row">
                <select
                    class="target-select"
                    data-testid="group-select"
                    aria-label=t.progress.pick_group
                    // ★ 未選択（「部位を選ぶ」）は value=""。`Id` の FromStr は 12 文字ちょうどを
                    //   要求するので空文字は必ず None に落ち、番兵値を決めなくて済む
                    on:change=move |ev| {
                        let g = event_target_value(&ev).parse::<GroupId>().ok();
                        db.with_untracked(|d| commit(pick.get_untracked().with_group(d, g)));
                    }
                >
                    {move || {
                        let opts = opts.get();
                        let current = pick.get().group;
                        view! {
                            // ★ `selected=` ではなく `prop:selected=`。**content attribute の
                            //   `selected` は、利用者が一度でも触った `<option>`（HTML の
                            //   dirtiness が立った要素）では selectedness を動かさない。**
                            //   leptos は要素を作り直さず属性を差し替えるので、背中を選ぶ →
                            //   「部位を選ぶ」に戻す、で部位セレクタが「背中」から動かなくなり、
                            //   `pick` と表示が食い違う（実測済み）。IDL property なら常に勝つ
                            <option value="" prop:selected=current.is_none()>
                                {t.progress.group_placeholder}
                            </option>
                            {opts
                                .groups
                                .iter()
                                .map(|(id, name)| {
                                    view! {
                                        <option
                                            value=id.to_string()
                                            prop:selected=current == Some(*id)
                                        >
                                            {name.clone()}
                                        </option>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        }
                    }}
                </select>

                <select
                    class="target-select"
                    data-testid="exercise-select"
                    aria-label=t.progress.pick_exercise
                    on:change=move |ev| {
                        let ex = event_target_value(&ev).parse::<ExerciseId>().ok();
                        db.with_untracked(|d| commit(pick.get_untracked().with_exercise(d, ex)));
                    }
                >
                    {move || {
                        let opts = opts.get();
                        let p = pick.get();
                        // 部位が選ばれていればその部位の種目だけ。未選択なら全部位ぶん
                        // `prop:selected` を使う理由は部位セレクタ側のコメントを参照
                        let option = move |e: &ExOption| {
                            let selected = p.exercise == Some(e.id);
                            view! {
                                <option value=e.id.to_string() prop:selected=selected>
                                    {e.name.clone()}
                                </option>
                            }
                        };
                        let archived: Vec<_> = opts
                            .exercises_of(p.group, true)
                            .map(&option)
                            .collect();
                        let active: Vec<_> = opts
                            .exercises_of(p.group, false)
                            .map(&option)
                            .collect();
                        view! {
                            <option value="" prop:selected=p.exercise.is_none()>
                                {if p.group.is_some() {
                                    t.progress.group_total
                                } else {
                                    t.progress.exercise_placeholder
                                }}
                            </option>
                            // 中身ゼロの見出しをネイティブのピッカーに出さない
                            // （記録が無い / その部位が全部アーカイブ済みのとき）
                            {(!active.is_empty())
                                .then(|| {
                                    view! {
                                        <optgroup label=t.progress.optgroup_exercises>
                                            {active}
                                        </optgroup>
                                    }
                                })}
                            // アーカイブ済みも出さないと過去データが参照不能になる
                            {(!archived.is_empty())
                                .then(|| {
                                    view! {
                                        <optgroup label=t.progress.optgroup_archived>
                                            {archived}
                                        </optgroup>
                                    }
                                })}
                        }
                    }}
                </select>
            </div>

                // ラベルのチップ行（adr/ux/label-colour-on-the-progress-dots.md）。
                //
                // ★ **`.selectors` の中に置く**（`body` / `chart_body` の条件は 1 行も
                //   変えない）。`Body` の分岐を増やすと `Chart` が作り直され、
                //   読み取り点の選択が毎回リセットされる（`Body` の doc の ★ そのもの）。
                //
                // ★ **ラベル定義が 0 本の種目・部位だけの選択では行ごと描かない。**
                //   「すべて」しか無いチップ行は操作でも情報でもない。
                //
                // ★ **この行が凡例そのもの。** 先頭「すべて」の丸に `--accent` を
                //   置くことで「ラベルなしの点 = この色」まで読める（別に凡例を
                //   作らない = グラフの上の面積を増やさない）
                {move || {
                    let labels = ex_labels.get();
                    (!labels.is_empty())
                        .then(|| {
                            view! {
                                <div
                                    class="lbl-row"
                                    role="group"
                                    aria-label=t.progress.pick_label
                                    data-testid="progress-label-row"
                                >
                                    <button
                                        // ★ class を必ず付ける（`smoke.spec.mjs` が
                                        //   `[data-testid=screen-progress] button:not([class])`
                                        //   を 0 件で固定している）
                                        class="lbl"
                                        // ★ 点灯は `label_sel` ではなく**門番後の
                                        //   `filter`** から出す（`views::day` と同じ）。
                                        //   消えたラベルを選んだ状態でどのチップも
                                        //   点かない、を起こさない
                                        class:on=move || filter.get() == LabelFilter::Any
                                        // ★ `aria-pressed` に bool を渡さない
                                        //   （列挙属性なので `false` で属性ごと消える）
                                        aria-pressed=move || {
                                            (filter.get() == LabelFilter::Any).to_string()
                                        }
                                        data-testid="progress-label-chip"
                                        data-label-any="true"
                                        on:click=move |_| {
                                            label_sel.set(None);
                                            page.set(0);
                                        }
                                    >
                                        <span class="dot" style="--dot: var(--accent)"></span>
                                        {t.progress.all_labels}
                                    </button>
                                    <For
                                        each=move || ex_labels.get()
                                        key=|l: &Label| l.id
                                        children=move |l| {
                                            let id = l.id;
                                            // ★ `colors` Memo と**同じ防御**を通す。`--dot:` が空文字で
                                            //   載ると `var(--dot, var(--muted))` のフォールバックが
                                            //   効かず丸が黒くなる（`var()` は「値が空」を「未定義」と
                                            //   見ない）。`clean_labels` が既定色を保証しているので
                                            //   通常は起きないが、`ex_labels` を直に読むこの経路だけ
                                            //   素通しにすると規則が 2 本に割れる
                                            let dot = core::is_hex_color(&l.color)
                                                .then(|| format!("--dot:{}", l.color));
                                            view! {
                                                <button
                                                    class="lbl"
                                                    class:on=move || {
                                                        filter.get() == LabelFilter::Only(id)
                                                    }
                                                    aria-pressed=move || {
                                                        (filter.get() == LabelFilter::Only(id))
                                                            .to_string()
                                                    }
                                                    data-testid="progress-label-chip"
                                                    on:click=move |_| {
                                                        label_sel.set(Some(id));
                                                        page.set(0);
                                                    }
                                                >
                                                    <span class="dot" style=dot></span>
                                                    {l.name.clone()}
                                                </button>
                                            }
                                        }
                                    />
                                </div>
                            }
                        })
                }}

                // ★ 指標は種目の属性ではなく画面の表示設定なので、対象と並べてここに置く。
                //   単位もこの選択だけで決まる（種目を切り替えても軸の意味が変わらない）
                // 指標は対象（部位・種目）があるときだけ。体重だけの表示には出さない
                //
                // ★ `pick` ではなく `body` を見る。`pick` を直に購読すると種目を替えるたびに
                //   セグメントごと作り直される（`body` は `Chart` / `Weight` が替わるときだけ動く）
                {move || {
                    (body.get() == Body::Chart)
                        .then(|| {
                            view! {
                                <div class="segmented" role="group" aria-label=t.progress.pick_metric data-testid="metric-select">
                                    {move || {
                                        if is_cardio.get() {
                                            Metric::cardio_choices(cur_lang())
                                                .into_iter()
                                                .map(|(m, label)| metric_button(m, label))
                                                .collect::<Vec<_>>()
                                        } else {
                                            Metric::choices(cur_lang())
                                                .into_iter()
                                                .map(|(m, label)| metric_button(m, label))
                                                .collect::<Vec<_>>()
                                        }
                                    }}
                                </div>
                            }
                        })
                }}

                <div class="segmented" role="group" aria-label=t.progress.pick_period data-testid="period-select">
                    {Period::choices(cur_lang())
                        .into_iter()
                        .map(|(p, label)| period_button(p, label))
                        .collect::<Vec<_>>()}
                </div>
            </div>

            // 部位も種目も未選択なら体重の推移だけを出す（記録が 1 件も無く体重も無いときは何も出さない）
            {move || match body.get() {
                Body::Chart => chart_body().into_any(),
                Body::Weight => weight_body().into_any(),
                // 記録が 1 件も無いときは、セレクタの上の空状態が既に説明している
                Body::NoRecords => ().into_any(),
            }}
        </section>
    }
}

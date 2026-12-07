//! 記録タブの下半分。**カレンダーで選んだ 1 日**の入力欄。
//!
//! 単独のタブではなく [`super::calendar`] が自分の下に置くコンポーネント。
//! 書き込み対象の日付は `DateCtx::selected` だけが決める（カレンダーの選択日と同一）。
//!
//! 経過時間と部位チップは「今日どこを鍛えるか」を決めるための情報なので、
//! カレンダーと入力欄に挟まれた**常時 1 行**に圧縮してある。以前は種目を 1 つでも
//! 追加したら畳む排他表示にしていたが、上にカレンダーが載って画面が縦に伸びた今は
//! 大きいヒーローを置く余地が無く、出し分ける意味も無くなった。

use chrono::NaiveDate;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::PointerEvent;

use crate::core;
use crate::core::{Drops, Metric};
use crate::model::{
    Cardio, Db, DropStage, ExerciseId, ExerciseLog, GroupId, Label, LabelId, MAX_DROPS,
    MAX_INTERVAL_LEN, MAX_PIN_LEN, MAX_PINS, RoutineId, SetEntry,
};
use crate::presets::{CARDIO_GROUP, CardioDerived, CardioField};
use crate::reorder;

use super::drag::{
    self, Drag, EDGE_SCROLLING, PRESS, PRESS_DELAY_CARD, PRESS_SLOP_PX, Press, Scroller, capture,
    end_press, holds, measure_slots, release, start_edge_scroll,
};
use super::icon::{self, icon};
use super::{
    Sheet, cur_lang, ex_name, fmt_clock, fmt_date, fmt_metric, fmt_set, fmt_weight, ghost_in,
    ghost_out, grp_name, kb_blur, kb_focus, keep_in_place_then_reveal, now_ms, parse_reps,
    parse_weight, reveal_edge_stepper, scroll_into_view_if_needed, scroll_to_id, t, use_dates,
    use_db, use_drop_pct, use_history_count, use_kb, use_rest, use_rest_pos, use_steps,
    viewport_top,
};

/// 休憩タイマーの表示（`m:ss` と ✓）。見出し（`Card`）と画面の下の帯（`App`）で同じものを使う。
/// `role` / `data-testid` / `aria-label` は両方で共通。
pub fn rest_timer_view(secs: u32, ready: bool) -> impl IntoView {
    view! {
        <span
            class="rest-timer"
            role="timer"
            data-testid="rest-timer"
            data-ready=ready.to_string()
            aria-label=cur_lang().rest_since(secs, ready)
        >
            {t().day.rest}
            <b>{core::fmt_rest(secs)}</b>
            {ready.then_some("✓")}
        </span>
    }
}

/// 選択日に並べているカード 1 枚。
///
/// 日付キーを持つのは `<For>` のキーに混ぜるため。過去日へ切り替えたときにカードの
/// DOM ごと作り直さないと、カード内の編集中文字列が前の日のまま残る。
#[derive(Clone, PartialEq, Eq)]
struct CardRef {
    date: String,
    ex: ExerciseId,
}

/// 編集中のセット 1 行。
///
/// **保存モデル（`SetEntry`）ではなく文字列で持つ。** `f32` / `u32` では空欄が表現できず
/// 0 に落ちるうえ、`"6."` のような中間状態を保持できない。
#[derive(Clone, Debug, PartialEq)]
struct Row {
    key: u32,
    weight: String,
    reps: String,
    /// このセットのメモ。**保存はセットに従属する**（回数の無い行のメモは保存されない）。
    /// adr/data-model/notes-on-logs-and-sets.md
    note: String,
    /// このメインセットにぶら下がるドロップセットの段。
    /// adr/data-model/drop-sets-as-stages-under-the-main-set.md
    ///
    /// `Row` と同じ理由で文字列で持つ（空欄と `"6."` が `f32` / `u32` で表せない）。
    drops: Vec<DropRow>,
    /// このセットの `SetEntry::at`。素通しするだけで、ここでは打鍵・表示しない
    /// （adr/data-model/set-at-typed-today-only.md）。
    at: Option<i64>,
    /// 有酸素の行の各欄（`cardio_fields` の並び。最大 3 つ）。筋トレの行では空のまま。
    ///
    /// `weight` / `reps` を欄の流用に使わない（保存では `weight = 0` / `reps = 0` に
    /// 固定され、集計に混ざらない）。文字列で持つ理由は `weight` と同じ。
    cf: [String; 3],
    /// 有酸素の行の元の区間。**画面に出ない欄の値を黙って落とさない**ための持ち回り
    /// （[`core::cardio_from_texts`]）。
    base: Cardio,
}

/// 編集中のドロップセットの 1 段。
///
/// `key` を持つ理由は [`PinRow`] と同じ（同じ重量・回数の段を 2 つ並べられるので、
/// 値をキーにすると keyed diff が壊れて wasm が死ぬ）。
#[derive(Clone, Debug, PartialEq)]
struct DropRow {
    key: u32,
    weight: String,
    reps: String,
}

/// 保存モデルの段 → 編集中の段。**キーは位置**（`<For>` の差分用で、保存には出ない）。
fn drop_rows(s: &SetEntry) -> Vec<DropRow> {
    s.drops
        .iter()
        .enumerate()
        .map(|(i, d)| DropRow {
            key: i as u32,
            weight: fmt_weight(d.weight),
            reps: d.reps.to_string(),
        })
        .collect()
}

impl Row {
    fn blank(key: u32) -> Self {
        Self {
            key,
            weight: String::new(),
            reps: String::new(),
            note: String::new(),
            drops: Vec::new(),
            at: None,
            cf: Default::default(),
            base: Cardio::default(),
        }
    }

    /// 保存済みのセット → 編集中の行。**キーは位置**。
    fn from_set(key: u32, s: &SetEntry, fields: &[CardioField]) -> Self {
        let base = s.cardio.clone().unwrap_or_default();
        Self {
            key,
            weight: fmt_weight(s.weight),
            reps: s.reps.to_string(),
            note: s.note.clone(),
            drops: drop_rows(s),
            at: s.at,
            cf: core::cardio_to_texts(fields, &base),
            base,
        }
    }
}

/// 有酸素の合計行の文字列。例 `30分 · 2.4 km · 5:36 /km`。
fn cardio_total_text(ex: ExerciseId, sets: &[SetEntry]) -> String {
    let derived = crate::presets::cardio_derived(ex);
    let per_m = if derived == CardioDerived::Pace500 {
        500.0
    } else {
        1000.0
    };
    let t = core::cardio_total(sets, per_m);
    let mut parts: Vec<String> = Vec::new();
    if t.sec > 0 {
        parts.push(format!(
            "{}{}",
            core::fmt_minutes(t.sec),
            cur_lang().strings().core.unit_min
        ));
    }
    // ローイングは距離を入力欄に打つので、合計行はペースだけ出す
    if t.m > 0 && derived != CardioDerived::Pace500 {
        parts.push(format!("{} km", core::fmt_km(t.m)));
    }
    if let (Some(p), true) = (t.pace_sec, derived != CardioDerived::None) {
        let unit = if derived == CardioDerived::Pace500 {
            "/500m"
        } else {
            "/km"
        };
        parts.push(format!("{} {unit}", core::fmt_pace(p)));
    }
    parts.join(" · ")
}

/// 欄の単位。分だけ言語で変わる。
fn field_unit(f: CardioField) -> &'static str {
    match f {
        CardioField::Min => cur_lang().strings().core.unit_min,
        CardioField::Km => "km",
        CardioField::Meters => "m",
        CardioField::Kmh => "km/h",
        CardioField::Incline => "%",
        CardioField::Level => "Lv",
    }
}

fn field_label(f: CardioField) -> &'static str {
    let d = &t().day;
    match f {
        CardioField::Min => d.cardio_time,
        CardioField::Km | CardioField::Meters => d.cardio_distance,
        CardioField::Kmh => d.cardio_speed,
        CardioField::Incline => d.cardio_incline,
        CardioField::Level => d.cardio_level,
    }
}

fn field_testid(f: CardioField) -> &'static str {
    match f {
        CardioField::Min => "cardio-min",
        CardioField::Km => "cardio-km",
        CardioField::Meters => "cardio-m",
        CardioField::Kmh => "cardio-kmh",
        CardioField::Incline => "cardio-incline",
        CardioField::Level => "cardio-level",
    }
}

/// 編集中のマシンのピン 1 個。`Row` と同じ理由で文字列（保存形も `String`）。
///
/// `key` を持つのは `<For>` のキーにするため。**値そのものをキーにできない** —
/// 同じ番号を 2 つ並べた瞬間（「シート高 3 / バー位置 3」は正当な入力）にキーが
/// 重複し、keyed diff が壊れる（wasm では panic ＝ アプリが死ぬ）。
#[derive(Clone, Debug, PartialEq)]
struct PinRow {
    key: u32,
    value: String,
}

/// 欄の値を DOM にも書く。`value=` は初期値を 1 度読むだけなので、signal を書き換えても
/// 入力欄は古いまま残る。直さないと次の打鍵で古い値に戻る（`copy_last` の `ex_note_ref`
/// と同じ罠）。薄字（placeholder）が残っていれば外す。
fn show_value(node: NodeRef<leptos::html::Input>, text: &str) {
    if let Some(el) = node.get_untracked() {
        el.set_value(text);
        el.set_placeholder("");
    }
}

/// 欄の上に浮く ± の箱（`.stepper`）。
///
/// − は大きい順、＋ は小さい順に並べる。内側ほど小さい幅になるので、指が近いほど細かく動く。
/// `steps` は [`core::active_steps`] の昇順で受ける。空なら箱ごと出さない。
///
/// ★ ボタンは `tabindex="-1"` にして、`mousedown` の既定動作を止める。フォーカスを奪うと
///   入力欄が blur して、キーボードが閉じてしまう。
/// ★ 表示は CSS（`.num-wrap:focus-within`）に任せる。普段の画面には出ない。
fn stepper(
    steps: &[f32],
    weight: bool,
    side: core::StepperSide,
    on_step: impl Fn(f32) + Copy + 'static,
) -> AnyView {
    if steps.is_empty() {
        return ().into_any();
    }
    let button = |v: f32, up: bool| {
        let delta = if up { v } else { -v };
        let n = fmt_weight(v);
        let mark = if up { "+" } else { "−" };
        let aria = cur_lang().step_aria(&n, up, weight);
        view! {
            <button
                type="button"
                class="step-btn"
                tabindex="-1"
                data-testid="step-btn"
                data-delta=format!("{delta:+}")
                aria-label=aria
                on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                on:click=move |_| on_step(delta)
            >
                {format!("{mark}{n}")}
            </button>
        }
    };
    // ★ 端に寄せた 2 段（`.stepper-edge`）。幅ごとに ＋ → − の順に並べ、CSS の列流しで
    //   同じ幅が縦に揃う（`+1.25 −1.25 +2.5 −2.5 +5 −5`）。区切り線は置かない
    //   `Keyboard`（キーボードの上）も同じ並びで、上の段に ＋、下の段に −（adr/ux/stepper-above-the-keyboard.md）
    if side != core::StepperSide::Above {
        let pairs: Vec<AnyView> = steps
            .iter()
            .flat_map(|v| [button(*v, true).into_any(), button(*v, false).into_any()])
            .collect();
        if side == core::StepperSide::Keyboard {
            return view! {
                <div
                    class="stepper stepper-kb"
                    data-side=side.tag()
                    data-testid="stepper"
                >
                    {pairs}
                </div>
            }
            .into_any();
        }
        let left = side == core::StepperSide::Left;
        return view! {
            <div
                class="stepper stepper-edge"
                class:stepper-left=left
                class:stepper-right=!left
                data-side=side.tag()
                data-testid="stepper"
            >
                {pairs}
            </div>
        }
        .into_any();
    }
    let minus: Vec<AnyView> = steps
        .iter()
        .rev()
        .map(|v| button(*v, false).into_any())
        .collect();
    let plus: Vec<AnyView> = steps.iter().map(|v| button(*v, true).into_any()).collect();
    view! {
        <div
            class="stepper"
            class:stepper-reps=!weight
            data-side=side.tag()
            data-testid="stepper"
        >
            {minus}
            <span class="stepper-div" aria-hidden="true"></span>
            {plus}
        </div>
    }
    .into_any()
}

/// 日ヘッダの開始–終了の文字列。同じ分なら 1 つ、違えば `–`（U+2013、空白なし）で結ぶ。
fn span_text(start: i64, end: i64) -> String {
    let (s, e) = (fmt_clock(start), fmt_clock(end));
    if s == e { s } else { format!("{s}\u{2013}{e}") }
}

fn card_dom_id(ex: ExerciseId) -> String {
    format!("card-{ex}")
}

/// セット行の DOM id。掴んだときに並び全体の箱を測るのに使う。
///
/// `ex` は「1 日 1 種目 1 ログ」（adr/data-model/one-log-per-exercise-per-day.md）なので
/// カードを跨いで衝突せず、`key` はカードの中で単調増加（`next_key`）なので行を跨いでも
/// 衝突しない。
fn set_dom_id(ex: ExerciseId, key: u32) -> String {
    format!("set-{ex}-{key}")
}

/// カード末尾（メモ開閉ボタンを含む）の DOM id。メモの開閉で「押したボタンの画面上の
/// 位置を保つ」計算の基準にする。
fn foot_dom_id(ex: ExerciseId) -> String {
    format!("foot-{ex}")
}

// ── ドラッグで並び替える（adr/ux/drag-to-reorder-in-record-tab.md）────────────
//
// 掴む / 測る / 端でスクロールする / 畳む は `views::drag` に出してある
// （メニュー編集シートの「選択中」が 3 つ目のハンドルになった時点で共有した）。
// ここに残すのは記録タブ固有のもの — DOM id の作り方と、カードの並びの読み出し。

/// 画面に並んでいるカードの順（その日のぶんだけ）。`core::reorder_logs` に渡す。
///
/// ★ `CardRef.date` で絞るのは、日付を切り替えた直後の 1 tick で `cards` が前日のままでも
/// 別の日の ID が混ざらないようにするため。**ドロップ側と `commit` の 2 か所から呼ぶので
/// 関数にしてある** — 片方だけ絞り方を変えると「`logs` の順 == `cards` の順」という
/// 不変条件が片方の経路でだけ破れる（adr/ux/drag-to-reorder-in-record-tab.md）。
fn card_order(cards: RwSignal<Vec<CardRef>>, date: NaiveDate) -> Vec<ExerciseId> {
    let key = core::date_key(date);
    cards.with_untracked(|cs| cs.iter().filter(|c| c.date == key).map(|c| c.ex).collect())
}

/// 候補リストに並べる上限。
///
/// ★ 増やさない。上にカレンダーが載っているぶん候補は最初から画面外に始まるので、
/// 行が増えるほどスクロール量が伸びる。実測（393×760・4 件）では 1 回スクロールすれば
/// 4 件と「種目を追加」が同時に収まる。4 日サイクルの分割法まではこれで足りる。
const MENU_CANDIDATES: usize = 4;
/// 1 行に出す部位名の数。溢れたら「他」を付ける。
const MENU_GROUP_CAP: usize = 3;
/// 1 行に出す種目名の数。溢れたら「他N種目」を付ける。
const MENU_NAME_CAP: usize = 2;

/// 候補リストの 1 行。**保存したメニューと過去の日で同じ形を使う。**
///
/// **種目名まで出すのが肝。** 「8/5 胸 5種目」だけでは胸の日が 2 つ並んだときに
/// 区別できず、候補をリストにした意味が消える。誤タップは事後の取り消しではなく
/// 選び間違いを起こさせないことで防ぐ。保存したメニューでも同じで、「胸の日」と
/// 「胸の日（軽め）」を名前だけで見分けさせない。
#[derive(Clone, PartialEq)]
struct MenuRow {
    /// 左上。日なら "8/5 (火)"、保存したメニューなら名前。
    title: String,
    /// "胸・腕"
    groups: String,
    /// "ベンチプレス, インクラインダンベルプレス 他3種目"
    names: String,
}

impl MenuRow {
    fn build(db: &Db, title: String, exercises: &[ExerciseId]) -> Self {
        let mut seen: Vec<GroupId> = Vec::new();
        let mut ordered: Vec<(u32, String)> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for id in exercises {
            // core 側で存在を確認済みだが、ここでも落とさず素通しできるようにしておく
            let Some(e) = db.exercise(*id) else { continue };
            names.push(ex_name(e).to_string());
            if seen.contains(&e.group_id) {
                continue;
            }
            seen.push(e.group_id);
            if let Some(g) = db.group(e.group_id) {
                ordered.push((g.order, grp_name(g).to_string()));
            }
        }
        // 部位は Group::order 順に直す。種目の入力順で並べると、同じ部位構成の日でも
        // 行ごとに並びが変わって読み比べられない
        ordered.sort_by_key(|(order, _)| *order);

        let groups = join_capped(
            ordered.iter().map(|(_, n)| n.as_str()),
            ordered.len(),
            MENU_GROUP_CAP,
            "・",
            |_| cur_lang().and_more(),
        );
        let names = join_capped(
            names.iter().map(String::as_str),
            names.len(),
            MENU_NAME_CAP,
            ", ",
            |rest| cur_lang().and_n_more_exercises(rest),
        );
        Self {
            title,
            groups,
            names,
        }
    }
}

/// 空の日に出す候補一式。**2 つの出所を 1 つの `Memo` にまとめる。**
///
/// ★ 別々の `Memo` に割らないこと。「カードが 0 枚」「未来日ではない」の 2 つのガードは
/// どちらの出所にも等しく効かなければならず、分けると片方だけ抜けたときに
/// **未来日に実施済みのデータが生える**（adr/ux/copy-whole-day-menu.md）。
#[derive(Clone, Default, PartialEq)]
struct Candidates {
    /// 保存したトレーニングメニュー。**全件出す**（ユーザーが作ったものを隠さない）。
    routines: Vec<(RoutineId, MenuRow)>,
    /// 直近の記録。最大 [`MENU_CANDIDATES`] 件。
    days: Vec<(NaiveDate, MenuRow)>,
}

/// 先頭 `cap` 件だけ連結し、溢れた分は `overflow` の文言で畳む。
fn join_capped<'a>(
    items: impl Iterator<Item = &'a str>,
    total: usize,
    cap: usize,
    sep: &str,
    overflow: impl Fn(usize) -> String,
) -> String {
    let mut out = items.take(cap).collect::<Vec<_>>().join(sep);
    if total > cap {
        out.push_str(&overflow(total - cap));
    }
    out
}

fn confirm_dom_id(ex: ExerciseId) -> String {
    format!("confirm-{ex}")
}

/// その日・その種目のセット・種目メモ・ラベルを丸ごと差し替える。
///
/// ★ **刈り取りの条件にラベルを足さない。** つまり**ラベルだけのカードは `Db` に
/// 何も作らない**（セットもメモも空なら `remove`）。足すと `dedupe_logs` の
/// `!l.is_empty()` が次回起動で消して「保存と表示が食い違う最悪の形」になり、それを
/// 避けて `ExerciseLog::is_empty` にラベルを入れると逆にゴーストログが永続して
/// **その日が候補リストから永久に外れる**。トレードオフとして、セットを 1 本も
/// 打っていない状態ではリロード・タブ往復・日付移動で「指定なし」に戻る
/// （既存の空カードと同じ階級。adr/ux/label-chips-switch-the-history-and-the-copy.md）。
///
/// ★ **刈り取りの規則は「セットもメモも無ければ落とす」の 1 本。** セットだけで
/// 判定していた形は使えない — 種目メモを打った直後のセット commit（行の ✕、`+ セット`、
/// 他の行の打鍵）でログごと消え、**打った文字が黙って消える**
/// （adr/data-model/notes-on-logs-and-sets.md）。カードの集合は `load_cards` が
/// `session.logs` から引くので、落とすとカードごとこの日から消える。
fn write_log(
    db: &mut Db,
    date: NaiveDate,
    ex: ExerciseId,
    sets: Vec<SetEntry>,
    note: String,
    label: Option<LabelId>,
    is_today: bool,
) {
    let key = core::date_key(date);
    if sets.is_empty() && note.trim().is_empty() {
        if let Some(session) = db.sessions.get_mut(&key) {
            session.logs.retain(|l| l.exercise_id != ex);
        }
    } else {
        let session = db.sessions.entry(key.clone()).or_default();
        match session.logs.iter_mut().find(|l| l.exercise_id == ex) {
            Some(log) => {
                log.sets = sets;
                log.note = note;
                // ★ **無条件代入。** `merge_db` の「空のときだけ埋める」とは規則が
                //   違う — あちらは他人のファイルとの合流で、こちらは目の前の利用者の
                //   選択。`if label.is_some()` にすると `[P]` → `[指定なし]` が `Db` に
                //   届かず、リロードで `[P]` に戻る
                log.label = label;
                // ★ at は当日入力時のみ埋める。過去日バックフィルは None のまま。
                //   ここで now を入れると「最後のトレーニングから」が「たった今」になり
                //   明示要件の出力が嘘になる
                //
                //   ★ **セットが 1 本以上あるときだけ**。メモを打つのはトレーニングでは
                //     ないので、メモだけのログに時刻が入ると「その日に実施した」証拠を
                //     持ってしまう（adr/data-model/at-optional-same-day-only.md）。
                //     旧実装はセットが空なら削除枝に入っていたのでこの判定が要らなかった
                //
                //   ★ **セットが無くなったら時刻を落とす。** 押すだけでは足りない。
                //     セットを打った（`at` が入った）あとに行を全部消すとメモだけのログが
                //     残るので、**書いた時点の時刻が「実施した証拠」として居座る**。
                //     `export_tsv` はセット無しのログにも「時刻」列を書くので、
                //     やっていないトレーニングの実施時刻が書き出しに出る。
                //     コピーがメモを運ぶようになって初めて届く経路になった
                //     （adr/ux/copy-carries-the-notes.md）
                if log.sets.is_empty() {
                    log.at = None;
                } else if is_today {
                    log.at = Some(now_ms());
                }
            }
            None => {
                let at = (is_today && !sets.is_empty()).then(now_ms);
                session.logs.push(ExerciseLog {
                    exercise_id: ex,
                    sets,
                    at,
                    note,
                    label,
                });
            }
        }
    }
    // ログも体重もメモも無くなった日は残さない（過去日を閲覧しただけで実施日にしない）
    if db.sessions.get(&key).is_some_and(|s| s.is_empty()) {
        db.sessions.remove(&key);
    }
}

#[component]
pub fn DayEditor() -> impl IntoView {
    let db = use_db();
    let dates = use_dates();

    let cards: RwSignal<Vec<CardRef>> = RwSignal::new(Vec::new());
    // カードのドラッグ。全カードが押しのけ量を読むので `DayEditor` が持つ。
    // 長押し待ちは所有者を持たない `PRESS`（module 冒頭）に置く。
    let card_drag: RwSignal<Option<Drag>> = RwSignal::new(None);

    // ★ この画面は `mod.rs` の `match tab.get()` の枝なので、**タブを切り替えると
    //   ここごと破棄される**。ドラッグや長押しの途中で切り替えると、生き残った
    //   タイマーと rAF ループが破棄済みの `card_drag` を触って panic する
    //   （wasm では unreachable = アプリが死ぬ）。畳んでから消える。
    //   `EDGE_SCROLLING` を下ろし忘れると再入防止のフラグが立ちっぱなしになり、
    //   戻ってきても自動スクロールが二度と動かない
    on_cleanup(|| {
        end_press();
        EDGE_SCROLLING.set(false);
    });
    let sheet = RwSignal::new(false);
    // 「種目を追加」シートで開いている部位。**同時に開くのは 1 つ**
    // （adr/ux/record-add-sheet-groups-as-single-open-accordion.md）。
    //
    // ★ **`OpenGroupCtx` を共有しない。** あれはアプリ全体で 1 本の signal なので、
    //   ここで開いた部位が設定タブの種目一覧にも漏れる（逆も同じ）。
    //   `views::routine` の `open_groups` がまったく同じ理由でローカルに持っている。
    // ★ **`Option` にして排他にする。** メニュー編集シートの `Vec`（複数開ける）は
    //   継がない。あちらは 1 本組む間に胸と脚を行き来する画面だが、こちらは
    //   **1 種目を出して閉じる**画面で、往復しない。
    // ★ 開くたびに `None` へ倒すので（下の `open_sheet`）、`OpenGroupCtx` のような
    //   「タブを跨いで保つ」寿命も永続化も要らない。
    let open_group: RwSignal<Option<GroupId>> = RwSignal::new(None);

    // ★ シートを開く唯一の経路。ここで畳むことで「開くたびに全部閉じている」を構造で
    //   保証する。`on_close` 側に置いても ✕ / Esc / 背景タップ / `pick()` の全経路は
    //   通るが、`.sheet` の退場 0.22s（`public/styles.css` の `.sheet`）の間もシートは
    //   見えていて、高さが中身なので**開いていた部位が畳まれて上端が落ちるのが見える**。
    let open_sheet = move |_| {
        open_group.set(None);
        sheet.set(true);
    };

    // カードを Db から引き直す。
    // db は untracked で読む（1 文字打つたびにカードが作り直されるのを防ぐ）。
    // メニューを丸ごとコピーした直後にも呼ぶので、Effect の外から使える形にしてある
    let load_cards = move |date: NaiveDate| {
        let key = core::date_key(date);
        let ids = db.with_untracked(|d| {
            d.sessions
                .get(&key)
                .map(|s| s.logs.iter().map(|l| l.exercise_id).collect::<Vec<_>>())
                .unwrap_or_default()
        });
        cards.set(
            ids.into_iter()
                .map(|ex| CardRef {
                    date: key.clone(),
                    ex,
                })
                .collect(),
        );
    };

    // 日付が変わったら引き直す。追跡するのは selected だけ
    Effect::new(move |_| load_cards(dates.selected.get()));

    // 日ヘッダに出す開始–終了。**セットの `at` だけ**を見る（`core::day_span` の doc）。
    // 打鍵ごとに選択日の 1 セッション分を走査する（`history` / `show_copy` と同級）。
    let span = Memo::new(move |_| {
        db.with(|d| {
            d.sessions
                .get(&core::date_key(dates.selected.get()))
                .and_then(core::day_span)
        })
    });

    // ★ ヒーローと部位チップは「今日を始める前」の間隔を出す。
    //   今日のセッションを外した snapshot に core の関数をそのまま当てることで、
    //   1 セット入れた瞬間に「たった今」へ化けて意味を失うのを防ぐ。
    //   Memo なので今日のキー入力では下流が再評価されない。
    //
    //   この snapshot は今日のキーを持たないので、見つかるセッションは必ず昨日以前になる。
    //   つまり `Elapsed::days()` は常に 1 以上で、ヒーローもチップもローカル暦の日数で
    //   表示される（`humanize` の時刻粒度の分岐はここからは踏まない）。adr/data-model/elapsed-in-local-calendar-days.md 参照。
    let before_today = Memo::new(move |_| {
        let today = dates.today.get();
        db.with(|d| {
            let mut snapshot = d.clone();
            snapshot.sessions.remove(&core::date_key(today));
            snapshot
        })
    });

    let elapsed = Memo::new(move |_| {
        let today = dates.today.get();
        before_today.with(|snapshot| core::elapsed_since_last(snapshot, now_ms(), today))
    });

    // 部位チップ 1 個ぶんのデータ。
    type Chip = (String, Option<crate::core::Elapsed>);

    let all_chips = Memo::new(move |_| {
        let today = dates.today.get();
        before_today.with(|snapshot| {
            let by_group = core::elapsed_by_group(snapshot, now_ms(), today);
            let mut groups = snapshot.groups.clone();
            groups.sort_by_key(|g| g.order);
            groups
                .into_iter()
                .map(|g| {
                    let e = by_group.get(&g.id).copied();
                    (grp_name(&g).to_string(), e) as Chip
                })
                .collect::<Vec<_>>()
        })
    });

    let pick = move |ex: ExerciseId| {
        sheet.set(false);
        let date = core::date_key(dates.selected.get_untracked());
        let exists = cards.with_untracked(|cs| cs.iter().any(|c| c.ex == ex));
        if !exists {
            cards.update(|cs| cs.push(CardRef { date, ex }));
        }
        // 既にあるなら新規カードを作らず既存カードへスクロールする
        scroll_to_id(card_dom_id(ex));
    };

    // 「メニューから始める」の候補。保存したメニューと直近の記録の 2 つの出所を持つ。
    //
    // カードがある日は候補を出さないので、履歴を走査せず即座に抜ける。セットの数値は
    // 1 文字ごとに commit するため、ここを通さないと打鍵のたびに `recent_menus` が走る。
    //
    // ★ 逆に**空の日では短絡しない**（`cards` が空なので下へ素通りする）。空の日の
    //   体重・メモ入力では毎文字 db を読み直すままで、そこは守っていない。候補は数件・
    //   走査も 180 日で打ち切られるので実測では問題にならないが、取り違えないこと。
    let candidates = Memo::new(move |_| {
        if !cards.get().is_empty() {
            return Candidates::default();
        }
        let before = dates.selected.get();
        // ★ 未来日には出さない。まだやっていないトレーニングが「実施済み」として
        //   カレンダーのドット・月フッタ・グラフに乗ってしまう。
        //   **保存したメニューにも同じく効く**（同じ Memo に入れてあるのはこのため）
        if before > dates.today.get() {
            return Candidates::default();
        }
        db.with(|d| Candidates {
            routines: core::usable_routines(d)
                .into_iter()
                .map(|c| {
                    let title = if c.name.trim().is_empty() {
                        t().day.unnamed.to_string()
                    } else {
                        c.name
                    };
                    (c.id, MenuRow::build(d, title, &c.exercises))
                })
                .collect(),
            days: core::recent_menus(d, before, MENU_CANDIDATES)
                .into_iter()
                .map(|c| {
                    (
                        c.date,
                        MenuRow::build(d, fmt_date(c.date, cur_lang()), &c.exercises),
                    )
                })
                .collect(),
        })
    });

    let copy_menu = move |from: NaiveDate| {
        let to = dates.selected.get_untracked();
        // ★ commit() と同じ式にする。is_past_edit() は tracked な signal を読むので
        //   クリックハンドラの中では使わない
        let is_today = to == dates.today.get_untracked();
        let at = is_today.then(now_ms);
        let mut copied = Vec::new();
        db.update(|d| copied = core::copy_day(d, from, to, at));
        // 二重タップや別候補の連打で何も起きなかったときは画面も動かさない
        if copied.is_empty() {
            return;
        }
        load_cards(to);
        // pick() と同じ。トレ中の視点を先頭種目に合わせる
        scroll_to_id(card_dom_id(copied[0]));
    };

    // 保存したメニューを展開する。セットは**種目ごとの直近の記録**から入る。
    let start_routine = move |id: RoutineId| {
        let to = dates.selected.get_untracked();
        let is_today = to == dates.today.get_untracked();
        let at = is_today.then(now_ms);
        let mut opened = Vec::new();
        db.update(|d| opened = core::apply_routine(d, id, to, at));
        if opened.is_empty() {
            return;
        }
        // ★ **`load_cards(to)` を呼んではいけない。** あちらは `session.logs` から
        //   カードを組み直すので、**履歴がまだ無い種目の空カードが全部消える**
        //   （セットが空のログは書かない仕様なので `logs` に現れない）。
        //   `apply_routine` の返り値がそのまま「その日に出すべきカード」。
        let date = core::date_key(to);
        cards.set(
            opened
                .iter()
                .map(|ex| CardRef {
                    date: date.clone(),
                    ex: *ex,
                })
                .collect(),
        );
        scroll_to_id(card_dom_id(opened[0]));
    };

    view! {
            <section class="day" data-testid="screen-day">
                // ★ 経過と部位チップは常時 1 行。カレンダーのドットは「いつやったか」しか
                //   示さないので、「どの部位が空いているか」はここでしか読めない
                <div class="hero" data-testid="hero">
                    // ラベルと値を分けて持つ（値だけを読めるようにしておく）
                    <span class="hero-elapsed">
                        {t().day.since_last}
                        <b data-testid="elapsed">
                            {move || {
                                elapsed.get().map_or_else(|| "—".to_string(), |e| core::humanize(e, cur_lang()))
                            }}
                        </b>
                    </span>
                    <div class="chips" data-testid="group-chips">
                        {move || {
                            all_chips
                                .get()
                                .into_iter()
                                .map(|(name, e)| {
                                    let label = e
                                        .map_or_else(|| "—".to_string(), |e| core::short_elapsed(e, cur_lang()));
                                    view! {
                                        <span
                                            class="chip"
                                            data-recency=core::recency_class(e)
                                            data-testid="group-chip"
                                        >
                                            <b>{name}</b>
                                            <i>{label}</i>
                                        </span>
                                    }
                                })
                                .collect::<Vec<_>>()
                        }}
                    </div>
                </div>

                <header class="day-head" class:past=move || dates.is_past_edit()>
    // ★ h1 ではなく h2。記録タブは 1 画面にカレンダーと選択日の入力欄が縦に並ぶので
    // （adr/ux/record-tab-calendar-with-day-editor.md）、h1 は上のカレンダーの月見出しが持つ。両方を h1 にすると
    // 見出しの階層が 1 画面に 2 本立ち、支援技術のアウトラインで前後関係が読めなくなる
    <h2 data-testid="today-date">{move || fmt_date(dates.selected.get(), cur_lang())}</h2>
                    {move || {
                        span.get().map(|(s, e)| {
                            view! {
                                <span class="day-span" data-testid="day-span">
                                    {span_text(s, e)}
                                </span>
                            }
                        })
                    }}
                    {move || {
                        if dates.is_past_edit() {
                            view! {
                                <button
                                    class="link-btn"
                                    data-testid="back-to-today"
                                    on:click=move |_| dates.back_to_today()
                                >
                                    {t().day.back_to_today}
                                </button>
                            }
                                .into_any()
                        } else {
                            view! { <span class="badge">{t().day.today_badge}</span> }.into_any()
                        }
                    }}
                </header>

                {move || {
                    dates
                        .is_past_edit()
                        .then(|| {
                            view! {
                                <p class="past-banner" data-testid="past-banner">
                                    {move || cur_lang().editing_day(&fmt_date(dates.selected.get(), cur_lang()))}
                                </p>
                            }
                        })
                }}

                // 体重・体調メモ。日付が変わったら初期値ごと作り直す
                {move || {
                    let _ = dates.selected.get();
                    view! { <ConditionRow /> }
                }}

                <div
                    class="cards"
                    data-dragging=move || card_drag.with(|d| d.is_some().then_some("true"))
                >
                    <For
                        each=move || cards.get()
                        key=|c| (c.date.clone(), c.ex)
                        children=move |c| {
                            view! {
                                <ExerciseCard ex=c.ex cards=cards card_drag=card_drag />
                            }
                        }
                    />
                </div>

                // ★ 空の日にしか出さない。カードが 1 枚でもある状態でコピーすると
                //   <For> がカードを使い回して入力欄が古いまま残り、次の 1 打鍵の
                //   commit() がコピー結果を上書きして消す。表示条件は見た目の話ではない
                {move || {
                    let c = candidates.get();
                    if c.routines.is_empty() && c.days.is_empty() {
                        return None;
                    }
                    // ★ メニューが 1 本も無い人の画面は**今までと 1 文字も変えない**。
                    //   見出しを 2 つに割るのは、並ぶ出所が実際に 2 つあるときだけ
                    let split = !c.routines.is_empty();
                    Some(
                        view! {
                            <section class="menu-copy" data-testid="menu-copy">
                                {split
                                    .then(|| {
                                        view! {
                                            <h3 class="menu-copy-label">{t().day.menu_heading}</h3>
                                        }
                                    })}
                                {c
                                    .routines
                                    .into_iter()
                                    .map(|(id, r)| {
                                        view! {
                                            <button
                                                class="menu-cand"
                                                data-testid="routine-candidate"
                                                on:click=move |_| start_routine(id)
                                            >
                                                <span class="cand-head">
                                                    <b>{r.title}</b>
                                                    <i>{r.groups}</i>
                                                </span>
                                                <span class="cand-names">{r.names}</span>
                                            </button>
                                        }
                                    })
                                    .collect::<Vec<_>>()}
                                {(!c.days.is_empty())
                                    .then(|| {
                                        view! {
                                            <h3 class="menu-copy-label">
                                                {if split { t().day.from_recent } else { t().day.from_last_menu }}
                                            </h3>
                                        }
                                    })}
                                {c
                                    .days
                                    .into_iter()
                                    .map(|(from, r)| {
                                        view! {
                                            <button
                                                class="menu-cand"
                                                data-testid="menu-candidate"
                                                on:click=move |_| copy_menu(from)
                                            >
                                                <span class="cand-head">
                                                    <b>{r.title}</b>
                                                    <i>{r.groups}</i>
                                                </span>
                                                <span class="cand-names">{r.names}</span>
                                            </button>
                                        }
                                    })
                                    .collect::<Vec<_>>()}
                            </section>
                        },
                    )
                }}

                <div class="add-wrap">
                    <button
                        class="primary"
                        data-testid="add-exercise"
                        on:click=open_sheet
                    >
                        {t().day.add_exercise}
                    </button>
                </div>

                <Sheet
                    open=sheet
                    on_close=Callback::new(move |_| sheet.set(false))
                    title=t().day.add_exercise.to_string()
                    testid="add-sheet"
                    close_testid="add-sheet-close"
                >
                    // 部位ごとの種目ピッカー。押すとその部位だけが開く。
                    //
                    // ★ **折りたたむ。既定は全部閉。同時に開くのは 1 つ。**
                    //   平坦に並べると 6 部位 28 種目のボタンが一度に出て、目当てを目で
                    //   探すことになり、**同じ種目でも毎回違う位置に出る**。閉じた 6 行なら
                    //   位置が固定され、手が場所を覚える
                    //   （adr/ux/record-add-sheet-groups-as-single-open-accordion.md）。
                    // ★ 見た目とフックは `.fold-group` でメニュー編集シートと共有し、
                    //   **開ける数だけが違う**。`views::settings` の `GroupBlock` を
                    //   再利用しないのは、あれが private な `Editor` enum を prop に取って
                    //   いて部位を改名する鉛筆まで付いてくるから。
                    {move || {
                        db.with(|d| {
                            let mut groups = d.groups.clone();
                            groups.sort_by_key(|g| g.order);
                            groups
                                .into_iter()
                                .filter_map(|g| {
                                    let gid = g.id;
                                    let mut exercises: Vec<_> = d
                                        .exercises
                                        .iter()
                                        .filter(|e| e.group_id == gid && !e.archived)
                                        .cloned()
                                        .collect();
                                    exercises.sort_by_key(|e| e.order);
                                    // ★ **中身が 0 の部位は出さない。** 平坦だった頃は空の
                                    //   見出しが 1 行出るだけだったが、畳むと「押しても何も
                                    //   開かない 52px の的」になる。設定タブが 0 件でも
                                    //   ヘッダを出すのは中に「＋ 種目を追加」があるからで、
                                    //   このシートには開いて出せるものが 1 つも無い
                                    if exercises.is_empty() {
                                        return None;
                                    }
                                    let count = exercises.len();
                                    // ★ `open_group` を読むのは**この内側の closure だけ**に
                                    //   する。外側（`db.with(..)` のブロック）で読むと、
                                    //   1 部位開くたびにピッカー全体が作り直される。
                                    // ★ `Memo` にしないのは、この外側の closure が `db` を
                                    //   購読していて**セットを 1 文字打つたびに作り直される**
                                    //   ため（`views::settings` の `GroupBlock` は長寿命の
                                    //   コンポーネントなので `Memo` が効く）
                                    let open = move || open_group.get() == Some(gid);
                                    Some(
                                        view! {
                                            <section class="fold-group" data-testid="pick-group">
                                                // ★ **`<h3>` は残す。** ここは畳む前から部位の
                                                //   見出しで、`<button>` に置き換えると部位ぶんの
                                                //   見出しが a11y ツリーから消える。`<button>` は
                                                //   phrasing content なので `<h3>` の中に置けて、
                                                //   WAI-ARIA APG のアコーディオンも
                                                //   「見出し > ボタン」を求めている
                                                <h3>
                                                    <button
                                                        class="grp-toggle"
                                                        data-testid="pick-group-toggle"
                                                        aria-expanded=move || {
                                                            if open() { "true" } else { "false" }
                                                        }
                                                        on:click=move |_| {
                                                            open_group
                                                                .update(|o| {
                                                                    *o = (*o != Some(gid)).then_some(gid)
                                                                });
                                                        }
                                                    >
                                                        // 開いた状態は CSS で 90 度回す
                                                        // （chevron-down を別に持たない）
                                                        {icon(icon::CHEVRON_RIGHT)}
                                                        <span
                                                            class="dot"
                                                            style=format!("--dot:{}", g.color)
                                                        ></span>
                                                        <span
                                                            class="grp-name"
                                                            data-testid="pick-group-name"
                                                        >
                                                            {grp_name(&g).to_string()}
                                                        </span>
                                                        <span class="grp-count muted">
                                                            {cur_lang().n_exercises(count)}
                                                        </span>
                                                    </button>
                                                </h3>
                                                {move || {
                                                    open()
                                                        .then(|| {
                                                            let list = exercises.clone();
                                                            view! {
                                                                <div class="pick-list">
                                                                    {list
                                                                        .into_iter()
                                                                        .map(|e| {
                                                                            let id = e.id;
                                                                            view! {
                                                                                <button
                                                                                    class="pick"
                                                                                    // ★ 追跡する（`with_untracked` にしない）。
                                                                                    //   シートは常時マウントなので、開いた瞬間に
                                                                                    //   作り直されることを当てにできない
                                                                                    class:added=move || {
                                                                                        cards.with(|cs| cs.iter().any(|c| c.ex == id))
                                                                                    }
                                                                                    data-testid="pick-exercise"
                                                                                    on:click=move |_| pick(id)
                                                                                >
                                                                                    {ex_name(&e).to_string()}
                                                                                </button>
                                                                            }
                                                                        })
                                                                        .collect::<Vec<_>>()}
                                                                </div>
                                                            }
                                                        })
                                                }}
                                            </section>
                                        },
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                    }}
                </Sheet>
            </section>
        }
}

/// 体重・体調メモの折りたたみ 1 行。
#[component]
fn ConditionRow() -> impl IntoView {
    let db = use_db();
    let dates = use_dates();
    let kb = use_kb();

    let date_key = core::date_key(dates.selected.get_untracked());
    let (weight0, note0) = db.with_untracked(|d| {
        d.sessions
            .get(&date_key)
            .map(|s| {
                (
                    s.body_weight.map(fmt_weight).unwrap_or_default(),
                    s.note.clone(),
                )
            })
            .unwrap_or_default()
    });

    let open = RwSignal::new(!weight0.is_empty() || !note0.is_empty());
    let weight = RwSignal::new(weight0.clone());
    let note = RwSignal::new(note0.clone());

    // このコンポーネントは日付が変わるたび作り直されるので、キーはその都度引き直せばよい
    // （`String` を capture すると commit が Copy でなくなり view! の FnMut 要件に落ちる）
    let commit = move || {
        let body_weight = weight.with_untracked(|w| {
            w.trim()
                .replace(',', ".")
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
        });
        let text = note.get_untracked();
        let key = core::date_key(dates.selected.get_untracked());
        db.update(move |d| {
            {
                let session = d.sessions.entry(key.clone()).or_default();
                session.body_weight = body_weight;
                session.note = text;
            }
            if d.sessions.get(&key).is_some_and(|s| s.is_empty()) {
                d.sessions.remove(&key);
            }
        });
    };

    view! {
        <div class="condition" data-testid="condition">
            <button
                class="link-btn cond-toggle"
                data-testid="condition-toggle"
                on:click=move |_| open.update(|o| *o = !*o)
            >
                {move || if open.get() { t().day.condition_close } else { t().day.condition_open }}
            </button>
            {move || {
                open
                    .get()
                    .then(|| {
                        view! {
                            <div class="cond-fields">
                                <label>
                                    {t().day.body_weight}
                                    <input
                                        type="text"
                                        inputmode="decimal"
                                        pattern="[0-9]*([.,][0-9]*)?"
                                        value=weight0.clone()
                                        data-testid="body-weight"
                                        on:focusin=move |_| kb_focus(kb)
                                        on:focusout=move |_| kb_blur(kb)
                                        on:input=move |ev| {
                                            weight.set(event_target_value(&ev));
                                            commit();
                                        }
                                    />
                                    <span class="unit">"kg"</span>
                                </label>
                                <label class="note">
                                    {t().day.note}
                                    <input
                                        type="text"
                                        value=note0.clone()
                                        data-testid="condition-note"
                                        on:focusin=move |_| kb_focus(kb)
                                        on:focusout=move |_| kb_blur(kb)
                                        on:input=move |ev| {
                                            note.set(event_target_value(&ev));
                                            commit();
                                        }
                                    />
                                </label>
                            </div>
                        }
                    })
            }}
        </div>
    }
}

#[component]
fn ExerciseCard(
    ex: ExerciseId,
    cards: RwSignal<Vec<CardRef>>,
    card_drag: RwSignal<Option<Drag>>,
) -> impl IntoView {
    let db = use_db();
    let dates = use_dates();
    let kb = use_kb();
    // ドロップの段を 1 つ足すときの落とし幅（%）
    let drop_pct = use_drop_pct();
    let history_count = use_history_count();

    // 有酸素のカードか。**種目の部位が「有酸素」かどうかだけで決める**（種目に種類を
    // 持たせない。adr/data-model/metric-is-a-view-setting.md）。カードを作った時点で
    // 決め、タブを往復すれば追いつく（部位の付け替えは設定タブでしか起きない）。
    let is_cardio =
        db.with_untracked(|d| d.exercise(ex).is_some_and(|e| e.group_id == CARDIO_GROUP));
    let fields = crate::presets::cardio_fields(ex);

    // このカードの選択日が今日か。`commit`（保存の `at`）とセット行の `on:input`
    // （`stamp_set_at` の分岐）が同じ 1 本を見る（adr/data-model/set-at-typed-today-only.md）。
    let is_today = move || dates.selected.get_untracked() == dates.today.get_untracked();

    // Memo にするのは「値が変わったときだけ」下流を再描画させるため。
    // 素の closure だと db が動くたびに構造ごと作り直され、入力中の文字列が消える
    let name = Memo::new(move |_| {
        db.with(|d| d.exercise(ex).map(|e| ex_name(e).to_string()))
            .unwrap_or_else(|| t().day.deleted_exercise.to_string())
    });
    let group_name = Memo::new(move |_| {
        db.with(|d| {
            d.exercise(ex)
                .and_then(|e| d.group(e.group_id))
                .map(grp_name)
                .map(str::to_string)
        })
        .unwrap_or_default()
    });

    // 種目カードに出す過去の記録。**新しい順で、先頭が「前回」。**
    // 件数は利用者の表示設定（既定 1 = 従来どおり前回だけ）。
    //
    // ★ **「前回」1 件しか見ない判断は必ず `first()` を通す**（`show_copy` /
    //   `uses_weight` / `copy_last`）。`iter()` を回すと**表示件数という表示設定が、
    //   コピーの中身と「重量未入力」の出方まで変えてしまう** — 加重懸垂を 3 週間前に
    //   1 度だけやった人が、件数を 3 にした途端に自重懸垂の全行へ警告が出る。
    //   件数が 0 にならないこと（`core::history_count` の不変条件）がこの式の前提
    // ── ラベル（adr/ux/label-chips-switch-the-history-and-the-copy.md）───────
    //
    // ★ **`labels` Memo を 1 本にして、行の中で `db` を読まない。** チップ行・履歴行の
    //   ラベル名解決・`has_labels` の 3 つが全部これから引く。行の中で
    //   `db.with(|d| d.exercise(ex)…)` と書くと**そのクロージャが `db` を購読**し、
    //   どのカードの 1 打鍵でも全カードの履歴行が作り直される（`pins` / `interval` の
    //   Memo と同じ理由）。
    let labels = Memo::new(move |_| {
        db.with(|d| d.exercise(ex).map(|e| e.labels.clone()).unwrap_or_default())
    });
    // ★ `data-labels` 属性の有無と `<span class="label">` の描画は**必ずこの 1 本から
    //   出す**。subgrid 軸には implicit track が無いので、3 トラックの親に 4 セル入れると
    //   4 個目が次の行へ落ち、4 トラックに 3 セルだと `.metric` が `1fr` 列に座る。
    let has_labels = Memo::new(move |_| labels.with(|ls| !ls.is_empty()));

    // 選択中のラベル。**真実源は `ExerciseLog.label`**（ログが存在するときは常に）で、
    // ここはその写し。`initial` / `note0` / `pins0` / `interval0` と同じパターンで
    // 今日のログから初期化する。
    let label_sel: RwSignal<Option<LabelId>> = RwSignal::new(db.with_untracked(|d| {
        d.sessions
            .get(&core::date_key(dates.selected.get_untracked()))
            .and_then(|s| s.log_of(ex))
            .and_then(|l| l.label)
    }));

    // 履歴を引くときの絞り込み。
    //
    // ★ **削除済みラベルの門番。** 今日 `[P]` で記録 → 設定で `P` を削除 → 記録タブへ
    //   戻ると `label_sel = Some(削除済み)` になり、セットがあるのに「記録なし」で
    //   どのチップも点灯しない。`labels` に無ければ `Any` として引き、「指定なし」を
    //   点灯させる。**`Db` の値は触らない**（「dangling は残す」方針と両立）。
    let filter = Memo::new(move |_| match label_sel.get() {
        Some(id) if labels.with(|ls| ls.iter().any(|l| l.id == id)) => core::LabelFilter::Only(id),
        _ => core::LabelFilter::Any,
    });

    let history = Memo::new(move |_| {
        let before = dates.selected.get();
        let n = history_count.get();
        // ★ `label_sel` を**追跡させる**（`get_untracked` にするとチップを押しても
        //   切り替わらない）。`filter` Memo 経由で購読している
        let f = filter.get();
        db.with(|d| {
            core::last_logs_before_with(d, ex, before, n, f)
                .into_iter()
                .map(|(date, l)| (date, l.clone()))
                .collect::<Vec<_>>()
        })
    });

    // ★「前回をコピー」はその種目の今日のセットが空のときだけ出す。
    //   これで「置換か追記か」の曖昧さ・誤タップで入力済みセットを消す事故・undo の
    //   必要性がまとめて消える
    let show_copy = Memo::new(move |_| {
        let key = core::date_key(dates.selected.get());
        history.with(|h| !h.is_empty())
            && db.with(|d| {
                d.sessions
                    .get(&key)
                    .and_then(|s| s.log_of(ex))
                    .is_none_or(|l| l.sets.is_empty())
            })
    });

    let (initial, note0): (Vec<Row>, String) = db.with_untracked(|d| {
        d.sessions
            .get(&core::date_key(dates.selected.get_untracked()))
            .and_then(|s| s.log_of(ex))
            .map(|l| {
                let rows: Vec<Row> = l
                    .sets
                    .iter()
                    .enumerate()
                    .map(|(i, s)| Row::from_set(i as u32, s, fields))
                    .collect();
                (rows, l.note.clone())
            })
            .unwrap_or_default()
    });
    let next_key = RwSignal::new(initial.len() as u32 + 1);
    let rows = RwSignal::new(if initial.is_empty() {
        vec![Row::blank(0)]
    } else {
        initial
    });
    // その日のその種目のメモ。
    let ex_note = RwSignal::new(note0);
    // ★ 種目メモの入力欄。**開いているときの `value=` は初期値を 1 度読むだけ**で、
    //   あの閉包が追跡するのは `note_open` だけ（開いている枝は `get_untracked`）。
    //   つまり `copy_last` が signal を書いても**開いている入力欄は古いまま残り**、
    //   次の 1 打鍵の `on:input` が DOM 側の古い値で上書きしてコピーしたメモを消す。
    //   セット行は `copy_last` が新しいキーを振るので `<For>` が DOM ごと作り直し、
    //   同じ問題が起きない — 種目メモだけがキーを持たないので取り残される。
    //   閉じているあいだは薄字側が `ex_note.get()` を追跡しているので自動で追いつく
    let ex_note_ref = NodeRef::<leptos::html::Input>::new();

    // 「+ セット」で足した行。この行の回数欄へフォーカスを移したら None に戻す。
    let focus_key: RwSignal<Option<u32>> = RwSignal::new(None);
    // セット行のドラッグ。カードの中で閉じるので `ExerciseCard` が持つ。
    let row_drag: RwSignal<Option<Drag>> = RwSignal::new(None);
    // この種目をこの日から外す確認を出しているか。
    let confirm_close = RwSignal::new(false);
    // メモ欄（種目メモ + 全セット行のメモ）を開いているか。
    //
    // ★ **既定は常に閉。`ConditionRow` の「値があれば最初から開く」は継がない。**
    //   あちらが自動で開くのは、閉じているとき値がまったく見えないから。こちらは
    //   閉じたまま薄字で読めるので、その必要が消えている。継ぐと、一度メモを書いた種目が
    //   永久に入力欄 N+1 本ぶん高いカードになり（3 セットで約 200px）、それが日をまたいで
    //   復活する。コンディションは 1 日 1 個、種目カードは 1 日 5〜8 個なので効き方が違う。
    //
    // ★ `storage::UiState` に入れない。あのキーの前提は「`Db` を参照しないフラグ」で、
    //   種目ごとの開閉は `ExerciseId` の集合 = `Db` 参照になり、種目を消すと dangling する。
    //   リロードで閉じるのは仕様（薄字が残るので情報は失われない）。
    //   adr/ux/exercise-and-set-notes-behind-one-toggle.md
    let note_open = RwSignal::new(false);

    // ── マシンのピン（adr/ux/machine-pins-on-the-exercise.md）───────────────────
    //
    // ★ **種目に紐づく永続設定**なので `db.exercises` から読む（セット行と種目メモが
    //   「その日のログ」から読むのと対照）。日を切り替えても同じ値が出る。
    //
    // ★ 編集中はローカル signal に持つ。`db` を直接読む生クロージャで入力欄を作ると、
    //   1 文字打つたびに構造ごと作り直されて**入力中の文字が消える**（`rows` と同じ）。
    let pins0: Vec<String> =
        db.with_untracked(|d| d.exercise(ex).map(|e| e.pins.clone()).unwrap_or_default());
    let next_pin_key = RwSignal::new(pins0.len() as u32);
    let pin_rows = RwSignal::new(
        pins0
            .into_iter()
            .enumerate()
            .map(|(i, value)| PinRow {
                key: i as u32,
                value,
            })
            .collect::<Vec<_>>(),
    );
    // 閉じているときに薄字で出す値。**保存済みのものだけ**なので `db` から引く
    // （編集中の空チップや入力途中の文字を静止表示に漏らさない）。
    let pins =
        Memo::new(move |_| db.with(|d| d.exercise(ex).map(|e| e.pins.clone()).unwrap_or_default()));

    // ── インターバル（adr/ux/interval-seconds-on-the-exercise.md）────────────────
    //
    // ★ ピンとまったく同じ持ち方。**種目に紐づく永続設定**なので `db.exercises` から
    //   読み、編集中はローカル signal に文字列で持つ（`u32` では空欄が表現できず、
    //   `db` を直接読む生クロージャでは 1 文字打つたびに入力中の文字が消える）。
    let interval0: String = db.with_untracked(|d| {
        d.exercise(ex)
            .and_then(|e| e.interval_sec)
            .map(|s| s.to_string())
            .unwrap_or_default()
    });
    let interval_text = RwSignal::new(interval0);
    // 閉じているときに薄字で出す値。**保存済みのものだけ**なので `db` から引く
    let interval = Memo::new(move |_| db.with(|d| d.exercise(ex).and_then(|e| e.interval_sec)));

    // ── ± ボタンの幅（adr/ux/tap-clears-the-number-and-steps-above-the-field.md）──
    //
    // ★ 重量は種目の幅が勝ち、空なら全体（`weight_steps_for`）。回数は全体だけ。
    //   どちらも `Memo` にして、設定や種目の編集が閉じた後も箱が追従するようにする。
    let steps = use_steps();
    let weight_steps = Memo::new(move |_| {
        steps.with(|s| db.with(|d| core::weight_steps_for(d.exercise(ex), &s.weight)))
    });
    let reps_steps = Memo::new(move |_| {
        steps.with(|s| {
            core::active_steps(&s.reps)
                .into_iter()
                .map(|r| r as f32)
                .collect::<Vec<f32>>()
        })
    });
    let side = Memo::new(move |_| steps.with(|s| s.side));

    // ★ この種目が普段「重量を使う」種目かを**実データから**判定する。
    //
    // 旧実装は `Kind::Weighted` で判定していたが `Kind` は無くなった。単に
    // 判定を消すわけにいかないのは、新しい指標が「重量が空 = 重量 1」だから。
    // ベンチプレスで重量を入れ忘れると 600 が黙って 10 になり、グラフが崩れても
    // 気づく手掛かりが無い。逆に全種目で警告を出すと懸垂 12 回の毎行に
    // 「重量未入力」が出て邪魔になる。
    //
    // 前回ログか、この日の他の行に重量が入っていれば「重量を使う種目」とみなす。
    //
    // ★ **ラベルで絞らない。** 「この種目は重量を使うか」は**種目の性質**で
    //   モードの性質ではないので、`history`（絞り込み後）ではなく無絞りの
    //   `core::last_log_before` を専用に引く。絞ると `[S]` に切り替えたとたんに
    //   「重量未入力」の警告が出入りする
    //   （adr/ux/past-records-by-date-with-a-count-setting.md
    //   「表示設定は表示だけを変える」を、ラベルにも降ろしたもの）。
    //   ★ `first()` だけを見る規則もそのまま（`last_log_before` が「前回 1 件」）
    let last_unfiltered_uses_weight = Memo::new(move |_| {
        let before = dates.selected.get();
        db.with(|d| {
            core::last_log_before(d, ex, before)
                .is_some_and(|(_, log)| log.sets.iter().any(|s| s.weight > 0.0))
        })
    });
    let uses_weight = Memo::new(move |_| {
        last_unfiltered_uses_weight.get()
            || rows.with(|rs| rs.iter().any(|r| parse_weight(&r.weight) > 0.0))
    });

    let commit = move || {
        let sets: Vec<SetEntry> = rows.with_untracked(|rs| {
            rs.iter()
                .filter_map(|r| {
                    // ★ 有酸素の行: 全欄空なら保存しない（筋トレの「回数が空なら保存しない」
                    //   と同じ）。`weight` / `reps` は 0 に固定する
                    if is_cardio {
                        let cardio = core::cardio_from_texts(fields, &r.cf, &r.base)?;
                        return Some(SetEntry {
                            weight: 0.0,
                            reps: 0,
                            note: r.note.clone(),
                            drops: Vec::new(),
                            at: r.at,
                            cardio: Some(cardio),
                        });
                    }
                    // 空行が 0×0 として保存されコピーで複製され続けるのを防ぐ。
                    // ★ メモだけの行もここで落ちる。通すと 0×0 のゴーストセットが
                    //   生まれて指標・カレンダーのドット・コピーが全部汚染される
                    //   （adr/ux/text-input-not-number.md が潰した経路の復活）。
                    //   セットに紐付かないメモの置き場所は種目メモとして用意してあり、
                    //   落ちることは行内の `.warn` で見せる（note_orphan）
                    let reps = parse_reps(&r.reps)?;
                    Some(SetEntry {
                        weight: parse_weight(&r.weight),
                        reps,
                        note: r.note.clone(),
                        // ★ 回数の読めない段は落とす。メインセットで
                        //   `parse_reps` が None の行を落とすのと同じ規則
                        drops: r
                            .drops
                            .iter()
                            .filter_map(|d| {
                                Some(DropStage {
                                    weight: parse_weight(&d.weight),
                                    reps: parse_reps(&d.reps)?,
                                })
                            })
                            .collect(),
                        at: r.at,
                        cardio: None,
                    })
                })
                .collect()
        });
        let note = ex_note.get_untracked();
        // ★ `commit` の中は必ず `get_untracked`（追跡すると commit 自体が
        //   リアクティブな依存になる）
        let label = label_sel.get_untracked();
        let date = dates.selected.get_untracked();
        let is_today = is_today();
        // ★ 画面の並びを唯一の真実にする。`write_log` の新規枝は `logs.push` なので、
        //   **並び替えたあと「まだログの無いカード」に 1 文字目を打つと、そのログだけ
        //   末尾に生える**。書き込みのたびに揃え直すことで「`logs` の順 == `cards` の順」が
        //   不変条件になる（adr/ux/drag-to-reorder-in-record-tab.md）。
        //   `CardRef.date` で絞るのは、日付を切り替えた直後の 1 tick で `cards` が
        //   前日のままでも別の日の ID が混ざらないようにするため
        let order = card_order(cards, date);
        db.update(|d| {
            write_log(d, date, ex, sets, note, label, is_today);
            core::reorder_logs(d, date, &order);
        });
    };

    // ★ 正規化（空欄落とし・空白分割・上限）は `core::set_pins` に委ねる。ここで
    //   別に trim すると、画面からの書き込みと取り込みで規則が 2 本に割れる。
    let commit_pins = move || {
        let values: Vec<String> =
            pin_rows.with_untracked(|rs| rs.iter().map(|r| r.value.clone()).collect());
        db.update(|d| core::set_pins(d, ex, values));
    };

    let add_pin = move |_| {
        let key = next_pin_key.get_untracked();
        next_pin_key.set(key + 1);
        pin_rows.update(|rs| {
            rs.push(PinRow {
                key,
                value: String::new(),
            })
        });
        // 空欄は `set_pins` が落とすので commit は要らない（`add_row` と同じ）
    };

    // ★ 確認を挟まない。セット行の削除（`remove_row`）と同じ判断で、消えるのは
    //   数字 1 個。打ち直しは数秒で、確認のコストのほうが高い。
    let remove_pin = move |key: u32| {
        pin_rows.update(|rs| rs.retain(|r| r.key != key));
        commit_pins();
    };

    // ★ 正規化（上限の丸め）は `core::set_interval` に委ねる。パースだけは
    //   `core::parse_interval` を通す（`views/*` に unit test が無いので、規則を
    //   ここに書くと `normalize_exercises` とずれても気づけない）。
    let commit_interval = move || {
        let sec = interval_text.with_untracked(|s| core::parse_interval(s));
        db.update(|d| core::set_interval(d, ex, sec));
    };

    let fresh_key = move || {
        let key = next_key.get_untracked();
        next_key.set(key + 1);
        key
    };

    // ★ 直前行の重量をコピーして足し、回数欄へフォーカスする。
    //
    // セットは 60×10 / 60×8 / 60×6 のように重量を据え置いて回数だけ変えるのが普通なので、
    // 「+ セット」→ 重量欄をタップ →打つ→ 回数欄をタップ →打つ、の 4 手のうち
    // 前半 2 手が毎セット無駄になっていた。プリフィル + フォーカスで回数を打つだけになる。
    let add_row = move |_| {
        let key = fresh_key();
        let weight =
            rows.with_untracked(|rs| rs.last().map(|r| r.weight.clone()).unwrap_or_default());
        // ★ 有酸素は「+ 区間」。直前の行の全欄を写して時間欄へフォーカスする
        //   （「+ セット」が重量を写して回数欄へ行くのと同じ仕組み。変えた欄だけ打ち直す）
        let (cf, base) = if is_cardio {
            rows.with_untracked(|rs| {
                rs.last()
                    .map(|r| (r.cf.clone(), r.base.clone()))
                    .unwrap_or_default()
            })
        } else {
            Default::default()
        };
        rows.update(|rs| {
            rs.push(Row {
                key,
                weight,
                cf,
                base,
                reps: String::new(),
                // ★ メモはプリフィルしない。ここが作るのは**まだ起きていない次のセット**で、
                //   重量はその計画値だが、書くべき観測はまだ存在しない。過去のログを再現する
                //   「前回をコピー」とは操作が違う（adr/ux/copy-carries-the-notes.md の決定 2）
                note: String::new(),
                // ★ 段もプリフィルしない。理由はメモと同じで、さらに**段は既定で
                //   推移から外れる**ので、勝手に入ると利用者が気づかないまま
                //   その重量がグラフから消える
                drops: Vec::new(),
                at: None,
            })
        });
        focus_key.set(Some(key));
        // 重量だけの行は parse_reps が None を返して保存されないので commit は要らない
    };

    // ★ 確認を挟まない（adr/ux/set-delete-without-confirmation.md）。消えるのは 1 行で打ち直しは数秒、対してトレ中は
    //   1 種目に 3〜5 行あり打ち間違いの消し直しも含めれば何度も踏む。確認のコストのほうが
    //   失うものより高い。**カード削除（confirm_close）の確認は残す** — スコープが違う。
    let remove_row = move |key: u32| {
        rows.update(|rs| rs.retain(|r| r.key != key));
        // 行が 0 本になると入力欄ごと消えるので、必ず空行を 1 本残す
        if rows.with_untracked(Vec::is_empty) {
            let key = fresh_key();
            rows.update(|rs| rs.push(Row::blank(key)));
        }
        commit();
    };

    // ★ 行を動かすのは `rows` の入れ替え + いつもの `commit()` だけ。
    //   `log.sets` を添字で並べ替える経路は**作らない** — `commit` は
    //   `parse_reps` が None の行（空行・メモだけの行）を落とすので、`rows` と
    //   `log.sets` は添字が対応しない（adr/ux/drag-to-reorder-in-record-tab.md）。
    //
    // ★ `Row.key` を振り直さないこと。キーが変わらなければ tachys の keyed diff が
    //   既存 DOM を move するので、入力欄の値・IME の変換中の文字・`focus_key` の
    //   Effect が全部生きたまま行だけが動く。
    let move_row = move |from: usize, to: usize| {
        if from == to {
            return;
        }
        rows.update(|rs| reorder::move_item(rs, from, to));
        commit();
    };

    // チップのタップ。**同値ガードが要る** — 無いと二度押しで `save_debounced` が
    // 再武装される（`commit` は必ず保存を予約する）。
    let pick_label = move |v: Option<LabelId>| {
        if label_sel.get_untracked() == v {
            return;
        }
        label_sel.set(v);
        commit();
    };

    let copy_last = move |_| {
        // ★ 表示件数がいくつでも**先頭 1 件（= 前回）だけ**を流し込む。
        //   「どれがコピーされたか」が件数で変わってはいけない
        let Some((_, log)) = history.with_untracked(|h| h.first().cloned()) else {
            return;
        };
        // ★ 新しいキーを振る。既存キーを再利用すると <For> が DOM を作り直さないため
        //   入力欄の value が古いまま残る
        let base = next_key.get_untracked();
        // ★ 今日その行に打ってあるメモ。**位置で拾って残す。**
        //   このボタンは「保存済みのセットが空か」で出るので、**回数の無い行に書いた
        //   メモは保存されておらず、画面にだけある**（`commit` の `parse_reps` で落ちる）。
        //   しかもその行には `note_orphan` が「回数を入れると保存されます」と出ていて、
        //   打った文字が生きていることを約束している。数値は「前回どおりに流し込む」が
        //   このボタンの目的そのものなので置き換えるが、メモは打ち直しの手が重く、
        //   約束もしているので上書きしない（種目メモと同じ「既に書いてある場所には
        //   書かない」を行単位に降ろしたもの。adr/ux/copy-carries-the-notes.md 決定 4）
        let typed: Vec<String> =
            rows.with_untracked(|rs| rs.iter().map(|r| r.note.clone()).collect());
        let filled: Vec<Row> = log
            .sets
            .iter()
            .enumerate()
            .map(|(i, s)| Row {
                // ★ セットメモも運ぶ。core::copy_day / apply_routine と同じ規則
                //   （adr/ux/copy-carries-the-notes.md）
                note: match typed.get(i) {
                    Some(mine) if !mine.trim().is_empty() => mine.clone(),
                    _ => s.note.clone(),
                },
                // ★ 時刻は運ばない（adr/data-model/set-at-typed-today-only.md）。
                //   打ち直した行だけが `stamp_set_at` で新しく時刻を得る
                at: None,
                // ★ 段も区間の欄も運ぶ。メモと違って「今日打ってあるもの」を守る必要が無い
                //   （このボタンが出るのは保存済みのセットが空のときなので、画面上の
                //   値は一緒に置き換わってよい）
                ..Row::from_set(base + i as u32, s, fields)
            })
            .collect();
        next_key.set(base + filled.len() as u32 + 1);
        rows.set(filled);

        // ★ 種目メモは**今日が空のときだけ**入れる。このボタンはセットが空なら出るので
        //   「メモだけ書いたカード」でも押せる（show_copy はセットしか見ない）。上書きすると
        //   今日書いたものが undo 無しで消え、adr/ux/copy-button-only-when-empty.md が
        //   消したはずの「誤タップで入力済みを失う」が別の入口から戻る。
        //   3 経路に共通の規則: **コピーは、既に何か書いてある場所には書かない**
        //   （copy_day / apply_routine は seed_day の has_logs_on ガードで日ごと、
        //   こちらはフィールド単位で同じことを言っている）
        if !log.note.trim().is_empty() && ex_note.with_untracked(|n| n.trim().is_empty()) {
            ex_note.set(log.note.clone());
            // ★ メモ欄が開いていると `value=` は初期値のままなので DOM も直す。
            //   ここを抜くと「画面は空・Db にはメモ」になり、次の 1 打鍵で消える
            if let Some(el) = ex_note_ref.get_untracked() {
                el.set_value(&log.note);
            }
        }

        // ★ ラベルは**今日が「指定なし」のときだけ**引き継ぐ。`[P]` を選んでコピーする
        //   通常経路では元も先も P なので何も起きない。種目メモと同じ規則
        //   （adr/ux/copy-carries-the-notes.md 決定 4「既に何か書いてある場所には
        //   書かない」の 4 つ目の適用先）。
        //   ★ `ex_note` と違って DOM の直接更新は不要 — `class:on` が `label_sel` を
        //     追跡しているので自動で追いつく
        if label_sel.with_untracked(Option::is_none)
            && let Some(id) = log.label
        {
            label_sel.set(Some(id));
        }

        // ★ `ex_note.set` / `label_sel.set` の**後**に呼ぶ。commit は
        //   `get_untracked` で読む
        commit();
    };

    // ★ 保存済みセットが 1 つも無いカードは、消えるものが無いので確認を挟まない。
    //   行削除の「空行は確認しない」（adr/ux/set-entry-prefill-and-focus.md）をカードへ広げたもの。空カードに
    //   「この日の記録が消えます」と出すのは嘘だし、シートで種目を押し間違えた直後の
    //   取り消しが最も多い用途なので、そこに確認を挟むと邪魔でしかない。
    //   重量だけ打って回数が空の行は保存されない（parse_reps が None）ので「空」に入る。
    //
    //   ★ **種目メモも数える。** セットだけで判定すると、メモだけのカードが「空」扱いで
    //     確認なしに消え、書いたメモが黙って捨てられる。セットメモは保存済みセットにしか
    //     存在しないので `!l.sets.is_empty()` 側で覆える。
    let has_content = move || {
        let key = core::date_key(dates.selected.get_untracked());
        db.with_untracked(|d| {
            d.sessions
                .get(&key)
                .and_then(|s| s.log_of(ex))
                .is_some_and(|l| !l.is_empty())
        })
    };

    let close_card = move || {
        let date = dates.selected.get_untracked();
        // ★ メモも空で渡す。セットだけ空にしても、メモが残っているとログが残って
        //   「この日から外す」が効かない（write_log の刈り取りは両方を見る）。
        //   ★ ラベルも `None` で渡す。刈り取りはラベルを見ないので残しても消えるが、
        //     「カードを閉じる = その日のその種目を無かったことにする」なので明示する
        db.update(|d| write_log(d, date, ex, Vec::new(), String::new(), None, false));
        // ★ `retain` の**前**に直下を控える。`card_order` を通すのは、日付切替直後の
        //   1 tick に前日の ID が `cards` に混ざりうるため（このカードだけの並びを見る）
        let next = crate::reorder::next_after(&card_order(cards, date), ex);
        cards.update(|cs| cs.retain(|c| c.ex != ex));
        // 外した位置に来たカードを先頭へ。末尾を外したときは何もしない
        // （ブラウザのクランプに任せるのが最小の動き — 決めた挙動 2）
        if let Some(n) = next {
            scroll_to_id(card_dom_id(n));
        }
    };

    let request_close = move |_| {
        if !has_content() {
            close_card();
            return;
        }
        confirm_close.set(true);
        // 最上端へ送るのはやめ、隠れているぶんだけ出す（`.card .warn-box` の
        // `scroll-margin-bottom` が sticky の「種目を追加」帯を避ける）
        scroll_into_view_if_needed(confirm_dom_id(ex));
    };

    // 有酸素のカードの「今日」は分の合計（ボリュームは 0 になる）
    let today_cardio_min = move || {
        let key = core::date_key(dates.selected.get());
        db.with(|d| {
            d.sessions
                .get(&key)
                .and_then(|s| s.log_of(ex))
                .map_or(0.0, |l| core::log_value(Metric::Time, l))
        })
    };
    let today_metric = move || {
        let key = core::date_key(dates.selected.get());
        db.with(|d| {
            d.sessions
                .get(&key)
                .and_then(|s| s.log_of(ex))
                .map_or(0.0, |l| core::log_value(Metric::Volume, l))
        })
    };

    // ── カードのドラッグ ──────────────────────────────────────────────────
    //
    // 掴む場所は見出し行（`.card-head`）。ここにはボタンが 1 つも無く
    // （adr/ux/destructive-affordance-quiet-at-rest.md）、カード幅いっぱいの帯なので
    // 新しい要素を足さずに掴める。

    // このカードの、`cards` の中での位置。
    let card_slot = move || cards.with(|cs| cs.iter().position(|c| c.ex == ex));

    // ★ 画面を動かしてから `Db` を揃える。`cards` が真実源で、`reorder_logs` は
    //   そこに追いつくだけ（`commit()` からも同じことを呼ぶので冪等）。
    //   ★ ドロップ側と `commit` の**両方**が要る — ドロップだけだと未 commit の
    //     カードが後で末尾に生え、`commit` だけだと 1 文字も打たない並び替えが
    //     保存されない
    let move_card = move |from: usize, to: usize| {
        if from == to {
            return;
        }
        cards.update(|cs| reorder::move_item(cs, from, to));
        let date = dates.selected.get_untracked();
        let order = card_order(cards, date);
        db.update(|d| {
            core::reorder_logs(d, date, &order);
        });
    };

    // 長押しが満了したら、**そのときの指の位置**を基準に掴む。
    //
    // ★ 押した瞬間の位置を基準にしないこと。待っている間の 0〜10px ぶん、掴んだ
    //   瞬間にカードが跳ねる。測るのもここ（押した瞬間ではない）。
    let arm_card = move || {
        let Some(p) = PRESS.get() else {
            return;
        };
        // ★ `try_` で読む。長押しの途中でタブを切り替えると `DayEditor` ごと破棄され、
        //   このタイマーだけが生き残る。`on_cleanup` でタイマーを止めてはいるが、
        //   既にキューへ入った 1 発は止められないので、ここでも受け止める
        let Some((ids, here)) = cards.try_with_untracked(|cs| {
            (
                cs.iter().map(|c| card_dom_id(c.ex)).collect::<Vec<_>>(),
                cs.iter().position(|c| c.ex == ex),
            )
        }) else {
            return;
        };
        // ★ 記録タブはページ全体がスクロール容器。シートの中で掴む
        //   `views::routine` だけが `Scroller::of` で `.sheet-body` を引く
        let (Some(from), Some(slots)) = (here, measure_slots(&ids, &Scroller::Window)) else {
            return;
        };
        if card_drag
            .try_set(Some(Drag::start(
                p.pointer_id,
                from,
                p.last_y,
                slots,
                Scroller::Window,
            )))
            .is_none()
        {
            start_edge_scroll(card_drag);
        }
    };

    let grab_card = move |ev: PointerEvent| {
        if card_drag.with_untracked(Option::is_some) || !capture(&ev) {
            return;
        }
        // ★ **前の待ちが残っていても弾かずに畳んで立て直す。** `capture` が非 primary と
        //   左ボタン以外を落としているので、ここまで来たのは必ず新しいジェスチャである。
        //   「残っていたら何もしない」形にすると、`pointerup` を 1 度でも取りこぼしたとき
        //   （タブ切替で画面ごと消える等）**以後カードが二度と掴めなくなる**
        end_press();
        // ★ capture は**待つ前に**取る。取らないと、待っている 250ms の間に指が
        //   ハンドルの外へ出たとき `pointermove` が届かず slop を判定できない
        let y = f64::from(ev.client_y());
        let timer = set_timeout_with_handle(arm_card, PRESS_DELAY_CARD).ok();
        PRESS.set(Some(Press {
            pointer_id: ev.pointer_id(),
            down_y: y,
            last_y: y,
            timer,
        }));
    };

    let track_card = move |ev: PointerEvent| {
        if holds(card_drag, &ev) {
            card_drag.update(|d| {
                if let Some(d) = d {
                    d.advance(f64::from(ev.client_y()));
                }
            });
            return;
        }
        // まだ長押し待ち。動きすぎたらこのジェスチャは捨てる
        let Some(mut p) = PRESS.get().filter(|p| p.pointer_id == ev.pointer_id()) else {
            return;
        };
        p.last_y = f64::from(ev.client_y());
        if (p.last_y - p.down_y).abs() > PRESS_SLOP_PX
            && let Some(timer) = p.timer.take()
        {
            timer.clear();
        }
        PRESS.set(Some(p));
    };

    let drop_card = move |ev: PointerEvent| {
        end_press();
        let Some(d) = card_drag.get_untracked() else {
            return;
        };
        if d.pointer_id != ev.pointer_id() {
            return;
        }
        card_drag.set(None);
        move_card(d.from, d.to);
    };

    let cancel_card = move |_: PointerEvent| {
        end_press();
        release(card_drag);
    };

    // ドラッグの代わり。カードの中のどこにフォーカスがあっても効く（行の入力欄は
    // 自分で `stop_propagation` するので、ここへは届かない）
    let nudge_card = move |ev: web_sys::KeyboardEvent| {
        let Some(up) = drag::alt_arrow(&ev) else {
            return;
        };
        ev.prevent_default();
        let Some(from) = card_slot() else { return };
        let len = cards.with_untracked(Vec::len);
        move_card(from, reorder::neighbor(from, up, len));
    };

    // ── 休憩タイマー（adr/ux/rest-timer-in-the-card-head.md）──────────────────
    //
    // ★ 起点のセットがこのカードの今日（選択日）の、この種目に属するときだけ描く。
    //   画面に出るのは `App` で 1 個。経過は `now − at` で毎回出す（描き直しのずれを持たない）
    let rest = use_rest();
    // ★ 置き場所が「画面の下」のときは見出しに描かない（帯は `App` が描く）
    let rest_pos = use_rest_pos();
    let rest_timer = move || {
        if rest_pos.get() != core::RestPos::Card {
            return None;
        }
        let anchor = rest.anchor.get()?;
        if anchor.date != core::date_key(dates.selected.get()) || anchor.exercise != ex {
            return None;
        }
        let secs = core::rest_secs(anchor.at, rest.now.get())?;
        let ready = core::rest_ready(secs, interval.get());
        Some(rest_timer_view(secs, ready))
    };

    view! {
        <article
            class="card"
            id=card_dom_id(ex)
            data-testid="exercise-card"
            data-drag=move || {
                card_drag.with(|d| (d.as_ref()?.from == card_slot()?).then_some("lift"))
            }
            style:transform=move || card_drag.with(|d| d.as_ref()?.transform(card_slot()?))
            on:keydown=nudge_card
        >
            // ★ 見出しに削除ボタンを置かない。カードの一番上・右端は
            //   「種目を追加」を探して下スクロールする指が最初に触る位置で、
            //   追加しようとして種目ごと消す事故が起きていた。導線はフッタの左端へ
            //   （カードの右端は「行の ✕ → + セット → sticky の種目を追加」が並ぶ列なので、
            //   そこには置かない。詳細は adr/ux/destructive-affordance-quiet-at-rest.md）
            // ★ 掴む場所。`<button>` にはできない — `<button>` の content model は
            //   phrasing content なので `<h3>` を入れると不正な HTML になり、`role="button"`
            //   にすると children presentational で見出しが a11y ツリーから消えて
            //   adr/ux/focus-ring-and-heading-order.md の見出し階層が壊れる。
            //   キーボードからの並び替えは下の `on:keydown`（Alt + ↑↓）が受ける。
            <header
                class="card-head"
                data-testid="card-handle"
                on:pointerdown=grab_card
                on:pointermove=track_card
                on:pointerup=drop_card
                on:pointercancel=cancel_card
                on:lostpointercapture=cancel_card
            >
                // 選択日（h2）の下にぶら下がる種目なので h3
                <h3 data-testid="card-name">{move || name.get()}</h3>
                <span class="group-name">{move || group_name.get()}</span>
                {rest_timer}
            </header>

            // ★ **相対日数ではなく日付を出す**（adr/ux/past-records-by-date-with-a-count-setting.md）。
            //   件数が可変になると「前回 / 前々回 / 前々々回」が破綻するし、日付なら
            //   縦に並べたとき曜日が揃って「毎週水曜」がそのまま読める。
            //   経過日数はヒーロー（`elapsed`）と部位チップに残っている。
            // ★ `role="group"` + `aria-label` は 1px も使わずに「これは過去の記録だ」を
            //   補うため。表記が日付になると、その語が画面から消える
            // ★ **ラベルのチップ行。`.card-head` の直後・`.last-rows` の直前。**
            //   読み順が「種目名 → ラベル → そのラベルの前回 → セット → 合計」で
            //   因果順になる。`.card-head` の中には置けない（`.card-head button` を
            //   0 件で固定した e2e が 4 箇所あり、あそこはドラッグの掴み口でもある）。
            // ★ **定義が 0 本の種目ではブロックごと描かない。** プリセット 28 種目は
            //   全部ラベル 0 なので、既存利用者の画面は 1px も動かない。
            // ★ `note_open` に相乗りさせない。マシンの前で「今日は Power」を選ぶのが
            //   最短距離の一部で、これは**触ることが目的**（ピン / インターバルが
            //   向こう側なのは「閉じていても薄字で読めて、値を直すときだけ開く」もの
            //   だから）。adr/ux/label-chips-switch-the-history-and-the-copy.md
            {move || {
                has_labels
                    .get()
                    .then(|| {
                        view! {
                            <div class="lbl-row" role="group" aria-label=t().day.labels>
                                // ★ 先頭は「指定なし」（`LabelFilter::Any`）。
                                //   履歴の無いラベルからの回復手段なので**常に可視**
                                <button
                                    class="lbl"
                                    // ★ 点灯は `label_sel` ではなく**門番後の `filter`**
                                    //   から出す。削除済みラベルを選んだ状態では
                                    //   `label_sel = Some(消えた ID)` のまま `Any` で引く
                                    //   ので、`label_sel` を見るとどのチップも点かず
                                    //   「セットがあるのに宛先が読めない」状態になる
                                    class:on=move || filter.get() == core::LabelFilter::Any
                                    // ★ `aria-pressed` に bool を渡さない（列挙属性なので
                                    //   `false` で属性ごと消える）。settings.rs と同じ形
                                    aria-pressed=move || {
                                        (filter.get() == core::LabelFilter::Any).to_string()
                                    }
                                    data-testid="label-chip"
                                    data-label-any="true"
                                    on:click=move |_| pick_label(None)
                                >
                                    {move || t().day.label_any}
                                </button>
                                <For
                                    each=move || labels.get()
                                    key=|l: &Label| l.id
                                    children=move |l| {
                                        let id = l.id;
                                        view! {
                                            <button
                                                class="lbl"
                                                class:on=move || {
                                                    filter.get() == core::LabelFilter::Only(id)
                                                }
                                                aria-pressed=move || {
                                                    (filter.get() == core::LabelFilter::Only(id))
                                                        .to_string()
                                                }
                                                data-testid="label-chip"
                                                on:click=move |_| pick_label(Some(id))
                                            >
                                                {l.name.clone()}
                                            </button>
                                        }
                                    }
                                />
                            </div>
                        }
                    })
            }}

            // ★ `data-labels` は `has_labels` と**同じ 1 本の Memo**から出す
            //   （subgrid 軸に implicit track は無いので、列数とセル数がずれると
            //   行が崩れる）。無いあいだは gutter が 2 本のままで、定義 0 の種目は
            //   1px も動かない
            <div
                class="last-rows"
                role="group"
                aria-label=move || {
                    // ★ 絞っているときは「Power の前回までの記録」に切り替える。
                    //   表記が日付になると「これは過去の記録だ」の語が画面から消える
                    match filter.get() {
                        core::LabelFilter::Only(id) => labels
                            .with(|ls| ls.iter().find(|l| l.id == id).map(|l| l.name.clone()))
                            .map_or_else(
                                || t().day.past_records.to_string(),
                                |name| cur_lang().past_records_of(&name),
                            ),
                        core::LabelFilter::Any => t().day.past_records.to_string(),
                    }
                }
                data-labels=move || has_labels.get().then_some("true")
            >
                {move || {
                    let rows = history.get();
                    let with_label = has_labels.get();
                    // ★ **空でも .last-row を 1 個描く。** ここを「あるときだけ」に
                    //   すると、e2e/smoke.spec.mjs の薄字テストが引く
                    //   `querySelector('.last-row')` が null になって落ちる。
                    //   ★ この 1 span 行はその行しか無いので、4 列化の影響を受けない
                    if rows.is_empty() {
                        return view! {
                            <div class="last-row">
                                <span class="muted" data-testid="last-log">{t().day.no_last_log}</span>
                            </div>
                        }
                            .into_any();
                    }
                    rows.into_iter()
                        .map(|(date, log)| {
                            // ★ 段は出さない。1 行が長くなるとトレ中に読む密度が落ちる
                            //   （adr/ux/drop-sets-as-a-box-under-the-main-set.md）
                            let sets = log
                                .sets
                                .iter()
                                .map(|s| fmt_set(s, Drops::Exclude))
                                .collect::<Vec<_>>()
                                .join("  ");
                            let metric = if is_cardio {
                                cardio_total_text(ex, &log.sets)
                            } else {
                                fmt_metric(core::log_value(Metric::Volume, &log))
                            };
                            // ★ ラベル名は `labels` Memo から引く（行の中で `db` を
                            //   読むと 1 打鍵で全カードの履歴行が作り直される）
                            let label_name = log
                                .label
                                .and_then(|id| {
                                    labels.with(|ls| {
                                        ls.iter().find(|l| l.id == id).map(|l| l.name.clone())
                                    })
                                })
                                .unwrap_or_default();
                            // ★ **メモは出さない。** 数値を縦に読んで「伸びているか停滞か」を
                            //   見るための場所なので、自由文が挟まると列が崩れて桁が揃わなくなる。
                            //   その日のメモはコピーで今日のカードへ運ばれてくる
                            //   （adr/ux/copy-carries-the-notes.md）
                            view! {
                                <div class="last-row" data-testid="last-row">
                                    // ★ **独立した 4 列目。** `.when` と同じ span に
                                    //   入れると日付列の `max-content` がラベル名で
                                    //   決まってセット列の開始位置がずれ、
                                    //   past-records ADR 決定 6（subgrid で桁を縦に
                                    //   揃える）が無効になる。
                                    // ★ `label: None` の行でも**空の span を描く**
                                    //   （省くと subgrid のセル数が足りず `.metric` が
                                    //   `1fr` 列に座る）
                                    {with_label
                                        .then(|| {
                                            view! {
                                                <span class="label" data-testid="last-label">
                                                    {label_name}
                                                </span>
                                            }
                                        })}
                                    <span class="when" data-testid="last-log">
                                        {fmt_date(date, cur_lang())}
                                    </span>
                                    <span class="sets">{sets}</span>
                                    <span class="metric">{metric}</span>
                                </div>
                            }
                        })
                        .collect::<Vec<_>>()
                        .into_any()
                }}
            </div>

            {move || {
                show_copy
                    .get()
                    .then(|| {
                        view! {
                            <button
                                class="secondary copy"
                                data-testid="copy-last"
                                on:click=copy_last
                            >
                                {t().day.copy_last}
                            </button>
                        }
                    })
            }}

            // ★ transition は「ドラッグ中の親」にだけ生やす（styles.css の該当節）。
            //   ここが常に付いていると、指を離した瞬間に「<For> の DOM move」と
            //   「transform の除去」が同時に起きて、行が 1 スロット飛んでから滑って戻る
            <div
                class="sets-editor"
                data-dragging=move || row_drag.with(|d| d.is_some().then_some("true"))
            >
                <For
                    each=move || rows.get()
                    key=|r| r.key
                    children=move |row| {
                        let key = row.key;
                        // 並びの中での位置。`slot` は 0 起点で模型上の位置、`index` は
                        // 1 起点の表示用。
                        //
                        // ★ 表示は**画面で見えている位置**を出す。ドラッグ中は `Vec` を
                        //   入れ替えないので模型の添字とずれ、そのまま描くと「2 番目に
                        //   見えている行に 1 と書いてある」状態になる。番号をハンドルに
                        //   した理由（番号 ＝ 順番）が指を離すまで嘘になるので通す。
                        //   落ちる先が中点を越えた瞬間に番号が変わり、先読みもできる
                        let slot = move || rows.with(|rs| rs.iter().position(|r| r.key == key));
                        let index = move || {
                            let Some(i) = slot() else { return 0 };
                            row_drag.with(|d| d.as_ref().map_or(i, |d| d.seen_at(i))) + 1
                        };
                        // 重量を使う種目で reps だけ入っている行は「入力忘れ」の可能性が高い。
                        // 黙って指標を変えず、行にヒントを出して保持する
                        let weight_missing = move || {
                            !is_cardio
                                && uses_weight.get()
                                && rows.with(|rs| {
                                    rs.iter()
                                        .find(|r| r.key == key)
                                        .is_some_and(|r| {
                                            parse_reps(&r.reps).is_some()
                                                && parse_weight(&r.weight) <= 0.0
                                        })
                                })
                        };
                        let note_of = move || {
                            rows.with(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map(|r| r.note.clone())
                                    .unwrap_or_default()
                            })
                        };
                        // `note_of` と同じ形。メモを開いたときだけセット行の右端に出す
                        // （adr/data-model/set-at-typed-today-only.md / 「表示」設計 12）
                        let at_of = move || {
                            rows.with(|rs| rs.iter().find(|r| r.key == key).and_then(|r| r.at))
                        };
                        // ★ **スナップショット (`row.drops`) を読まない。** `<For>` は
                        //   `r.key` で差分を取るので、段を足しても `key` は変わらず
                        //   `children` が再実行されない — `row` の束縛は古いまま残る。
                        //   `note_of` と同じく `rows` を読む closure にする
                        //   （種目メモの `value=` が同じ形で取り残された記録が上にある）
                        let drops_of = move || {
                            rows.with(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map(|r| r.drops.clone())
                                    .unwrap_or_default()
                            })
                        };
                        // 段の**本数だけ**を読む。`drops_of()` は `Vec<DropRow>` を
                        // clone するので、上限の判定に使うと 1 打鍵ごとに段の数だけ
                        // `String` を確保して捨てることになる（`rows` はカード共有の
                        // シグナルなので、どの行を打っても全行のこの closure が走る）
                        let n_drops = move || {
                            rows.with(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map_or(0, |r| r.drops.len())
                            })
                        };
                        // この行の `Row` を書き換えて保存する。**行の書き込みはここを通す。**
                        //
                        // ★ `rows.update` → `find(|r| r.key == key)` → `commit()` の
                        //   3 点セットを手で書くと、`commit()` の付け忘れが行ごとに起きる
                        let edit_row = move |f: &dyn Fn(&mut Row)| {
                            rows.update(|rs| {
                                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                    f(r);
                                }
                            });
                            commit();
                        };
                        // 段を 1 つ足す。重量は先に入れる:
                        //
                        // - **1 段目**はメインセットの重量から落とし幅ぶん引いた値
                        // - **2 段目以降**は**前の段の重量をそのままコピー**する。
                        //   落とし幅をもう一度掛けない — 実際の刻みは段ごとに変わるので
                        //   （20% → 20% とは限らない）当たらない数字を作ることになる。
                        //   `add_row` が前の行の重量をそのまま引き継ぐのと同じ規則で、
                        //   「同じか、そこから下げる」のどちらでも打ち直しが最小になる
                        //
                        // ★ 回数は入れない。まだ挙げていないので観測が存在しない
                        //   （`add_row` がメモをプリフィルしないのと同じ線）
                        //
                        // ★ **`commit()` を呼ばない。** 足した段は回数が空なので
                        //   `commit` の `parse_reps` で必ず落ちる — 保存内容は 1 バイトも
                        //   変わらないのに、`db.update` はカレンダーの月集計と全カードの
                        //   履歴メモを無条件に走らせ、`Db` を丸ごと clone して書き出す。
                        //   段は `rows`（画面の状態）に居るので、これで足りる
                        let add_drop = move |_| {
                            rows.update(|rs| {
                                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                    if r.drops.len() >= MAX_DROPS {
                                        return;
                                    }
                                    let prefill = match r.drops.last() {
                                        Some(prev) => prev.weight.clone(),
                                        None => core::dropped_weight(
                                            parse_weight(&r.weight),
                                            drop_pct.get_untracked(),
                                        )
                                        .map(fmt_weight)
                                        .unwrap_or_default(),
                                    };
                                    let dkey = r.drops.iter().map(|d| d.key + 1).max().unwrap_or(0);
                                    r.drops.push(DropRow {
                                        key: dkey,
                                        weight: prefill,
                                        reps: String::new(),
                                    });
                                }
                            });
                        };
                        let remove_drop =
                            move |dkey: u32| edit_row(&|r| r.drops.retain(|d| d.key != dkey));
                        // メモか段は入っているが回数が空 = commit で落ちる行。
                        // weight_missing の完全な対称（あちらは reps あり、こちらは reps なし）
                        //
                        // ★ 段も見る。段だけ足して回数を空のままにした行は `commit` の
                        //   `parse_reps` で落ちるので、黙って捨てずに理由を出す
                        //   （文言はメモのときと同じ「回数を入れると保存されます」）
                        let note_orphan = move || {
                            rows.with(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .is_some_and(|r| {
                                        if is_cardio {
                                            // 全欄空でメモだけ = commit で落ちる行
                                            return !r.note.trim().is_empty()
                                                && core::cardio_from_texts(fields, &r.cf, &r.base)
                                                    .is_none();
                                        }
                                        (!r.note.trim().is_empty() || !r.drops.is_empty())
                                            && parse_reps(&r.reps).is_none()
                                    })
                            })
                        };
                        // ★ 「+ セット」で足した行の回数欄へフォーカスを移す。
                        //   iOS はユーザー操作起点のタスク内でしか focus() でキーボードを
                        //   開かないので、set_timeout を挟まず Effect（マイクロタスク）で
                        //   完結させる。仮に開かなくても重量はプリフィル済みなので
                        //   タップ 1 回で回数を打てる
                        let reps_ref = NodeRef::<leptos::html::Input>::new();
                        // 有酸素の行は先頭の欄（時間）へ。行の div から引く
                        let row_ref = NodeRef::<leptos::html::Div>::new();
                        Effect::new(move |_| {
                            if focus_key.get() != Some(key) {
                                return;
                            }
                            if is_cardio {
                                if let Some(div) = row_ref.get()
                                    && let Ok(Some(el)) = div.query_selector("input.cnum")
                                    && let Ok(el) = el.dyn_into::<web_sys::HtmlElement>()
                                {
                                    let _ = el.focus();
                                    focus_key.set(None);
                                }
                            } else if let Some(el) = reps_ref.get() {
                                let _ = el.focus();
                                focus_key.set(None);
                            }
                        });
                        // ★ 掴む場所は左端のセット番号。新しいボタンを足さないための
                        //   選択で、「番号 ＝ 順番」なので意味も一致する
                        //   （adr/ux/drag-to-reorder-in-record-tab.md）
                        let grab = move |ev: PointerEvent| {
                            if row_drag.with_untracked(Option::is_some) || !capture(&ev) {
                                return;
                            }
                            // ★ id の並びと `from` は同じ 1 回の読み出しから作る。
                            //   別々に読むと、その間に行が増減したとき添字がずれる
                            let (ids, here) = rows
                                .with_untracked(|rs| {
                                    (
                                        rs.iter().map(|r| set_dom_id(ex, r.key)).collect::<Vec<_>>(),
                                        rs.iter().position(|r| r.key == key),
                                    )
                                });
                            let (Some(from), Some(slots)) = (
                                here,
                                measure_slots(&ids, &Scroller::Window),
                            ) else {
                                // 測れないまま始めると、押しのけ量が 1 つずれた並びが
                                // それらしく動いてしまう。掴まないほうがまし
                                return;
                            };
                            row_drag
                                .set(
                                    Some(
                                        Drag::start(
                                            ev.pointer_id(),
                                            from,
                                            f64::from(ev.client_y()),
                                            slots,
                                            Scroller::Window,
                                        ),
                                    ),
                                );
                            start_edge_scroll(row_drag);
                        };
                        let track = move |ev: PointerEvent| {
                            if !holds(row_drag, &ev) {
                                return;
                            }
                            row_drag
                                .update(|d| {
                                    if let Some(d) = d {
                                        d.advance(f64::from(ev.client_y()));
                                    }
                                });
                        };
                        // ドラッグの代わり。入力欄にフォーカスがあるまま行を動かせる
                        let nudge_row = move |ev: web_sys::KeyboardEvent| {
                            let Some(up) = drag::alt_arrow(&ev) else { return };
                            ev.prevent_default();
                            // ★ カード側の同じハンドラに届かせない。届くと 1 打鍵で
                            //   行とカードが同時に動く
                            ev.stop_propagation();
                            let Some(from) = rows
                                .with_untracked(|rs| rs.iter().position(|r| r.key == key))
                            else {
                                return;
                            };
                            let len = rows.with_untracked(Vec::len);
                            move_row(from, reorder::neighbor(from, up, len));
                        };
                        // ± の箱。押した基準は欄の値（薄字のまま押したときは保存値）。
                        // ★ 押したあともフォーカスは入力欄に残す（`mousedown` で止めている）
                        let weight_ref = NodeRef::<leptos::html::Input>::new();
                        let weight_saved = move || {
                            rows.with_untracked(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map(|r| r.weight.clone())
                                    .unwrap_or_default()
                            })
                        };
                        let reps_saved = move || {
                            rows.with_untracked(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map(|r| r.reps.clone())
                                    .unwrap_or_default()
                            })
                        };
                        let nudge_weight = move |delta: f32| {
                            let next = rows.with_untracked(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map(|r| core::step_weight(&r.weight, delta))
                            });
                            let Some(next) = next else { return };
                            rows.update(|rs| {
                                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                    r.weight = next.clone();
                                    // ★ `on:input` と同じ規則で時刻を押す（箱も打鍵と同じ扱い）
                                    r.at = core::stamp_set_at(
                                        r.at,
                                        parse_reps(&r.reps).is_some(),
                                        is_today(),
                                        now_ms(),
                                    );
                                }
                            });
                            commit();
                            show_value(weight_ref, &next);
                        };
                        let nudge_reps = move |delta: f32| {
                            let next = rows.with_untracked(|rs| {
                                rs.iter()
                                    .find(|r| r.key == key)
                                    .map(|r| core::step_reps(&r.reps, delta as i32))
                            });
                            let Some(next) = next else { return };
                            rows.update(|rs| {
                                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                    r.reps = next.clone();
                                    r.at = core::stamp_set_at(
                                        r.at,
                                        parse_reps(&r.reps).is_some(),
                                        is_today(),
                                        now_ms(),
                                    );
                                }
                            });
                            commit();
                            show_value(reps_ref, &next);
                        };
                        // 段を足すボタン。**絵だけが違う** — メインセット行は
                        // `arrow-down-wide-narrow`（ドロップを始める）、段の行は `plus`
                        // （同じドロップに段を継ぎ足す）。押した結果は同じなので
                        // `aria-label` も `data-testid` も 1 つで、違うのは絵だけ。
                        //
                        // ★ 上限に達したら出さない（押しても何も起きないボタンを
                        //   作らない。`.pin-add` と同じ規則）
                        let drop_add_btn = move |svg: &'static str| {
                            move || {
                                (n_drops() < MAX_DROPS).then(|| {
                                    view! {
                                        <button
                                            class="icon-btn drop-add"
                                            aria-label=t().day.drop_add
                                            data-testid="drop-add"
                                            on:keydown=nudge_row
                                            on:click=add_drop
                                        >
                                            {icon(svg)}
                                        </button>
                                    }
                                })
                            }
                        };
                        let drop_row = move |ev: PointerEvent| {
                            let Some(d) = row_drag.get_untracked() else { return };
                            if d.pointer_id != ev.pointer_id() {
                                return;
                            }
                            row_drag.set(None);
                            // ★ 落ちた先が元の位置なら signal にも db にも触らない。
                            //   触ると打鍵していないのに保存の debounce が再武装される。
                            //   タップで並びが変わらないのは閾値ではなくこの分岐が保証する
                            move_row(d.from, d.to);
                        };
                        view! {
                            <div
                                class="set-row"
                                class:cardio=is_cardio
                                node_ref=row_ref
                                id=set_dom_id(ex, key)
                                data-testid="set-row"
                                data-drag=move || {
                                    row_drag
                                        .with(|d| {
                                            (d.as_ref()?.from == slot()?).then_some("lift")
                                        })
                                }
                                style:transform=move || {
                                    row_drag.with(|d| d.as_ref()?.transform(slot()?))
                                }
                            >
                                <span
                                    class="set-no"
                                    data-testid="set-handle"
                                    on:pointerdown=grab
                                    on:pointermove=track
                                    on:pointerup=drop_row
                                    on:pointercancel=move |_| release(row_drag)
                                    on:lostpointercapture=move |_| release(row_drag)
                                >
                                    {index}
                                </span>
                                // ★ 有酸素の行: 欄は機種ごとに最大 3 つ。入力欄は `.num` より狭い `.cnum`
                                //   （375px 幅で 3 欄と ✕ が 1 行に収まる）。ドロップの口は出さない
                                {if is_cardio {
                                    fields
                                        .iter()
                                        .copied()
                                        .enumerate()
                                        .map(|(i, f)| {
                                            view! {
                                                <input
                                                    class="num cnum"
                                                    type="text"
                                                    inputmode="decimal"
                                                    pattern="[0-9]*([.,][0-9]*)?"
                                                    value=row.cf[i].clone()
                                                    aria-label=field_label(f)
                                                    data-testid=field_testid(f)
                                                    on:keydown=nudge_row
                                                    // ★ 筋トレの欄と同じく、タップで空にして元の値を薄字で残す
                                                    //   （同じカードの中で欄ごとに振る舞いを変えない）
                                                    on:focusin=move |ev| {
                                                        ghost_in(&ev);
                                                        kb_focus(kb)
                                                    }
                                                    on:focusout=move |ev| {
                                                        let saved = rows.with_untracked(|rs| {
                                                            rs.iter()
                                                                .find(|r| r.key == key)
                                                                .map(|r| r.cf[i].clone())
                                                                .unwrap_or_default()
                                                        });
                                                        ghost_out(&ev, &saved);
                                                        kb_blur(kb)
                                                    }
                                                    on:input=move |ev| {
                                                        let v = event_target_value(&ev);
                                                        rows.update(|rs| {
                                                            if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                                                r.cf[i] = v;
                                                                // ★ どれか 1 欄が読めた最初の打鍵で時刻を押す
                                                                let readable = core::cardio_from_texts(
                                                                        fields,
                                                                        &r.cf,
                                                                        &r.base,
                                                                    )
                                                                    .is_some();
                                                                r.at = core::stamp_set_at(
                                                                    r.at,
                                                                    readable,
                                                                    is_today(),
                                                                    now_ms(),
                                                                );
                                                            }
                                                        });
                                                        commit();
                                                    }
                                                />
                                                <span class="unit cunit">{field_unit(f)}</span>
                                            }
                                        })
                                        .collect_view()
                                        .into_any()
                                } else {
                                    view! {
                                    // 重量欄は常に出す。空のままなら重量 1 として数えられるので、
                                    // 自重種目でも時間種目でも「入れなければよい」で成立する
                                    // ★ 欄を `.num-wrap` で包む。± の箱を欄の真上に浮かせるため
                                    //   （`.num-wrap:focus-within .stepper` で出す）
                                    <span class="num-wrap">
                                    <input
                                        class="num"
                                        type="text"
                                        inputmode="decimal"
                                        pattern="[0-9]*([.,][0-9]*)?"
                                        value=row.weight.clone()
                                        aria-label=t().day.weight
                                        data-testid="set-weight"
                                        node_ref=weight_ref
                                        on:keydown=nudge_row
                                        on:focusin=move |ev| {
                                            ghost_in(&ev);
                                            reveal_edge_stepper(&ev, side.get_untracked());
                                            kb_focus(kb)
                                        }
                                        on:focusout=move |ev| {
                                            ghost_out(&ev, &weight_saved());
                                            kb_blur(kb)
                                        }
                                        on:input=move |ev| {
                                            let v = event_target_value(&ev);
                                            rows.update(|rs| {
                                                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                                    r.weight = v;
                                                    // ★ 重量を打った直後にも時刻を押す。回数はまだ
                                                    //   このセットのものを見る（打った側だけが判定材料
                                                    //   ではない — 回数が既に読めていれば重量だけの
                                                    //   打鍵でも「そのセットをやった」証拠になる）
                                                    r.at = core::stamp_set_at(
                                                        r.at,
                                                        parse_reps(&r.reps).is_some(),
                                                        is_today(),
                                                        now_ms(),
                                                    );
                                                }
                                            });
                                            commit();
                                        }
                                    />
                                    {move || stepper(&weight_steps.get(), true, side.get(), nudge_weight)}
                                    </span>
                                    <span class="unit">"kg"</span>
                                    <span class="times">"×"</span>
                                    <span class="num-wrap">
                                    <input
                                        class="num"
                                        type="text"
                                        inputmode="numeric"
                                        value=row.reps.clone()
                                        aria-label=t().day.reps
                                        data-testid="set-reps"
                                        node_ref=reps_ref
                                        on:keydown=nudge_row
                                        on:focusin=move |ev| {
                                            ghost_in(&ev);
                                            reveal_edge_stepper(&ev, side.get_untracked());
                                            kb_focus(kb)
                                        }
                                        on:focusout=move |ev| {
                                            ghost_out(&ev, &reps_saved());
                                            kb_blur(kb)
                                        }
                                        on:input=move |ev| {
                                            let v = event_target_value(&ev);
                                            rows.update(|rs| {
                                                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                                                    r.reps = v;
                                                    // ★ 回数が読めた最初の打鍵で時刻を押す
                                                    //   （adr/data-model/set-at-typed-today-only.md）
                                                    r.at = core::stamp_set_at(
                                                        r.at,
                                                        parse_reps(&r.reps).is_some(),
                                                        is_today(),
                                                        now_ms(),
                                                    );
                                                }
                                            });
                                            commit();
                                        }
                                    />
                                    {move || stepper(&reps_steps.get(), false, side.get(), nudge_reps)}
                                    </span>
                                    // 回数欄に単位は添えない。プランクの 60 に「回」と付くほうが
                                    // 嘘になるし、それが秒だと分かるのは種目名からで表記からではない
                                    //
                                    // ★ 確認を挟まないので、離す設計が唯一の事故対策になった。
                                    //   削除は入力欄と地続きにしない。margin-left:auto で右端へ寄せた上に
                                    //   区切り線と内側余白で離す（auto を外すと回数欄の直後に来て
                                    //   今より押しやすくなる）
                                    // ★ ドロップを始める口。**回数欄の隣**に置く
                                    //   （adr/ux/drop-sets-as-a-box-under-the-main-set.md 決定 1）。
                                    //   メモを開かずに段を足せる必要があるので `note_open` に
                                    //   相乗りさせられない。44px の標的を 1 つ増やすが、
                                    //   **1 行目の余白に入るので縦は 1px も増えない**
                                    //   （iPhone 幅で ✕ の左に 94px 空いている）
                                    // ★ 絵は `arrow-down-wide-narrow`。段の行の ＋ と分けるのは
                                    //   役割が違うから（こちらは「ドロップを始める」）
                                    {drop_add_btn(icon::ARROW_DOWN_WIDE_NARROW)}
                                    }
                                        .into_any()
                                }}
                                <button
                                    class="icon-btn"
                                    aria-label=t().day.delete_set
                                    data-testid="remove-set"
                                    on:click=move |_| remove_row(key)
                                >
                                    {icon(icon::X)}
                                </button>
                                {move || {
                                    weight_missing()
                                        .then(|| {
                                            view! {
                                                <span class="warn" data-testid="weight-missing">
                                                    {t().day.weight_missing}
                                                </span>
                                            }
                                        })
                                }}
                                // ★ メモだけ打って回数が空の行は保存されない。黙って捨てず、
                                //   行に理由を出す。weight_missing（回数あり × 重量なし）とは
                                //   条件が排他なので 2 つ同時には出ない
                                {move || {
                                    note_orphan()
                                        .then(|| {
                                            view! {
                                                <span class="warn" data-testid="note-orphan">
                                                    {if is_cardio { t().day.cardio_missing } else { t().day.reps_missing }}
                                                </span>
                                            }
                                        })
                                }}
                                // メモ欄は ✕ の**後**に置く。`.set-row .icon-btn` の
                                // margin-left:auto が ✕ を 1 行目の右端に留める前提なので、
                                // flex-basis:100% の項目を前に置くと ✕ が 2 行目へ落ちる
                                {move || {
                                    if note_open.get() {
                                        view! {
                                            <input
                                                class="set-note"
                                                type="text"
                                                value=note_of()
                                                aria-label=move || {
                                                    cur_lang().set_note_label(index())
                                                }
                                                data-testid="set-note"
                                                // ★ 行の入力欄には**全部**付ける。
                                                //   1 つでも漏らすと、そこからは
                                                //   `nudge_card` へ bubble して
                                                //   「行を動かしたつもりがカードが動く」
                                                on:keydown=nudge_row
                                                on:focusin=move |_| kb_focus(kb)
                                                on:focusout=move |_| kb_blur(kb)
                                                on:input=move |ev| {
                                                    let v = event_target_value(&ev);
                                                    rows.update(|rs| {
                                                        if let Some(r) = rs
                                                            .iter_mut()
                                                            .find(|r| r.key == key)
                                                        {
                                                            r.note = v;
                                                        }
                                                    });
                                                    commit();
                                                }
                                            />
                                            // ★ 打った時刻。**閉じているときは出さない**
                                            //   （静止時に隠してよい — 利用者が書いた
                                            //   文字ではないので `set-note-read` の薄字とは
                                            //   前提が違う。adr/data-model/set-at-typed-today-only.md）。
                                            //   `None` でも空の span を出す（行ごとにメモ欄の
                                            //   幅を揃えるため。CSS の `.set-at` が幅を持つ）
                                            <span class="set-at" data-testid="set-at">
                                                {move || at_of().map(fmt_clock).unwrap_or_default()}
                                            </span>
                                        }
                                            .into_any()
                                    } else {
                                        // 閉じていても入力済みメモは読める。省略はしない
                                        // （静止時に利用者のメモを隠すのは要件の否定）
                                        (!note_of().trim().is_empty())
                                            .then(|| {
                                                view! {
                                                    <span
                                                        class="set-note-read"
                                                        data-testid="set-note-read"
                                                    >
                                                        {note_of()}
                                                    </span>
                                                }
                                            })
                                            .into_any()
                                    }
                                }}
                                // ── ドロップセットの段 ────────────────────────
                                //
                                // ★ **1 段 = 1 行**。メインセットの行と同じ組み方
                                //   （重量 kg × 回数 ＋ …… ✕）にして、**✕ を縦に揃える**。
                                //   `.set-row .icon-btn` の margin-left:auto をそのまま
                                //   効かせるので、行の右端でメインセットの ✕ と 1 列に並ぶ。
                                // ★ **段があるときだけ出す。** 空の行を常に出すと
                                //   `44px × セット行数` ぶんカードが伸びる（やらない日の
                                //   ほうが多い操作にその縦を払わない）。1 段でも入れば
                                //   その 1 行ぶんの縦は実際の中身が払っている。
                                // ★ **`note_open` を見ない。** メモを開かずに ＋ で段を
                                //   足せるので、開かないと打てない入力欄にはできない
                                <For
                                    each=drops_of
                                    key=|d| d.key
                                    children=move |stage| {
                                        let dkey = stage.key;
                                        let update_stage = move |f: fn(&mut DropRow, String), v: String| {
                                            rows.update(|rs| {
                                                if let Some(d) = rs
                                                    .iter_mut()
                                                    .find(|r| r.key == key)
                                                    .and_then(|r| {
                                                        r.drops.iter_mut().find(|d| d.key == dkey)
                                                    })
                                                {
                                                    f(d, v);
                                                }
                                            });
                                            commit();
                                        };
                                        // ± の箱（段の欄）。基準は段の値で、無ければ保存値（薄字）と同じ。
                                        let dweight_ref = NodeRef::<leptos::html::Input>::new();
                                        let dreps_ref = NodeRef::<leptos::html::Input>::new();
                                        let stage_value = move |pick: fn(&DropRow) -> String| {
                                            rows.with_untracked(|rs| {
                                                rs.iter()
                                                    .find(|r| r.key == key)
                                                    .and_then(|r| r.drops.iter().find(|d| d.key == dkey))
                                                    .map(pick)
                                                    .unwrap_or_default()
                                            })
                                        };
                                        let drop_saved_weight = move || stage_value(|d| d.weight.clone());
                                        let drop_saved_reps = move || stage_value(|d| d.reps.clone());
                                        let nudge_drop_weight = move |delta: f32| {
                                            let next = rows.with_untracked(|rs| {
                                                rs.iter()
                                                    .find(|r| r.key == key)
                                                    .and_then(|r| r.drops.iter().find(|d| d.key == dkey))
                                                    .map(|d| core::step_weight(&d.weight, delta))
                                            });
                                            let Some(next) = next else { return };
                                            update_stage(|d, v| d.weight = v, next.clone());
                                            show_value(dweight_ref, &next);
                                        };
                                        let nudge_drop_reps = move |delta: f32| {
                                            let next = rows.with_untracked(|rs| {
                                                rs.iter()
                                                    .find(|r| r.key == key)
                                                    .and_then(|r| r.drops.iter().find(|d| d.key == dkey))
                                                    .map(|d| core::step_reps(&d.reps, delta as i32))
                                            });
                                            let Some(next) = next else { return };
                                            update_stage(|d, v| d.reps = v, next.clone());
                                            show_value(dreps_ref, &next);
                                        };
                                        view! {
                                            <div class="drop-row" data-testid="drop-row">
                                                <span class="num-wrap">
                                                <input
                                                    class="num"
                                                    type="text"
                                                    inputmode="decimal"
                                                    pattern="[0-9]*([.,][0-9]*)?"
                                                    value=stage.weight.clone()
                                                    aria-label=t().day.drop_weight
                                                    data-testid="drop-weight"
                                                    node_ref=dweight_ref
                                                    on:keydown=nudge_row
                                                    on:focusin=move |ev| {
                                                        ghost_in(&ev);
                                                        reveal_edge_stepper(&ev, side.get_untracked());
                                                        kb_focus(kb)
                                                    }
                                                    on:focusout=move |ev| {
                                                        ghost_out(&ev, &drop_saved_weight());
                                                        kb_blur(kb)
                                                    }
                                                    on:input=move |ev| {
                                                        update_stage(
                                                            |d, v| d.weight = v,
                                                            event_target_value(&ev),
                                                        );
                                                    }
                                                />
                                                {move || stepper(&weight_steps.get(), true, side.get(), nudge_drop_weight)}
                                                </span>
                                                <span class="unit">"kg"</span>
                                                <span class="times">"×"</span>
                                                <span class="num-wrap">
                                                <input
                                                    class="num"
                                                    type="text"
                                                    inputmode="numeric"
                                                    value=stage.reps.clone()
                                                    aria-label=t().day.drop_reps
                                                    data-testid="drop-reps"
                                                    node_ref=dreps_ref
                                                    on:keydown=nudge_row
                                                    on:focusin=move |ev| {
                                                        ghost_in(&ev);
                                                        reveal_edge_stepper(&ev, side.get_untracked());
                                                        kb_focus(kb)
                                                    }
                                                    on:focusout=move |ev| {
                                                        ghost_out(&ev, &drop_saved_reps());
                                                        kb_blur(kb)
                                                    }
                                                    on:input=move |ev| {
                                                        update_stage(
                                                            |d, v| d.reps = v,
                                                            event_target_value(&ev),
                                                        );
                                                    }
                                                />
                                                {move || stepper(&reps_steps.get(), false, side.get(), nudge_drop_reps)}
                                                </span>
                                                // ★ 段の行にも足す口を置く。位置は
                                                //   メインセット行と同じ（回数欄の隣）だが、
                                                //   **絵は ＋ にする** — こちらは「同じ
                                                //   ドロップに段を継ぎ足す」で、メインセット
                                                //   行の「ドロップを始める」とは役割が違う
                                                {drop_add_btn(icon::PLUS)}
                                                <button
                                                    class="icon-btn"
                                                    aria-label=t().day.drop_delete
                                                    data-testid="drop-remove"
                                                    on:click=move |_| remove_drop(dkey)
                                                >
                                                    {icon(icon::X)}
                                                </button>
                                            </div>
                                        }
                                    }
                                />
                            </div>
                        }
                    }
                />
                <div class="add-set-wrap">
                    <button class="secondary" data-testid="add-set" on:click=add_row>
                        {if is_cardio { t().day.add_interval } else { t().day.add_set }}
                    </button>
                </div>
                // 区間が 1 行以上あれば合計行。保存と同じ読み方（`cardio_from_texts`）で数える
                {move || {
                    is_cardio
                        .then(|| {
                            let sets: Vec<SetEntry> = rows
                                .with(|rs| {
                                    rs.iter()
                                        .filter_map(|r| {
                                            core::cardio_from_texts(fields, &r.cf, &r.base)
                                                .map(|c| SetEntry {
                                                    cardio: Some(c),
                                                    ..SetEntry::default()
                                                })
                                        })
                                        .collect()
                                });
                            (!sets.is_empty())
                                .then(|| {
                                    view! {
                                        <p class="cardio-total" data-testid="cardio-total">
                                            <span>{t().day.cardio_total}</span>
                                            <strong>{cardio_total_text(ex, &sets)}</strong>
                                        </p>
                                    }
                                })
                        })
                        .flatten()
                }}
            </div>

            // ── マシンのピン ──────────────────────────────────────────────────
            //
            // ★ セット行群の下・種目メモの**上**に置く。読み順が「準備（ピン）→
            //   観測（メモ）」になる。`.last-row` の直下に置くと 12px --muted の行が
            //   前回の記録の続きに読める（adr/ux/exercise-and-set-notes-behind-one-toggle.md
            //   決定 4）。すぐ下の種目メモとは**先頭の「ピン」ラベルの有無**で読み分ける
            //   （種目メモにラベル文字は無い）。
            //
            // ★ 入口を増やさない。開閉は種目メモと同じ `note_open` に相乗りする。
            //   カード内に 44px のタップ標的を新設できる場所は無く（同 ADR）、ヘッダは
            //   `e2e/smoke.spec.mjs` が `.card-head button` を 0 件で固定している。
            //   adr/ux/machine-pins-on-the-exercise.md
            {move || {
                if note_open.get() {
                    view! {
                        <div class="pin-box" data-testid="pin-box">
                            <span class="pin-label">{t().day.pins}</span>
                            <For
                                each=move || pin_rows.get()
                                key=|r| r.key
                                children=move |row| {
                                    let key = row.key;
                                    view! {
                                        <span class="pin-chip">
                                            <input
                                                class="pin-num"
                                                type="text"
                                                // ★ 数字キーパッドを出すためのヒント。保存は
                                                //   文字列なので、取り込んだ `A` / `赤` は
                                                //   ここを通らずそのまま残る
                                                inputmode="decimal"
                                                pattern="[0-9]*([.,][0-9]*)?"
                                                maxlength=MAX_PIN_LEN.to_string()
                                                value=row.value.clone()
                                                aria-label=t().day.pin_value
                                                data-testid="pin-value"
                                                on:focusin=move |_| kb_focus(kb)
                                                on:focusout=move |_| kb_blur(kb)
                                                on:input=move |ev| {
                                                    let v = event_target_value(&ev);
                                                    pin_rows
                                                        .update(|rs| {
                                                            if let Some(r) = rs
                                                                .iter_mut()
                                                                .find(|r| r.key == key)
                                                            {
                                                                r.value = v;
                                                            }
                                                        });
                                                    commit_pins();
                                                }
                                            />
                                            <button
                                                class="icon-btn pin-remove"
                                                aria-label=t().day.pin_delete
                                                data-testid="pin-remove"
                                                on:click=move |_| remove_pin(key)
                                            >
                                                {icon(icon::X)}
                                            </button>
                                        </span>
                                    }
                                }
                            />
                            // ★ 上限に達したら出さない（押しても何も起きないボタンを作らない）
                            {move || {
                                (pin_rows.with(Vec::len) < MAX_PINS)
                                    .then(|| {
                                        view! {
                                            <button
                                                class="link-btn pin-add"
                                                aria-label=t().day.pin_add
                                                data-testid="pin-add"
                                                on:click=add_pin
                                            >
                                                "＋"
                                            </button>
                                        }
                                    })
                            }}
                        </div>
                    }
                        .into_any()
                } else {
                    // 閉じていても保存済みのピンは読める。マシンをセットするとき
                    // タップが要らない（種目メモの `.ex-note-read` と同じ作法）
                    (!pins.with(Vec::is_empty))
                        .then(|| {
                            view! {
                                <p class="pin-read" data-testid="pin-read">
                                    {move || {
                                        format!(
                                            "{} {}",
                                            t().day.pins,
                                            pins.with(|p| p.join("・")),
                                        )
                                    }}
                                </p>
                            }
                        })
                        .into_any()
                }
            }}

            // ── インターバル ──────────────────────────────────────────────────
            //
            // ★ ピンの**下**・種目メモの**上**。読み順が「準備（ピン → インターバル）
            //   → 観測（メモ）」になる。ピンと同じく**種目に貼り付く設定**なので隣に
            //   置き、その日のメモとはこの 2 段でスコープが分かれる。
            //
            // ★ 入口を増やさない。開閉はピン・種目メモと同じ `note_open` に相乗りする
            //   ので、**新しい 44px のタップ標的は 0 個**でカードの高さも 1px も増えない
            //   （`e2e/interval.spec.mjs` が `.card-head button` 0 件 /
            //   `.card-foot button` 2 個で固定している）。
            //   adr/ux/interval-seconds-on-the-exercise.md
            {move || {
                if note_open.get() {
                    view! {
                        <label class="interval-box" data-testid="interval-box">
                            <span class="interval-label">{t().day.interval}</span>
                            <input
                                class="interval-num"
                                type="text"
                                // ★ 整数秒なので `pattern` は付けない（回数欄と同じ）。
                                //   `type="number"` は使わない（中間状態が読めない）:
                                //   adr/ux/text-input-not-number.md
                                inputmode="numeric"
                                maxlength=MAX_INTERVAL_LEN.to_string()
                                value=interval_text.get_untracked()
                                data-testid="interval-value"
                                on:focusin=move |_| kb_focus(kb)
                                on:focusout=move |_| kb_blur(kb)
                                on:input=move |ev| {
                                    interval_text.set(event_target_value(&ev));
                                    commit_interval();
                                }
                            />
                            <span class="interval-unit">{t().day.interval_unit}</span>
                        </label>
                    }
                        .into_any()
                } else {
                    // 閉じていても保存済みの秒数は読める（ピンの `.pin-read` と同じ作法）
                    interval
                        .get()
                        .map(|sec| {
                            view! {
                                <p class="interval-read" data-testid="interval-read">
                                    {format!(
                                        "{} {}{}",
                                        t().day.interval,
                                        sec,
                                        t().day.interval_unit,
                                    )}
                                </p>
                            }
                        })
                        .into_any()
                }
            }}

            // ── 種目メモ ──────────────────────────────────────────────────────
            //
            // ★ セット行群の**下**に置く。`.last-row`（前回の記録）の直下に置くと
            //   12px --muted の行が 2 本続いて「前回の記録の続き」に読める（--muted は
            //   1 つしか無いので色で分けられない）。ここなら**字下げの有無**だけで
            //   「行のメモ（23px 字下げ）/ 種目のメモ（字下げなし）」が読め、ラベル文字が
            //   要らない。開いたときトグルの真上に現れるので、押した場所と近い
            {move || {
                if note_open.get() {
                    view! {
                        <label class="ex-note">
                            {t().day.note}
                            <input
                                type="text"
                                value=ex_note.get_untracked()
                                node_ref=ex_note_ref
                                aria-label=t().day.exercise_note
                                data-testid="exercise-note"
                                on:focusin=move |_| kb_focus(kb)
                                on:focusout=move |_| kb_blur(kb)
                                on:input=move |ev| {
                                    ex_note.set(event_target_value(&ev));
                                    commit();
                                }
                            />
                        </label>
                    }
                        .into_any()
                } else {
                    (!ex_note.get().trim().is_empty())
                        .then(|| {
                            view! {
                                <p class="ex-note-read" data-testid="exercise-note-read">
                                    {move || ex_note.get()}
                                </p>
                            }
                        })
                        .into_any()
                }
            }}

            // 前回比はセッション中に出さない。途中の不完全な合計を前回の完了セッションと
            // 比べても意味がないため（比較は推移タブで行う）
            //
            // ★ 外す導線はこのフッタの左端に畳む。専用の行を持たせない（カード 1 枚が
            //   その分だけ縦に縮む）ことと、右端の列から抜けることが目的。
            //   ラベルが「この種目」ではなく「この日」なのは、曖昧なのは主語ではなく
            //   スコープ（種目マスタから消えるのか、この日から外れるだけか）だから
            //
            // ★ メモの入口をここに畳むのは、カード内で 44px のタップ標的が**既に
            //   予算されている行がフッタだけ**だから。他のどこ（ヘッダ直下・`.last-row` の
            //   下・`+ セット` の隣に新しい行）に置いても 44px × カード枚数だけ縦に伸びる
            //   （5 種目で 220px）。フッタは既に 44px の .link-btn を抱えているので
            //   高さが 1px も増えない。横も 393px 幅で外す導線から 58px 空き、
            //   destructive-affordance-quiet-at-rest.md が事故として挙げた
            //   「+ セットと 41px・右端完全一致」より離れ、3 者が別の列（左端/中央/右端）に居る。
            //   adr/ux/exercise-and-set-notes-behind-one-toggle.md
            <footer class="card-foot" id=foot_dom_id(ex)>
                <button
                    class="link-btn card-remove"
                    data-testid="close-card"
                    on:click=request_close
                >
                    {t().day.remove_from_day}
                </button>
                <button
                    class="link-btn note-toggle"
                    aria-label=t().day.note
                    // ★ bool を渡さない。aria-expanded は列挙属性なので、真偽属性として
                    //   扱われると false のとき属性ごと消える（＝折りたためることが消える）
                    aria-expanded=move || if note_open.get() { "true" } else { "false" }
                    data-testid="note-toggle"
                    // ★ 開くとき: カード上端は固定のまま（決めた挙動 3）。ボタンが sticky の
                    //   帯の裏に入ったときだけ、隠れた分だけ見せる。
                    //   ★ 閉じるとき: 押した「メモ」ボタンの画面上の位置を保つ（決めた挙動 4）。
                    //   `viewport_top` は `note_open.set` の**前**（更新前の layout）に呼ぶ。
                    //   見出しが画面外に残るときだけカードを nearest で収める
                    on:click=move |_| {
                        let open = !note_open.get_untracked();
                        if open {
                            note_open.set(true);
                            scroll_into_view_if_needed(foot_dom_id(ex));
                        } else {
                            let before = viewport_top(&foot_dom_id(ex));
                            note_open.set(false);
                            match before {
                                Some(top) => {
                                    keep_in_place_then_reveal(foot_dom_id(ex), top, card_dom_id(ex))
                                }
                                None => scroll_into_view_if_needed(card_dom_id(ex)),
                            }
                        }
                    }
                >
                    {move || if note_open.get() { t().day.note_close } else { t().day.note_open }}
                </button>
                <span class="foot-total">
                    <span>{t().day.today_badge}</span>
                    <strong data-testid="today-metric">
                        {move || {
                            if is_cardio {
                                format!(
                                    "{}{}",
                                    fmt_metric(today_cardio_min()),
                                    t().core.unit_min,
                                )
                            } else {
                                fmt_metric(today_metric())
                            }
                        }}
                    </strong>
                </span>
            </footer>

            {move || {
                confirm_close
                    .get()
                    .then(|| {
                        view! {
                            <div class="warn-box" id=confirm_dom_id(ex)>
                                <p data-testid="close-card-warning">
                                    {t().day.remove_confirm}
                                </p>
                                <div class="sheet-actions">
                                    <button
                                        class="primary"
                                        data-testid="close-card-yes"
                                        on:click=move |_| close_card()
                                    >
                                        {t().day.remove_yes}
                                    </button>
                                    <button
                                        class="link-btn"
                                        data-testid="close-card-no"
                                        on:click=move |_| confirm_close.set(false)
                                    >
                                        {t().day.remove_no}
                                    </button>
                                </div>
                            </div>
                        }
                    })
            }}
        </article>
    }
}

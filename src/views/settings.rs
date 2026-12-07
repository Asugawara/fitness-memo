//! 設定タブ。トレーニングメニュー・部位グループ・種目の管理。
//!
//! 設計上の要点:
//!
//! - **部位の削除ガードはアーカイブ済み種目も所属種目に数える。** ここが緩むと
//!   アーカイブ済み種目の `group_id` が宙に浮き、カレンダーのドット色・部位別グラフ・
//!   今日タブの部位チップが**過去分だけ**壊れる。画面に出ていない種目が理由で削除できない
//!   のは分からないので、文言に件数を出す（「アーカイブ済み種目が 2 件あります」）
//! - **種目は「指標の種類」を持たない。** 加重 / 自重 / 時間の区別は種目名から読めるので、
//!   選ばせる意味が無かった。指標は `core::set_volume` の単一式に統一され、どの軸で
//!   見るかは推移タブの `Metric` が決める
//! - **アーカイブは論理削除。** 過去ログの `exercise_id` 参照を保つのが目的。アーカイブ済み
//!   種目は「種目を追加」シートには出ないが、推移タブの種目セレクタからは参照
//!   できる（過去データが参照不能になるのを防ぐ）
//! - **部位は 1 つずつ開く。** 一覧は既定で全部閉じていて、ヘッダを押すとその部位の種目
//!   だけが出る。名前と色の編集は右端の鉛筆から。ヘッダのタップ標的を「開閉」と「編集」の
//!   2 つに絞るのが要点で、44px のボタンを何個も並べると部位を見渡すという一覧本来の
//!   役目が潰れる（adr/ux/menu-groups-as-single-open-accordion.md）
//! - **並び替えの手段を持たない。** `Group.order` / `Exercise.order` はプリセットの宣言順
//!   → 以後は追加順で固定される。この order は設定タブの表示順だけでなく、記録タブ
//!   「種目を追加」シートの部位セクション順とその中の種目順、推移タブの種目セレクタも
//!   決めている（adr/ux/menu-groups-as-single-open-accordion.md）
//! - 編集フォームは一覧の外に置いた 1 枚のシートに集約する。一覧の中に入力欄を置くと、
//!   1 文字打つたびに `Db` が動いて一覧ごと作り直され、編集中の文字列が消える

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::core::{self, Drops, WeightLine, WeightLines};
use crate::i18n::Lang;
use crate::model::{
    Db, Exercise, ExerciseId, Group, GroupId, Label, LabelId, MAX_LABEL_LEN, MAX_LABELS, RoutineId,
};
use crate::storage;

use super::help::InstallHelpLink;
use super::icon::{self, icon};
use super::manual::ManualSection;
use super::routine::{RoutineEditor, routine_exercise_names};
use super::{
    SettingsPage, Sheet, cur_lang, ex_name, fmt_weight, grp_name, kb_blur, kb_focus, parse_weight,
    scroll_into_view_if_needed, t, use_db, use_drop_pct, use_drops, use_history_count, use_kb,
    use_lang, use_open_group, use_rest_pos, use_settings_page, use_steps, use_weight_lines,
};

/// 部位を追加するときの既定色。プリセットの 6 色を順に回す。
///
/// ★ 実体は `presets` にある。TSV の取り込みが作る新規部位にも同じ色を振るので、
/// wasm32 専用のこのモジュールに置いておくと `core` から引けない。
use crate::presets::COLOR_CHOICES;

// ── Db の更新（純粋な操作だけをここに集める） ───────────────────────────────

fn ordered_group_ids(db: &Db) -> Vec<GroupId> {
    let mut list: Vec<(u32, GroupId)> = db.groups.iter().map(|g| (g.order, g.id)).collect();
    list.sort_unstable();
    list.into_iter().map(|(_, id)| id).collect()
}

/// その部位の**アーカイブされていない**種目を表示順に。
fn ordered_exercise_ids(db: &Db, group: GroupId) -> Vec<ExerciseId> {
    let mut list: Vec<(u32, ExerciseId)> = db
        .exercises
        .iter()
        .filter(|e| e.group_id == group && !e.archived)
        .map(|e| (e.order, e.id))
        .collect();
    list.sort_unstable();
    list.into_iter().map(|(_, id)| id).collect()
}

/// アーカイブ済み種目を「部位の並び順 → 部位内の順」で。
///
/// 部位が見つからない種目（本来は削除ガードで起きない）は末尾に出す。どこからも
/// 見えなくなるより、ここに出して戻せるほうがよい。
fn archived_ids(db: &Db) -> Vec<ExerciseId> {
    let mut list: Vec<(u32, u32, ExerciseId)> = db
        .exercises
        .iter()
        .filter(|e| e.archived)
        .map(|e| {
            (
                db.group(e.group_id).map_or(u32::MAX, |g| g.order),
                e.order,
                e.id,
            )
        })
        .collect();
    list.sort_unstable();
    list.into_iter().map(|(_, _, id)| id).collect()
}

fn apply_group_order(db: &mut Db, ordered: &[GroupId]) {
    for (i, id) in ordered.iter().enumerate() {
        if let Some(g) = db.groups.iter_mut().find(|g| g.id == *id) {
            g.order = i as u32;
        }
    }
}

/// その部位の末尾に付けるための `order`。**アーカイブ済みも含めて**最大値の次を返す。
///
/// ★ 番号は詰め直さない。かつては「非アーカイブ → アーカイブ済み」で 0.. に振り直して
///   いたが、そうするとアーカイブした瞬間にその種目の元の位置が失われ、戻したときに
///   必ず末尾へ落ちる。並び替えの UI が無くなった今、そこでずれると直す手段が無い
///   （記録タブ「種目を追加」シートの並びも同じ `order` で決まる）。飛び番が空いても
///   `order` は相対順序にしか使わないので害はない。
fn next_order(db: &Db, group: GroupId) -> u32 {
    db.exercises
        .iter()
        .filter(|e| e.group_id == group)
        .map(|e| e.order)
        .max()
        .map_or(0, |m| m.saturating_add(1))
}

fn rename_group(db: &mut Db, id: GroupId, name: &str) {
    if let Some(g) = db.groups.iter_mut().find(|g| g.id == id) {
        g.name = name.to_string();
    }
}

fn set_group_color(db: &mut Db, id: GroupId, color: &str) {
    if let Some(g) = db.groups.iter_mut().find(|g| g.id == id) {
        g.color = color.to_string();
    }
}

/// ID は呼び側（イベントハンドラ）が採番して渡す。
///
/// `storage::alloc_id` は `web-sys` に触るので、ここで呼ぶと「Db の更新は純粋な操作
/// だけを集める」というこのセクションの前提が崩れる。
fn add_group(db: &mut Db, id: GroupId, name: String, color: String) {
    let order = db.groups.len() as u32;
    db.groups.push(Group {
        id,
        name,
        color,
        order,
    });
}

/// **アーカイブ済み種目も所属種目に数える**（`Db::exercise_ids_of_group` がアーカイブ込み）。
fn delete_group(db: &mut Db, id: GroupId) {
    if !db.exercise_ids_of_group(id).is_empty() {
        return;
    }
    db.groups.retain(|g| g.id != id);
    let ordered = ordered_group_ids(db);
    apply_group_order(db, &ordered);
}

fn rename_exercise(db: &mut Db, id: ExerciseId, name: &str) {
    if let Some(e) = db.exercises.iter_mut().find(|e| e.id == id) {
        e.name = name.to_string();
    }
}

/// ID は呼び側が採番して渡す（[`add_group`] と同じ理由）。
fn add_exercise(db: &mut Db, id: ExerciseId, group: GroupId, name: String) {
    let order = next_order(db, group);
    db.exercises.push(Exercise {
        id,
        name,
        group_id: group,
        order,
        archived: false,
        pins: Vec::new(),
        interval_sec: None,
        labels: Vec::new(),
        weight_steps: Vec::new(),
    });
}

fn set_exercise_group(db: &mut Db, id: ExerciseId, group: GroupId) {
    let Some(from) = db.exercise(id).map(|e| e.group_id) else {
        return;
    };
    if from == group {
        return;
    }
    // 移動先の末尾へ。移動元に空く飛び番は詰めない（[`next_order`] の注記を参照）
    let order = next_order(db, group);
    if let Some(e) = db.exercises.iter_mut().find(|e| e.id == id) {
        e.group_id = group;
        e.order = order;
    }
}

/// アーカイブ = 論理削除。過去ログの `exercise_id` 参照を保つ。
///
/// ★ `order` には触らない。アーカイブ中も元の位置を持ち続けることで、戻したときに
///   元いた場所へ帰る。並び替えの UI が無い以上、ここで末尾へ落とすと二度と直せない。
fn set_archived(db: &mut Db, id: ExerciseId, archived: bool) {
    if let Some(e) = db.exercises.iter_mut().find(|e| e.id == id) {
        e.archived = archived;
    }
}

// ── シート ──────────────────────────────────────────────────────────────────

/// シートで開いているもの。
///
/// 編集フォームを一覧の外の 1 枚に畳むことで、一覧が入力のたびに作り直されて編集中の
/// 文字列が消えるのを構造的に防ぐ（このクロージャは `editor` だけを購読する）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Editor {
    Group(GroupId),
    NewGroup,
    Exercise(ExerciseId),
    NewExercise(GroupId),
    Routine(RoutineId),
    NewRoutine,
}

/// シートの見出し。閉じている（`None`）ときは空文字。
///
/// ★ シートは常時マウントなので、閉じている間もこれが呼ばれる。空文字で構わない
/// （`aria-label` も見出しも、閉じた `<dialog>` は支援技術から辿れない）。
fn editor_title(target: Option<Editor>) -> &'static str {
    match target {
        Some(Editor::Group(_)) => t().settings.edit_group,
        Some(Editor::NewGroup) => t().settings.add_group,
        Some(Editor::Exercise(_)) => t().settings.edit_exercise,
        Some(Editor::NewExercise(_)) => t().settings.add_exercise,
        Some(Editor::Routine(_)) => t().settings.edit_routine,
        Some(Editor::NewRoutine) => t().settings.add_routine,
        None => "",
    }
}

/// 部位カードの DOM id。開いた部位を画面に入れるために引く。
fn grp_dom_id(group: GroupId) -> String {
    format!("grp-{group}")
}

/// 設定トップの節 1 行。押すと節へ入る（または対応するシートを開く）。
///
/// ★ 右端の数は「その節に何件あるか」。0 件でも出す — 「まだ 0 件」が読めることが、
/// 入って初めて空だと分かるより速い。`None` を渡す行（シートを開くだけの行）は出さない。
fn section_row(
    label: &'static str,
    count: Option<Signal<String>>,
    testid: &'static str,
    open: impl Fn() + 'static,
) -> impl IntoView {
    view! {
        <button class="row" data-testid=testid on:click=move |_| open()>
            <span class="row-label">{label}</span>
            {count
                .map(|c| view! { <span class="row-count muted">{move || c.get()}</span> })}
            // シェブロンは「押すと先がある」ことだけを示す。部位ヘッダのものと同じ向き
            {icon(icon::CHEVRON_RIGHT)}
        </button>
    }
}

/// 節の見出し + 「‹ 設定」。**節の中では h1 がその節名**になる（h1 は常に画面に 1 つ）。
fn back_head(title: &'static str, back: impl Fn() + 'static) -> impl IntoView {
    view! {
        <header class="settings-head">
            <button class="icon-btn" aria-label=t().settings.back data-testid="settings-back"
                on:click=move |_| back()>
                {icon(icon::CHEVRON_LEFT)}
            </button>
            <h1>{title}</h1>
        </header>
    }
}

/// 選択肢ボタン 1 個。今は部位の選択にだけ使う。
fn opt_button(
    label: String,
    testid: &'static str,
    selected: impl Fn() -> bool + Send + Sync + 'static,
    pick: impl Fn() + 'static,
) -> impl IntoView {
    view! {
        <button
            class="opt"
            class:on=move || selected()
            data-testid=testid
            on:click=move |_| pick()
        >
            {label}
        </button>
    }
}

// ── 画面 ────────────────────────────────────────────────────────────────────

#[component]
pub fn Settings() -> impl IntoView {
    // ★ 文言は本体の先頭で 1 回だけ引く（`views::t` の doc を参照）。
    //   言語シグナルは購読しない — 切り替えの反映は `App` が画面ごと作り直して起こす
    let t = t();
    let lang = use_lang();
    let hist = use_history_count();
    let drops = use_drops();
    let drop_pct = use_drop_pct();
    let steps = use_steps();
    let rest_pos = use_rest_pos();
    let lines = use_weight_lines();
    // ★ 落とし幅の入力欄のため。キーボードが開くとタブ帯を隠す仕組みに乗せる
    //   （adr/pwa/hide-tabs-when-keyboard-open.md）
    let kb = use_kb();
    let db = use_db();
    let editor: RwSignal<Option<Editor>> = RwSignal::new(None);
    let backup_open = RwSignal::new(false);

    // 開いている部位。**1 つだけ開く**（adr/ux/menu-groups-as-single-open-accordion.md）。シグナル自体は `App` が持つ
    // （タブを往復しても閉じないため。理由は `OpenGroupCtx` の doc を参照）。
    // `Db` とは無関係なので、改名や色変更で閉じることもない
    let open_group = use_open_group();

    // ★ 開いた部位は必ず画面に入れる。`open_group.set(..)` するだけでは、一覧の**下**に
    //   あるアーカイブ済みセクションから戻したときや、末尾に作られた新規部位が
    //   「画面の外で開く」だけになり、自動展開が塞いだはずの「どこへ行ったか分からない」
    //   がそのまま残る。`block: nearest` なので、タップして開いただけの部位は動かない
    Effect::new(move |_| {
        if let Some(id) = open_group.get() {
            scroll_into_view_if_needed(grp_dom_id(id));
        }
    });

    let group_ids = Memo::new(move |_| db.with(ordered_group_ids));
    let archived = Memo::new(move |_| db.with(archived_ids));
    // メニューは `Vec` の順がそのまま表示順（`order` を持たない）
    let routine_ids =
        Memo::new(move |_| db.with(|d| d.routines.iter().map(|r| r.id).collect::<Vec<_>>()));

    // 開いているページ。シグナル自体は `App` が持つ（`OpenGroupCtx` と同じ理由 —
    // タブを往復してもトップへ戻されない）
    let page = use_settings_page();
    // 節へ入る / 戻る。
    //
    // ★ 編集シートを閉じるのは**保険**。シートは modal（`show_modal()`）で開いている間は
    //   背景が inert なので、この経路は今の UI からは踏めない（E2E で確認した）。それでも
    //   書くのは、ページを替える口がここ 1 つだからで、非 modal な導線を足した誰かが
    //   「別の節に居るのに前の節の編集シートが載っている」を作らずに済む。
    let go = move |to: SettingsPage| {
        editor.set(None);
        page.set(to);
    };

    view! {
        <section class="settings" data-testid="screen-settings">
            // プリセットの投入は初回起動時に storage::load が済ませる。再投入の導線は持たない
            // （改名済みプリセットが別種目として復活する挙動があり、得より害が大きかった）
            //
            // ★ この画面は**節の一覧が入口**（adr/ux/settings-as-a-list-of-sections.md）。
            //   4 つを 1 画面に縦積みしていた頃は、メニューを 1 本足すのに 6 部位 28 種目の
            //   一覧を跨いでスクロールすることになっていた。
            //   h1 は常に 1 つ（記録タブと同じ規則、adr/ux/focus-ring-and-heading-order.md）。
            //   節の中では h1 がその節名になり、左上に「‹ 設定」が出る
            {move || match page.get() {
                SettingsPage::Root => {
                    view! {
                        <header class="settings-head">
                            <h1>{t.settings.title}</h1>
                        </header>

                        <div class="rows" data-testid="settings-rows">
                            // ★ 先頭に置く。データを失う前に見つけてもらう必要があるので、
                            //   ここだけは他の節より上（旧レイアウトの sticky と同じ意図）
                            {section_row(
                                t.settings.row_backup,
                                None,
                                "open-backup",
                                move || {
                                    editor.set(None);
                                    backup_open.set(true);
                                },
                            )}
                            {section_row(
                                t.settings.row_routines,
                                Some(Signal::derive(move || routine_ids.get().len().to_string())),
                                "settings-row-routines",
                                move || go(SettingsPage::Routines),
                            )}
                            {section_row(
                                t.settings.row_exercises,
                                Some(
                                    Signal::derive(move || {
                                        db.with(|d| d.exercises.iter().filter(|e| !e.archived).count())
                                            .to_string()
                                    }),
                                ),
                                "settings-row-exercises",
                                move || go(SettingsPage::Exercises),
                            )}
                            // ★ 種目の直後。種目の編集シートにも同じ幅の欄があるので、
                            //   「種目の刻み」を探す導線が隣り合う。右端は全体の重量の幅
                            {section_row(
                                t.settings.row_steps,
                                Some(
                                    Signal::derive(move || {
                                        let w = steps.with(|s| core::active_steps(&s.weight));
                                        if w.is_empty() {
                                            t.settings.steps_none.to_string()
                                        } else {
                                            let list: Vec<String> =
                                                w.iter().map(|v| fmt_weight(*v)).collect();
                                            format!("{} kg", list.join(" / "))
                                        }
                                    }),
                                ),
                                "settings-row-steps",
                                move || go(SettingsPage::Steps),
                            )}
                            // ★ 表示の好みなので、データ（メニュー / 種目）の後・
                            //   常設導線（ホーム画面追加）と言語の前。並びは探しに来る頻度順で、
                            //   これは言語より高くバックアップ / 種目より低い
                            //   （adr/ux/past-records-by-date-with-a-count-setting.md）
                            // ★ 右端は件数ではなく現在値。ただし素の数字だと「種目 28」と
                            //   同じ件数に見えるので単位を付ける（言語行の endonym と同じで、
                            //   行の値とセグメントのラベルに**同じ関数**を使う）
                            // ★ ± ボタンの行の隣。どちらも入力欄の操作の見え方に関わる
                            {section_row(
                                t.settings.row_rest_pos,
                                Some(Signal::derive(move || {
                                    let s = &cur_lang().strings().settings;
                                    match rest_pos.get() {
                                        core::RestPos::Card => s.rest_pos_card,
                                        core::RestPos::Bottom => s.rest_pos_bottom,
                                    }
                                    .to_string()
                                })),
                                "settings-row-rest-pos",
                                move || go(SettingsPage::RestPos),
                            )}
                            {section_row(
                                t.settings.row_history,
                                Some(
                                    Signal::derive(move || {
                                        cur_lang().n_past_sessions(hist.get())
                                    }),
                                ),
                                "settings-row-history",
                                move || go(SettingsPage::History),
                            )}
                            // ★ 表示数の隣。どちらも「推移 / カードの見せ方」で、
                            //   探しに来る頻度も同じ（一度決めたら触らない）。
                            //   右端は件数ではなく現在値（表示数 / 言語と同じ形）
                            {section_row(
                                t.settings.row_drop_sets,
                                Some(
                                    Signal::derive(move || {
                                        let s = &cur_lang().strings().settings;
                                        if drops.get() == Drops::Include {
                                            s.drop_sets_include.to_string()
                                        } else {
                                            s.drop_sets_exclude.to_string()
                                        }
                                    }),
                                ),
                                "settings-row-drop-sets",
                                move || go(SettingsPage::DropSets),
                            )}
                            // 表示数・ドロップセットと同じ「推移の見せ方」の帯。右端は現在値
                            {section_row(
                                t.settings.row_weight_line,
                                Some(Signal::derive(move || cur_lang().weight_line_summary(lines.get()))),
                                "settings-row-weight-line",
                                move || go(SettingsPage::WeightLine),
                            )}
                            // 手順シートを開くだけなので、節ではなく行として並べる
                            <InstallHelpLink />
                            // 一生に数回読むものなので下寄りだが、性格が近いヘルプの行と
                            // 隣接させて 1 つの帯にする（計画「2. マニュアル UI」）
                            {section_row(
                                t.manual.row_label,
                                None,
                                "settings-row-manual",
                                move || go(SettingsPage::Manual),
                            )}
                            // ★ 末尾に置く。先頭はデータを失う前に見つけてもらう必要がある
                            //   エクスポート / インポートで固定されているし、言語は
                            //   一生に一度の操作なので探しに来る頻度が最も低い。
                            //   ★ 右端は件数ではなく**現在値**（iOS の設定アプリと同じ形）。
                            //     表記は必ず endonym — 「Japanese」と英語で書くと、
                            //     英語を読めない人が自分の言語を選べない
                            {section_row(
                                t.settings.row_language,
                                Some(Signal::derive(move || lang.get().endonym().to_string())),
                                "settings-row-language",
                                move || go(SettingsPage::Language),
                            )}
                        </div>
                    }
                        .into_any()
                }
                SettingsPage::Language => {
                    // ★ 同値ガード。`set` は同値でも購読者へ通知するので、素で書くと
                    //   選択済みの言語を押すたびに画面が丸ごと作り直される
                    //   （`DateCtx::open` / `TabCtx::switch` と同じ規則）
                    let pick = move |l: Lang| {
                        if lang.get_untracked() == l {
                            return;
                        }
                        storage::save_lang(l);
                        lang.set(l);
                    };
                    view! {
                        {back_head(t.settings.row_language, move || go(SettingsPage::Root))}

                        // ★ `.segmented` は推移タブの指標 / 期間と同じ既存部品。
                        //   新しい CSS もアイコンも足さずに「2 択のうち今どちらか」が絵に出る
                        <div
                            class="segmented"
                            role="group"
                            aria-label=t.settings.row_language
                            data-testid="lang-select"
                        >
                            {Lang::CHOICES
                                .into_iter()
                                .map(|(l, endonym)| {
                                    view! {
                                        <button
                                            class="seg-btn"
                                            class:active=move || lang.get() == l
                                            aria-pressed=move || (lang.get() == l).to_string()
                                            data-testid="lang-btn"
                                            data-lang=l.tag()
                                            on:click=move |_| pick(l)
                                        >
                                            {endonym}
                                        </button>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>

                        <p class="settings-note muted" data-testid="lang-note">
                            {t.settings.language_note}
                        </p>
                    }
                        .into_any()
                }
                SettingsPage::History => {
                    // 言語ページと同じ形（同値ガード → 保存 → シグナル）。
                    //
                    // ★ 同値ガードの効き目はこちらでは「無駄な localStorage 書き込みを
                    //   飛ばす」こと。言語と違って画面の作り直しは起きない
                    //   （文言を差し替えないので）
                    let pick = move |n: usize| {
                        if hist.get_untracked() == n {
                            return;
                        }
                        storage::save_history(n);
                        hist.set(n);
                    };
                    view! {
                        {back_head(t.settings.row_history, move || go(SettingsPage::Root))}

                        // ★ 言語ページ / 推移タブと同じ `.segmented`。`.seg-btn { flex: 1 }`
                        //   なので 3 等分は無調整（推移タブの期間が 5 択で成立している）
                        <div
                            class="segmented"
                            role="group"
                            aria-label=t.settings.row_history
                            data-testid="history-select"
                        >
                            {(1..=crate::core::MAX_HISTORY)
                                .map(|n| {
                                    view! {
                                        <button
                                            class="seg-btn"
                                            class:active=move || hist.get() == n
                                            aria-pressed=move || (hist.get() == n).to_string()
                                            data-testid="history-btn"
                                            data-count=n
                                            on:click=move |_| pick(n)
                                        >
                                            {cur_lang().n_past_sessions(n)}
                                        </button>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>

                        <p class="settings-note muted" data-testid="history-note">
                            {t.settings.history_note}
                        </p>
                    }
                        .into_any()
                }
                SettingsPage::DropSets => {
                    // 言語 / 表示数ページと同じ形（同値ガード → 保存 → シグナル）
                    let pick = move |d: Drops| {
                        if drops.get_untracked() == d {
                            return;
                        }
                        storage::save_drops(d);
                        drops.set(d);
                    };
                    view! {
                        {back_head(t.settings.row_drop_sets, move || go(SettingsPage::Root))}

                        // ★ 言語ページと同じ 2 択の `.segmented`。**「含めない」を左に置く**
                        //   （既定が左、というのは期間 / 表示数セレクタが軽い順に並ぶのと
                        //   同じ流儀）
                        <div
                            class="segmented"
                            role="group"
                            aria-label=t.settings.row_drop_sets
                            data-testid="drop-sets-select"
                        >
                            {[
                                (Drops::Exclude, t.settings.drop_sets_exclude),
                                (Drops::Include, t.settings.drop_sets_include),
                            ]
                                .into_iter()
                                .map(|(d, label)| {
                                    view! {
                                        <button
                                            class="seg-btn"
                                            class:active=move || drops.get() == d
                                            aria-pressed=move || (drops.get() == d).to_string()
                                            data-testid="drop-sets-btn"
                                            data-drops=if d == Drops::Include {
                                                "include"
                                            } else {
                                                "exclude"
                                            }
                                            on:click=move |_| pick(d)
                                        >
                                            {label}
                                        </button>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>

                        <p class="settings-note muted" data-testid="drop-sets-note">
                            {t.settings.drop_sets_note}
                        </p>

                        // ── 落とし幅（%）──────────────────────────────────────
                        //
                        // ★ 同じ節に置く。「含めるか」と「何 % 落とすか」はどちらも
                        //   ドロップセットの設定で、別の行に分けると設定タブのトップが
                        //   1 つの機能で 2 行を食う（adr/ux/settings-as-a-list-of-sections.md）。
                        // ★ セグメントにしない。刻みは人によって違う（10 / 12.5 / 20 …）
                        //   ので、選択肢を先に決めると必ず外れる。自由入力にする
                        <div class="pct-box" data-testid="drop-pct-box">
                            <span class="pct-label">{t.settings.drop_pct_label}</span>
                            <input
                                class="num"
                                type="text"
                                // ★ 保存は数値だが入力欄は文字列。`type="number"` は
                                //   空欄と "1." を保持できない（adr/ux/text-input-not-number.md）
                                inputmode="decimal"
                                pattern="[0-9]*([.,][0-9]*)?"
                                value=move || fmt_weight(drop_pct.get())
                                aria-label=t.settings.drop_pct_label
                                data-testid="drop-pct"
                                on:focusin=move |_| kb_focus(kb)
                                on:focusout=move |_| kb_blur(kb)
                                // ★ **`on:input` ではなく `on:change`。** 保存は
                                //   `localStorage` の read-modify-write（同期・ディスク
                                //   backed）なので、打鍵ごとに走らせると `12.5` の 4 打鍵で
                                //   4 往復する。この節以外の設定は全部クリック 1 回きりで、
                                //   `storage` 側の doc もそれを前提に debounce を持たない
                                on:change=move |ev| {
                                    let raw = event_target_value(&ev);
                                    // ★ 空欄は既定へ戻す。0 と空欄は違う（0 は
                                    //   「落とさない」という有効な選択）
                                    let next = if raw.trim().is_empty() {
                                        crate::core::DEFAULT_DROP_PCT
                                    } else {
                                        crate::core::drop_pct(Some(parse_weight(&raw) as f64))
                                    };
                                    storage::save_drop_pct(next);
                                    drop_pct.set(next);
                                }
                            />
                            <span class="pct-unit">"%"</span>
                        </div>

                        <p class="settings-note muted" data-testid="drop-pct-note">
                            {t.settings.drop_pct_note}
                        </p>
                    }
                        .into_any()
                }
                SettingsPage::RestPos => {
                    // 言語 / 表示数ページと同じ形（同値ガード → 保存 → シグナル）
                    let pick = move |p: core::RestPos| {
                        if rest_pos.get_untracked() == p {
                            return;
                        }
                        storage::save_rest_pos(p);
                        rest_pos.set(p);
                    };
                    view! {
                        {back_head(t.settings.row_rest_pos, move || go(SettingsPage::Root))}

                        // ★ 2 択の `.segmented`。左が既定（「カードの見出し」）
                        <div
                            class="segmented"
                            role="group"
                            aria-label=t.settings.row_rest_pos
                            data-testid="rest-pos-select"
                        >
                            {[
                                (core::RestPos::Card, t.settings.rest_pos_card),
                                (core::RestPos::Bottom, t.settings.rest_pos_bottom),
                            ]
                                .into_iter()
                                .map(|(p, label)| {
                                    view! {
                                        <button
                                            class="seg-btn"
                                            class:active=move || rest_pos.get() == p
                                            aria-pressed=move || (rest_pos.get() == p).to_string()
                                            data-testid="rest-pos-btn"
                                            data-pos=p.tag()
                                            on:click=move |_| pick(p)
                                        >
                                            {label}
                                        </button>
                                    }
                                })
                                .collect::<Vec<_>>()}
                        </div>

                        <p class="settings-note muted" data-testid="rest-pos-note">
                            {t.settings.rest_pos_note}
                        </p>
                    }
                        .into_any()
                }
                SettingsPage::Steps => {
                    // ── ± ボタンの幅（adr/ux/tap-clears-the-number-and-steps-above-the-field.md）──
                    //
                    // ★ 枠は打った順のまま持つ（`"1.25,,5"` の空欄も位置を保つ）。並べ替えは
                    //   箱を作るときだけ（`core::active_steps`）。打っている最中に枠の中身が
                    //   入れ替わると、今打っている欄が別の枠へ飛ぶため。
                    // ★ `on:change` で保存する（落とし幅と同じ理由。打鍵ごとに localStorage
                    //   へ書かない）。
                    let weight_slots = (0..core::MAX_STEPS)
                        .map(|i| {
                            let text = steps.with_untracked(|s| {
                                s.weight[i].map(fmt_weight).unwrap_or_default()
                            });
                            view! {
                                <input
                                    class="num"
                                    type="text"
                                    // ★ 数字キーパッドに倒す。小数点は `inputmode=decimal`
                                    inputmode="decimal"
                                    pattern="[0-9]*([.,][0-9]*)?"
                                    value=text
                                    aria-label=t.settings.steps_weight
                                    data-testid="steps-weight-input"
                                    on:focusin=move |_| kb_focus(kb)
                                    on:focusout=move |_| kb_blur(kb)
                                    on:change=move |ev| {
                                        let next = core::parse_weight_step(&event_target_value(&ev));
                                        steps.update(|s| s.weight[i] = next);
                                        storage::save_weight_steps(
                                            &steps.with_untracked(|s| s.weight),
                                        );
                                    }
                                />
                            }
                        })
                        .collect::<Vec<_>>();
                    let reps_slots = (0..core::MAX_STEPS)
                        .map(|i| {
                            let text = steps.with_untracked(|s| {
                                s.reps[i].map(|r| r.to_string()).unwrap_or_default()
                            });
                            view! {
                                <input
                                    class="num"
                                    type="text"
                                    inputmode="numeric"
                                    value=text
                                    aria-label=t.settings.steps_reps
                                    data-testid="steps-reps-input"
                                    on:focusin=move |_| kb_focus(kb)
                                    on:focusout=move |_| kb_blur(kb)
                                    on:change=move |ev| {
                                        let next = core::parse_reps_step(&event_target_value(&ev));
                                        steps.update(|s| s.reps[i] = next);
                                        storage::save_reps_steps(
                                            &steps.with_untracked(|s| s.reps),
                                        );
                                    }
                                />
                            }
                        })
                        .collect::<Vec<_>>();
                    // ★ 位置。言語ページと同じ同値ガード → 保存 → シグナル（`pick` の規則）。
                    //   並びは画面の並びと同じ（左端 / 欄の上 / 右端）
                    let pick_side = move |side: core::StepperSide| {
                        if steps.with_untracked(|s| s.side) == side {
                            return;
                        }
                        storage::save_stepper_side(side);
                        steps.update(|s| s.side = side);
                    };
                    let side_buttons = [
                        (core::StepperSide::Left, t.settings.side_left),
                        (core::StepperSide::Above, t.settings.side_above),
                        (core::StepperSide::Right, t.settings.side_right),
                        (core::StepperSide::Keyboard, t.settings.side_keyboard),
                    ]
                    .into_iter()
                    .map(|(side, label)| {
                        view! {
                            <button
                                class="seg-btn"
                                class:active=move || steps.with(|s| s.side == side)
                                aria-pressed=move || steps.with(|s| (s.side == side).to_string())
                                data-testid="steps-side-btn"
                                data-side=side.tag()
                                on:click=move |_| pick_side(side)
                            >
                                {label}
                            </button>
                        }
                    })
                    .collect::<Vec<_>>();
                    view! {
                        {back_head(t.settings.row_steps, move || go(SettingsPage::Root))}

                        <p class="settings-note muted">{t.settings.steps_side}</p>
                        <div
                            class="segmented"
                            role="group"
                            aria-label=t.settings.steps_side
                            data-testid="steps-side"
                        >
                            {side_buttons}
                        </div>
                        <p class="settings-note muted" data-testid="steps-side-note">
                            {t.settings.steps_side_note}
                        </p>

                        <p class="settings-note muted" data-testid="steps-note">
                            {t.settings.steps_note}
                        </p>

                        <div class="pct-box" data-testid="steps-weight-box">
                            <span class="pct-label">{t.settings.steps_weight}</span>
                            {weight_slots}
                        </div>

                        <div class="pct-box" data-testid="steps-reps-box">
                            <span class="pct-label">{t.settings.steps_reps}</span>
                            {reps_slots}
                        </div>

                        <p class="settings-note muted" data-testid="steps-exercise-note">
                            {t.settings.steps_exercise_note}
                        </p>
                    }
                        .into_any()
                }
                SettingsPage::WeightLine => {
                    // 3 行（3M / 6M / 1Y）を 1 つの配列から作る。fn ポインタで
                    // getter / setter を持つ（マークアップを 3 回複製しない）
                    type Get = fn(&WeightLines) -> WeightLine;
                    type Set = fn(&mut WeightLines, WeightLine);
                    const ROWS: [(&str, &str, Get, Set); 3] = [
                        ("3m", "3M", |w| w.m3, |w, l| w.m3 = l),
                        ("6m", "6M", |w| w.m6, |w, l| w.m6 = l),
                        ("1y", "1Y", |w| w.y1, |w, l| w.y1 = l),
                    ];
                    // 言語 / 表示数ページと同じ形（同値ガード → 保存 → シグナル）
                    let pick = move |set: Set, l: WeightLine| {
                        let mut next = lines.get_untracked();
                        set(&mut next, l);
                        if next == lines.get_untracked() {
                            return;
                        }
                        storage::save_weight_lines(next);
                        lines.set(next);
                    };
                    view! {
                        {back_head(t.settings.row_weight_line, move || go(SettingsPage::Root))}

                        {ROWS
                            .into_iter()
                            .map(|(period, period_label, get, set)| {
                                view! {
                                    <div
                                        class="wline-row"
                                        data-testid="weight-line-row"
                                        data-period=period
                                    >
                                        <span class="wline-label">{period_label}</span>
                                        <div
                                            class="segmented"
                                            role="group"
                                            aria-label=cur_lang().weight_line_for(period_label)
                                            data-testid="weight-line-select"
                                        >
                                            {[
                                                (WeightLine::Daily, t.settings.weight_line_daily, "daily"),
                                                (WeightLine::Weekly, t.settings.weight_line_weekly, "weekly"),
                                            ]
                                                .into_iter()
                                                .map(|(l, label, line_attr)| {
                                                    view! {
                                                        <button
                                                            class="seg-btn"
                                                            class:active=move || get(&lines.get()) == l
                                                            aria-pressed=move || {
                                                                (get(&lines.get()) == l).to_string()
                                                            }
                                                            data-testid="weight-line-btn"
                                                            data-period=period
                                                            data-line=line_attr
                                                            on:click=move |_| pick(set, l)
                                                        >
                                                            {label}
                                                        </button>
                                                    }
                                                })
                                                .collect::<Vec<_>>()}
                                        </div>
                                    </div>
                                }
                            })
                            .collect::<Vec<_>>()}

                        <p class="settings-note muted" data-testid="weight-line-note">
                            {t.settings.weight_line_note}
                        </p>
                    }
                        .into_any()
                }
                SettingsPage::Routines => {
                    view! {
                        {back_head(t.settings.row_routines, move || go(SettingsPage::Root))}

                        <For
                            each=move || routine_ids.get()
                            key=|id| *id
                            children=move |id| view! { <RoutineBlock routine=id editor=editor /> }
                        />
                        {move || {
                            routine_ids
                                .get()
                                .is_empty()
                                .then(|| {
                                    view! {
                                        <p class="settings-note muted" data-testid="routines-empty">
                                            {t.settings.routines_empty}
                                        </p>
                                    }
                                })
                        }}
                        <div class="add-wrap">
                            <button
                                class="secondary"
                                data-testid="settings-add-routine"
                                on:click=move |_| editor.set(Some(Editor::NewRoutine))
                            >
                                {t.settings.add_routine_cta}
                            </button>
                        </div>
                    }
                        .into_any()
                }
                SettingsPage::Exercises => {
                    view! {
                        {back_head(t.settings.row_exercises, move || go(SettingsPage::Root))}

                        <p class="settings-note muted">
                            {t.settings.archive_note}
                        </p>
                        <For
                            each=move || group_ids.get()
                            key=|id| *id
                            children=move |id| {
                                view! { <GroupBlock group=id editor=editor open_group=open_group /> }
                            }
                        />

                        <div class="add-wrap">
                            <button
                                class="secondary"
                                data-testid="settings-add-group"
                                on:click=move |_| editor.set(Some(Editor::NewGroup))
                            >
                                {t.settings.add_group_cta}
                            </button>
                        </div>

                        {move || {
                            let ids = archived.get();
                            (!ids.is_empty())
                                .then(|| view! { <ArchivedSection ids=ids open_group=open_group /> })
                        }}
                    }
                        .into_any()
                }
                SettingsPage::Manual => {
                    view! {
                        {back_head(t.manual.row_label, move || go(SettingsPage::Root))}
                        <ManualSection />
                    }
                        .into_any()
                }
            }}

            <super::backup::BackupSheet open=backup_open />

            // 見出しと中身はどちらも `editor` から引く。★ シートは常時マウントなので、
            // 閉じている間（`editor` が None）は見出しが空文字・中身が無しになる
            <Sheet
                open=Signal::derive(move || editor.get().is_some())
                on_close=Callback::new(move |_| editor.set(None))
                title=Signal::derive(move || editor_title(editor.get()).to_string())
                testid="settings-sheet"
                close_testid="settings-sheet-close"
            >
                {move || {
                    editor
                        .get()
                        .map(|target| match target {
                            Editor::Group(id) => {
                                view! { <GroupEditor id=id editor=editor open_group=open_group /> }
                                    .into_any()
                            }
                            Editor::NewGroup => {
                                view! { <NewGroupEditor editor=editor open_group=open_group /> }
                                    .into_any()
                            }
                            Editor::Exercise(id) => {
                                view! {
                                    <ExerciseEditor id=id editor=editor open_group=open_group />
                                }
                                    .into_any()
                            }
                            Editor::NewExercise(group) => {
                                view! {
                                    <NewExerciseEditor
                                        group=group
                                        editor=editor
                                        open_group=open_group
                                    />
                                }
                                    .into_any()
                            }
                            Editor::Routine(id) => {
                                view! {
                                    <RoutineEditor
                                        id=Some(id)
                                        on_close=Callback::new(move |_| editor.set(None))
                                    />
                                }
                                    .into_any()
                            }
                            Editor::NewRoutine => {
                                view! {
                                    <RoutineEditor
                                        id=None
                                        on_close=Callback::new(move |_| editor.set(None))
                                    />
                                }
                                    .into_any()
                            }
                        })
                }}
            </Sheet>
        </section>
    }
}

/// メニュー 1 本ぶん。**行全体が編集シートを開くボタン。**
///
/// ★ 部位のようなアコーディオンにしない。部位に開閉が要るのは 28 種目を畳むためで、
/// メニューは 4〜6 種目なので 2 段の 1 行に収まる。開いても中に操作は無いので、
/// 「開く」と「編集」を分けるとタップが 1 つ増えるだけになる。
#[component]
fn RoutineBlock(routine: RoutineId, editor: RwSignal<Option<Editor>>) -> impl IntoView {
    let db = use_db();

    let name = Memo::new(move |_| {
        db.with(|d| d.routine(routine).map(|r| r.name.clone()))
            .unwrap_or_default()
    });
    let names = Memo::new(move |_| db.with(|d| routine_exercise_names(d, routine)));
    // ★ 件数は**記録タブで実際に開く数**を出す。`names` の長さ（保存されている種目の数）を
    //   出すと、アーカイブ済みを 1 つ含むだけで「2 種目」と書いてあるのに 1 枚しか開かない
    //   ことになる。判定は `core::expandable_count` に聞く（同じ条件を書き写さない）
    let open_count = Memo::new(move |_| db.with(|d| crate::core::expandable_count(d, routine)));
    // 名前は出すのに開かない種目（＝アーカイブ済み）の数。0 なら注記を出さない
    let hidden = Memo::new(move |_| names.get().len().saturating_sub(open_count.get()));

    view! {
        <section class="card rtn" data-testid="routine-item">
            <button
                class="rtn-open"
                data-testid="routine-open"
                on:click=move |_| editor.set(Some(Editor::Routine(routine)))
            >
                <span class="rtn-head">
                    <b data-testid="routine-name">
                        {move || {
                            let n = name.get();
                            if n.trim().is_empty() { t().settings.unnamed.to_string() } else { n }
                        }}
                    </b>
                    <i class="muted" data-testid="routine-count">
                        {move || cur_lang().n_exercises(open_count.get())}
                    </i>
                </span>
                // ★ 名前はアーカイブ済みも出す。アーカイブは可逆なので、ここで隠すと
                //   「入れたはずの種目が無い」に見える。件数と食い違う分は下の注記で説明する
                <span class="rtn-names muted" data-testid="routine-names">
                    {move || names.get().join(", ")}
                </span>
                {move || {
                    // ★ 出ない理由は必ず画面に出す。無いと「作ったのに使えない」原因を
                    //   探しようがない（記録タブ側には何も出せない — 行ごと消えるので）
                    if open_count.get() == 0 {
                        return Some(
                            view! {
                                <span class="rtn-warn" data-testid="routine-unusable">
                                    {t().settings.no_usable_exercise}
                                </span>
                            }
                                .into_any(),
                        );
                    }
                    let n = hidden.get();
                    (n > 0)
                        .then(|| {
                            view! {
                                <span class="rtn-warn" data-testid="routine-partial">
                                    {cur_lang().archived_only(n)}
                                </span>
                            }
                                .into_any()
                        })
                }}
            </button>
        </section>
    }
}

/// 部位 1 つぶん（ヘッダ + **開いているときだけ**種目一覧）。
#[component]
fn GroupBlock(
    group: GroupId,
    editor: RwSignal<Option<Editor>>,
    open_group: RwSignal<Option<GroupId>>,
) -> impl IntoView {
    let db = use_db();

    let name = Memo::new(move |_| {
        db.with(|d| d.group(group).map(|g| grp_name(g).to_string()))
            .unwrap_or_default()
    });
    let color = Memo::new(move |_| {
        db.with(|d| d.group(group).map(|g| g.color.clone()))
            .unwrap_or_default()
    });
    // 閉じていても件数はヘッダに出すので、`open` の外で購読する
    let ex_ids = Memo::new(move |_| db.with(|d| ordered_exercise_ids(d, group)));

    // ★ `Memo` にする。`open_group.get() == Some(group)` を生クロージャで書くと、
    //   どの部位を開いても部位の数だけ再評価が走る
    let open = Memo::new(move |_| open_group.get() == Some(group));

    view! {
        <section class="card grp" id=grp_dom_id(group) data-testid="group-item">
            <header class="card-head">
                // ★ ヘッダ幅のほぼ全部を占める 1 個のボタン。押し損ねようがない大きさにする。
                //   シェブロンを左端に置くのは、開閉状態が縦一列でスキャンでき、右端を
                //   「操作（鉛筆）」に空けられるから。左 = 状態 / 右 = アクションの分離。
                // ★ <details>/<summary> を使わないのは、<summary> が interactive content で
                //   中に鉛筆ボタンを置けないため（不正 HTML で、iOS Safari では子ボタンの
                //   クリックが summary の既定動作にも届く）。help.rs の InstallBanner が
                //   同じ理由で「箱は <div>、ボタンは兄弟」を採っているのに揃える
                <button
                    class="grp-toggle"
                    data-testid="group-toggle"
                    // ★ シェブロンの回転はこの属性を CSS フックにしている。
                    //   見た目が a11y 属性に依存するので、属性が黙って落ちない
                    aria-expanded=move || if open.get() { "true" } else { "false" }
                    on:click=move |_| {
                        open_group.update(|o| *o = (*o != Some(group)).then_some(group));
                    }
                >
                    // 開いた状態は CSS で 90 度回す（chevron-down を別に持たない）
                    {icon(icon::CHEVRON_RIGHT)}
                    <span class="dot" style=move || format!("--dot:{}", color.get())></span>
                    <span class="grp-name" data-testid="group-name">{move || name.get()}</span>
                    <span class="grp-count muted" data-testid="group-count">
                        {move || cur_lang().n_exercises(ex_ids.get().len())}
                    </span>
                </button>
                // 名前だけでは何のボタンか読めないので aria-label に部位名を入れる
                <button
                    class="icon-btn grp-edit"
                    aria-label=move || cur_lang().edit_group_label(&name.get())
                    data-testid="group-edit"
                    on:click=move |_| editor.set(Some(Editor::Group(group)))
                >
                    {icon(icon::PENCIL)}
                </button>
            </header>

            {move || {
                open.get()
                    .then(|| {
                        view! {
                            <For
                                each=move || ex_ids.get()
                                key=|id| *id
                                children=move |id| view! { <ExerciseRow ex=id editor=editor /> }
                            />

                            <div class="grp-foot">
                                <button
                                    class="link-btn"
                                    data-testid="settings-add-exercise"
                                    on:click=move |_| editor.set(Some(Editor::NewExercise(group)))
                                >
                                    {t().settings.add_exercise_cta}
                                </button>
                            </div>
                        }
                    })
            }}
        </section>
    }
}

#[component]
fn ExerciseRow(ex: ExerciseId, editor: RwSignal<Option<Editor>>) -> impl IntoView {
    let db = use_db();

    let name = Memo::new(move |_| {
        db.with(|d| d.exercise(ex).map(|e| ex_name(e).to_string()))
            .unwrap_or_default()
    });

    view! {
        // 並び替えの矢印が無くなったので、行は名前ボタン 1 つだけ（`.ex-name` が幅を占める）
        <div class="ex-row" data-testid="exercise-item">
            <button
                class="link-btn ex-name"
                data-testid="exercise-name"
                on:click=move |_| editor.set(Some(Editor::Exercise(ex)))
            >
                {move || name.get()}
            </button>
        </div>
    }
}

/// アーカイブ済み種目。**推移タブからは参照できる**ので、ここは「戻す」だけを出す。
#[component]
fn ArchivedSection(ids: Vec<ExerciseId>, open_group: RwSignal<Option<GroupId>>) -> impl IntoView {
    let db = use_db();
    let count = ids.len();

    view! {
        <section class="archived" data-testid="archived-section">
            <h2 class="archived-head">
                {t().settings.archived_header}
                <span class="muted" data-testid="archived-count">{cur_lang().n_items(count)}</span>
            </h2>
            {ids
                .into_iter()
                .map(|ex| {
                    let label = db
                        .with_untracked(|d| {
                            d.exercise(ex)
                                .map(|e| {
                                    let group = d
                                        .group(e.group_id)
                                        .map(grp_name).map(str::to_string)
                                        .unwrap_or_else(|| t().settings.no_group.to_string());
                                    format!("{} · {}", ex_name(e), group)
                                })
                        })
                        .unwrap_or_default();
                    view! {
                        <div class="archived-row" data-testid="archived-item">
                            <span>{label}</span>
                            <button
                                class="link-btn"
                                data-testid="unarchive-exercise"
                                on:click=move |_| {
                                    // ★ 戻した先の部位を開く。閉じたままだとアーカイブ行が
                                    //   消えるだけで、種目がどこへ戻ったのか分からない。
                                    // ★ 部位が**実在するときだけ**開く。`core::migrate` と
                                    //   `merge_db` は宙に浮いた group_id を宙に浮いたまま残す
                                    //   ので（この節の `(部位なし)` 表示はそのためにある）、
                                    //   存在しない ID を渡すと「読んでいた部位が閉じるだけで
                                    //   何も開かない」という最悪の形になる
                                    let gid = db
                                        .with_untracked(|d| {
                                            d.exercise(ex)
                                                .map(|e| e.group_id)
                                                .filter(|g| d.group(*g).is_some())
                                        });
                                    db.update(|d| set_archived(d, ex, false));
                                    if let Some(gid) = gid {
                                        open_group.set(Some(gid));
                                    }
                                }
                            >
                                {t().settings.restore}
                            </button>
                        </div>
                    }
                })
                .collect::<Vec<_>>()}
        </section>
    }
}

// ── 編集フォーム ────────────────────────────────────────────────────────────

#[component]
fn GroupEditor(
    id: GroupId,
    editor: RwSignal<Option<Editor>>,
    open_group: RwSignal<Option<GroupId>>,
) -> impl IntoView {
    let db = use_db();
    let kb = use_kb();

    let (name0, color0) = db
        .with_untracked(|d| {
            d.group(id)
                .map(|g| (grp_name(g).to_string(), g.color.clone()))
        })
        .unwrap_or_default();
    let name = RwSignal::new(name0.clone());
    let confirming = RwSignal::new(false);

    // ★ 削除ガードは **アーカイブ済み種目も所属種目に数える**。
    //   ここを緩めると group_id が宙に浮き、過去ログの部位帰属（カレンダーのドット色・
    //   部位別グラフ・今日タブの部位チップ）が壊れる。
    let counts = Memo::new(move |_| {
        db.with(|d| {
            let ids = d.exercise_ids_of_group(id);
            let archived = ids
                .iter()
                .filter(|ex| d.exercise(**ex).is_some_and(|e| e.archived))
                .count();
            (ids.len(), archived)
        })
    });

    // 空欄は反映しない（入力欄には残るので、打ち直せば続けられる）
    let commit_name = move || {
        let value = name.get_untracked().trim().to_string();
        if !value.is_empty() {
            db.update(move |d| rename_group(d, id, &value));
        }
    };

    view! {
        <label class="field">
            <span>{t().settings.field_name}</span>
            <input
                class="text-input"
                type="text"
                value=name0
                data-testid="group-rename"
                on:focusin=move |_| kb_focus(kb)
                on:focusout=move |_| kb_blur(kb)
                on:input=move |ev| {
                    name.set(event_target_value(&ev));
                    commit_name();
                }
            />
        </label>

        <label class="field">
            <span>{t().settings.field_color}</span>
            <input
                type="color"
                value=color0
                data-testid="group-color"
                on:input=move |ev| {
                    let value = event_target_value(&ev);
                    db.update(move |d| set_group_color(d, id, &value));
                }
            />
        </label>

        <div class="sheet-actions">
            <button
                class="link-btn danger"
                data-testid="delete-group"
                on:click=move |_| confirming.set(true)
            >
                {t().settings.delete_group}
            </button>
        </div>

        {move || {
            if !confirming.get() {
                return None;
            }
            let (total, archived) = counts.get();
            Some(
                if total > 0 {
                    view! {
                        <div class="warn-box">
                            // ★ 全部アーカイブ済みなら文言のほうを変える。ヘッダの
                            //   「N 種目」は非アーカイブしか数えないので、そこが 0 なのに
                            //   「種目が 5 件あるため」と言われると、画面のどこを見ても
                            //   理由が読めない状態になる
                            <p data-testid="delete-blocked">
                                {cur_lang().cannot_delete_group(total, archived == total)}
                            </p>
                            {(archived > 0 && archived < total)
                                .then(|| {
                                    view! {
                                        // 画面に出ていない種目が理由なのは分からないので件数を出す
                                        <p data-testid="delete-blocked-archived">
                                            {cur_lang().of_which_archived(archived)}
                                        </p>
                                    }
                                })}
                            <p class="muted">{t().settings.move_exercises_first}</p>
                            <button class="link-btn" on:click=move |_| confirming.set(false)>
                                {t().settings.close}
                            </button>
                        </div>
                    }
                        .into_any()
                    } else {
                        view! {
                            <div class="warn-box">
                                <p>{t().settings.delete_group_confirm}</p>
                                <div class="sheet-actions">
                                    <button
                                        class="primary"
                                        data-testid="delete-group-confirm"
                                        on:click=move |_| {
                                            db.update(|d| delete_group(d, id));
                                            // 消えた部位を開いたままにしない
                                            if open_group.get_untracked() == Some(id) {
                                                open_group.set(None);
                                            }
                                            editor.set(None);
                                        }
                                    >
                                        {t().settings.delete_yes}
                                    </button>
                                    <button class="link-btn" on:click=move |_| confirming.set(false)>
                                        {t().settings.delete_no}
                                    </button>
                                </div>
                            </div>
                        }
                            .into_any()
                    },
            )
        }}
    }
}

#[component]
fn NewGroupEditor(
    editor: RwSignal<Option<Editor>>,
    open_group: RwSignal<Option<GroupId>>,
) -> impl IntoView {
    let db = use_db();
    let kb = use_kb();

    let color0 = db
        .with_untracked(|d| COLOR_CHOICES[d.groups.len() % COLOR_CHOICES.len()])
        .to_string();
    let name = RwSignal::new(String::new());
    let color = RwSignal::new(color0.clone());
    let duplicate = RwSignal::new(false);

    let submit = move |_| {
        let value = name.get_untracked().trim().to_string();
        if value.is_empty() {
            return;
        }
        // 同名を許すとプリセット投入の同名スキップと噛み合わなくなる。
        // ★ **表示名で比べる。** 保存名で比べると、英語で使っている人が "Chest" と
        //   打ったときに、保存名が「胸」のプリセットと衝突せず素通りしてしまい、
        //   画面に "Chest" が 2 つ並ぶ
        if db.with_untracked(|d| d.groups.iter().any(|g| grp_name(g) == value)) {
            duplicate.set(true);
            return;
        }
        let picked = color.get_untracked();
        let id = storage::alloc_id();
        db.update(move |d| add_group(d, id, value, picked));
        // ★ 作った部位を開く。中身が空なので、閉じたままだと「＋ 種目を追加」が見えず
        //   行き止まりに見える
        open_group.set(Some(id));
        editor.set(None);
    };

    view! {
        <label class="field">
            <span>{t().settings.field_name}</span>
            <input
                class="text-input"
                type="text"
                data-testid="new-group-name"
                on:focusin=move |_| kb_focus(kb)
                on:focusout=move |_| kb_blur(kb)
                on:input=move |ev| {
                    name.set(event_target_value(&ev));
                    duplicate.set(false);
                }
            />
        </label>

        <label class="field">
            <span>{t().settings.field_color}</span>
            <input
                type="color"
                value=color0
                data-testid="new-group-color"
                on:input=move |ev| color.set(event_target_value(&ev))
            />
        </label>

        {move || {
            duplicate
                .get()
                .then(|| {
                    view! {
                        <div class="warn-box">
                            <p data-testid="duplicate-name">{t().settings.duplicate_group}</p>
                        </div>
                    }
                })
        }}

        <div class="sheet-actions">
            <button class="primary" data-testid="new-group-submit" on:click=submit>
                {t().settings.add}
            </button>
        </div>
    }
}

/// ラベル 1 行ぶんの編集状態。
///
/// ★ **`id: LabelId` を持つ。`PinRow { key, value }` をそのまま写してはいけない。**
/// 写すと `core::set_labels` に渡す `Label.id` を毎 commit `alloc_id()` するしかなく、
/// **1 文字打つごとに全ラベルが新 ID になって `ExerciseLog.label` が全部宙に浮く** —
/// 「改名で過去ログが外れる形は採れない」という設計の根拠が、設定画面の 1 打鍵で崩れる。
/// `core::clean_labels` の再採番を**重複 ID だけ**に限っているのがこれの土台。
///
/// ★ `key` は `id` と別に持つ。`<For key>` に重複キーを渡すと wasm で panic =
/// アプリが死ぬので、DOM のキーは画面が採る単調増加の数にする。
struct LabelRow {
    key: u32,
    id: LabelId,
    name: String,
    /// 推移タブのデータ点の色（`#rrggbb`）。
    /// adr/ux/label-colour-on-the-progress-dots.md
    ///
    /// ★ **`name` と違って空欄の概念が無い。** `<input type="color">` は常に
    /// `#rrggbb` を返し、`core::clean_labels` が既定色を保証するので、この欄が
    /// 空になるのは `＋` で足した直後だけ（`add_label` がその場でパレットから振る）。
    color: String,
}

#[component]
fn ExerciseEditor(
    id: ExerciseId,
    editor: RwSignal<Option<Editor>>,
    open_group: RwSignal<Option<GroupId>>,
) -> impl IntoView {
    let db = use_db();
    let kb = use_kb();
    let steps = use_steps();

    let name0 = db
        .with_untracked(|d| d.exercise(id).map(|e| ex_name(e).to_string()))
        .unwrap_or_default();
    // 部位の選択肢は untracked で固定する（編集中に一覧が動いてボタンが作り直されるのを防ぐ）
    let groups: Vec<(GroupId, String)> = db.with_untracked(|d| {
        ordered_group_ids(d)
            .into_iter()
            .filter_map(|g| d.group(g).map(|g| (g.id, grp_name(g).to_string())))
            .collect()
    });
    let name = RwSignal::new(name0.clone());

    // ── 種目ごとの重量の幅（adr/ux/tap-clears-the-number-and-steps-above-the-field.md）──
    //
    // ★ 3 枠とも空なら全体に従う。入っている値は前から詰めて出す。
    // ★ `on:change` で 3 枠ぶんまとめて書く。どの枠が変わっても全部を読み直す。
    let step_refs: [NodeRef<leptos::html::Input>; core::MAX_STEPS] =
        std::array::from_fn(|_| NodeRef::new());
    let steps0: Vec<f32> = db.with_untracked(|d| {
        d.exercise(id)
            .map(|e| e.weight_steps.clone())
            .unwrap_or_default()
    });
    let commit_steps = move || {
        let values: Vec<f32> = step_refs
            .iter()
            .filter_map(|r| r.get_untracked())
            .filter_map(|el| core::parse_weight_step(&el.value()))
            .collect();
        db.update(move |d| core::set_weight_steps(d, id, values));
    };
    let global_text = steps.with_untracked(|s| {
        let w = core::active_steps(&s.weight);
        if w.is_empty() {
            t().settings.steps_none.to_string()
        } else {
            let list: Vec<String> = w.iter().map(|v| fmt_weight(*v)).collect();
            format!("{} kg", list.join(" / "))
        }
    });

    let group = Memo::new(move |_| {
        db.with(|d| d.exercise(id).map(|e| e.group_id))
            .unwrap_or_default()
    });

    let commit_name = move || {
        let value = name.get_untracked().trim().to_string();
        if !value.is_empty() {
            db.update(move |d| rename_exercise(d, id, &value));
        }
    };

    // ── ラベル（adr/ux/label-chips-switch-the-history-and-the-copy.md）───────
    //
    // **定義（作成・改名・削除）はここだけに置く。** 選択は記録タブのチップ行で
    // 1 タップ。`ExerciseEditor` が担当するのは「種目マスタの同一性と可視性」で、
    // ラベルは**その種目のセッションの分類体系** — 名前 / 部位 / アーカイブと同じ棚。
    // 定義は種目ごとに生涯 1 回で、**マシンの前で必要になるものではない**
    // （ピンが `ExerciseEditor` に無いのは「マシンをどう物理的にセットするか」だから）。
    let labels0: Vec<Label> =
        db.with_untracked(|d| d.exercise(id).map(|e| e.labels.clone()).unwrap_or_default());
    let next_label_key = RwSignal::new(labels0.len() as u32);
    // ★ `id` は `db` から**写す**（`＋` のときだけ `storage::alloc_id()` を振る）
    let label_rows = RwSignal::new(
        labels0
            .into_iter()
            .enumerate()
            .map(|(i, l)| LabelRow {
                key: i as u32,
                id: l.id,
                name: l.name,
                color: l.color,
            })
            .collect::<Vec<_>>(),
    );
    let duplicate_label = RwSignal::new(false);
    // 削除の確認待ちの行（`GroupEditor` の `confirming` と同じ形。インライン
    // `warn-box` なので「シートの中のシート」にはならない）
    let confirm_label: RwSignal<Option<u32>> = RwSignal::new(None);

    // 正規化（空欄落とし・char 切り詰め・上限・重複 ID の再採番）は
    // `core::set_labels` に委ねる。ここで trim すると規則が 2 本に割れる。
    //
    // ★ **空欄の行は `Db` の保存値を再送する。これが「✕ が唯一の削除経路」を守る。**
    //   `core::clean_labels` は空名の要素を落とすので、素直に送ると**入力欄を空にして
    //   blur するだけで定義が消える** — ✕ に置いた確認の `warn-box`（文言に「同じ名前で
    //   作り直しても過去の記録には戻りません」という不可逆性の警告まで入っている）が
    //   丸ごと迂回される。しかも `commit_labels` は `label_rows` の**全行**を送るので、
    //   空にした行を放置したまま**別の行**を直すだけでも消える（`change_label` 側の
    //   短絡だけでは足りない）。保存値を再送すれば、どの順序でも消えない。
    //   `add_label` が作る**新規の空行は `Db` に無い**ので今までどおり落ちる
    //   （規則が「空欄は commit しない」の 1 本に揃う）。
    let commit_labels = move || {
        let values: Vec<Label> = db.with_untracked(|d| {
            let saved = d.exercise(id).map(|e| e.labels.clone()).unwrap_or_default();
            label_rows.with_untracked(|rs| {
                rs.iter()
                    .map(|r| Label {
                        id: r.id,
                        // ★ **色は空名の行でも `saved` に落とさず、行の値をそのまま
                        //   送る。** 名前だけ `saved` を再送するのは「✕ が唯一の削除
                        //   経路」を守るためで（上の ★）、色にはその危険が無い —
                        //   `clean_labels` が色で行を落とすことはない。むしろ落とすと
                        //   **色ピッカーを触った直後の空名行で色が巻き戻る**
                        //   （色を変えてから名前を打つ、という順序で必ず踏む）。
                        //   この非対称は意図的
                        color: r.color.clone(),
                        name: if r.name.trim().is_empty() {
                            saved
                                .iter()
                                .find(|l| l.id == r.id)
                                .map(|l| l.name.clone())
                                .unwrap_or_default()
                        } else {
                            r.name.clone()
                        },
                    })
                    .collect()
            })
        });
        db.update(move |d| storage::with_ids(|ids| crate::core::set_labels(d, id, values, ids)));
    };

    // ★ **書き込みは `on:input` ではなく `on:change`（blur / Enter）。**
    //   `PinRow` は毎打鍵 commit だが、それを写すと既存 `P` があるとき `Power` と
    //   打つ途中の `P` が重複になる。毎打鍵を止めないと `Only` の名前解決が曖昧に
    //   なって TSV 往復のたびに `P` が増える。
    //
    // ★ **重複チェックは新規追加と改名の両方に通す**（片方だけだと裏口が残る）。
    //   重複していたら書かずに**直前の保存値へ戻す**。
    // 戻り値は「入力欄に書き戻すべき値」（重複で巻き戻したとき / trim で変わったとき）。
    // 呼び側が DOM も直す — `value=` は初期値を 1 度読むだけなので、signal を書いても
    // 入力欄は古いまま残る（day.rs の `ex_note_ref` とまったく同じ事情）。
    let change_label = move |key: u32, value: String| -> Option<String> {
        let trimmed = value.trim().to_string();
        // 同名が他の行にあるか。空欄は `set_labels` が落とすので通す
        let clash = !trimmed.is_empty()
            && label_rows
                .with_untracked(|rs| rs.iter().any(|r| r.key != key && r.name.trim() == trimmed));
        if clash {
            duplicate_label.set(true);
            // 直前の保存値へ戻す（`db` が真実源）
            let saved = db.with_untracked(|d| {
                d.exercise(id)
                    .and_then(|e| {
                        label_rows.with_untracked(|rs| {
                            rs.iter()
                                .find(|r| r.key == key)
                                .and_then(|r| e.labels.iter().find(|l| l.id == r.id))
                                .map(|l| l.name.clone())
                        })
                    })
                    .unwrap_or_default()
            });
            label_rows.update(|rs| {
                if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                    r.name = saved.clone();
                }
            });
            return Some(saved);
        }
        duplicate_label.set(false);
        // ★ **trim した値を保存する。** 生値のままだと `"P "` が `Db` に入り、TSV の
        //   往復でラベルが 2 本に割れる — `core::resolve_label` は `name.trim()` して
        //   から厳密比較するので `"P "` と一致せず新しい `LabelId` を採番し、
        //   `merge_labels` の同名判定も厳密比較なので新しい定義として足される。
        //   結果、見分けのつかないチップが 2 個並び**過去ログは旧 ID・取り込んだログは
        //   新 ID** に付いて履歴が分裂する。UI の重複ガードは trim 比較なので利用者は
        //   自分ではこの状態を作れず、この経路だけが穴だった。
        //   同じシートの `commit_name`（種目名）が既に trim しているので、それと対称。
        //   ★ `core::clean_labels` の「取り込んだデータを trim しない」規則は触らない
        //     （あちらが守るのは他人のファイルの中身）。
        label_rows.update(|rs| {
            if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                r.name = trimmed.clone();
            }
        });
        // ★ **空にしただけでは `Db` を触らない。** 削除の入口は ✕（確認つき）だけに
        //   する。画面上は空欄のまま残るので打ち直せば同じ `LabelId` で戻る
        //   （`add_label` の「空欄は commit しない」と同じ規則）。
        //   ここを通してしまっても `commit_labels` が保存値を再送するので消えないが、
        //   **保存の予約（`save_debounced`）を無駄に武装させない**ためにも短絡する。
        if trimmed.is_empty() {
            return (trimmed != value).then_some(trimmed);
        }
        commit_labels();
        // 打った値と保存した値が違うなら入力欄も揃える（見えている値と `Db` を
        // 食い違わせない）
        (trimmed != value).then_some(trimmed)
    };

    let add_label = move |_| {
        let key = next_label_key.get_untracked();
        next_label_key.set(key + 1);
        duplicate_label.set(false);
        label_rows.update(|rs| {
            // ★ **既定色はその場で振る。** `core::clean_labels` も同じ規則で埋めるが、
            //   新規行は名前が空なので commit を通らず `Db` に届かない = 画面の
            //   色ピッカーが `#000000` のまま残る。`rs` の色を見て採るので、
            //   ✕ で 1 本消してから ＋ で足しても残った行と同じ色にならない
            let color =
                crate::core::next_label_color(rs.iter().map(|r| r.color.as_str())).to_string();
            rs.push(LabelRow {
                key,
                // ★ **新規だけ採番する。** 既存行は `db` から写した ID のまま
                id: storage::alloc_id(),
                name: String::new(),
                color,
            })
        });
        // 空欄は `set_labels` が落とすので commit は要らない（`add_pin` と同じ）
    };

    // ★ **書き込みは `on:input`**（`group-color` と同じ）。`change_label` が
    //   `on:change` なのは重複判定のためで、色に重複の概念は無い
    //   （`clean_labels` は同色を潰さない）。ネイティブの色ピッカーは開いている
    //   あいだ `input` を連射するが、`save_debounced` が保存回数を吸収する。
    //
    // ★ **`duplicate_label` を触らない。** 色は重複警告の対象外なので、色を変えた
    //   だけで名前の重複警告が消えると「直したつもり」の誤解を生む。
    let change_label_color = move |key: u32, value: String| {
        label_rows.update(|rs| {
            if let Some(r) = rs.iter_mut().find(|r| r.key == key) {
                r.color = value;
            }
        });
        commit_labels();
    };

    // ★ **確認を挟む。** `remove_pin` に確認が無いのは消えるのが数字 1 個だから。
    //   ラベルの削除は**数か月ぶんの履歴のまとまりが不可視に外れる**。
    //   削除は物理削除で、過去ログの `label` は宙に浮いたまま残す
    //   （`normalize_routines` の「存在しない参照は消さない」。記録そのものは
    //   完全に無傷で可視なので `archived` を持たせる必要も無い）。
    let remove_label = move |key: u32| {
        label_rows.update(|rs| rs.retain(|r| r.key != key));
        confirm_label.set(None);
        duplicate_label.set(false);
        commit_labels();
    };

    view! {
        <label class="field">
            <span>{t().settings.field_name}</span>
            <input
                class="text-input"
                type="text"
                value=name0
                data-testid="exercise-rename"
                on:focusin=move |_| kb_focus(kb)
                on:focusout=move |_| kb_blur(kb)
                on:input=move |ev| {
                    name.set(event_target_value(&ev));
                    commit_name();
                }
            />
        </label>

        <div class="field">
            <span>{t().settings.field_group}</span>
            <div class="opts" data-testid="exercise-groups">
                {groups
                    .into_iter()
                    .map(|(gid, label)| {
                        opt_button(
                            label,
                            "group-option",
                            move || group.get() == gid,
                            move || {
                                // 同じ部位を押し直したときは set_exercise_group が何もしない
                                // ので、アコーディオンも動かさない
                                let moved = db
                                    .with_untracked(|d| d.exercise(id).map(|e| e.group_id))
                                    != Some(gid);
                                db.update(move |d| set_exercise_group(d, id, gid));
                                // ★ 移動先を開く。閉じたままだと「種目が消えた」ように見える
                                if moved {
                                    open_group.set(Some(gid));
                                }
                            },
                        )
                    })
                    .collect::<Vec<_>>()}
            </div>
        </div>

        <div class="field" data-testid="exercise-steps">
            <span>{t().settings.field_steps}</span>
            <div class="pct-box">
                {step_refs
                    .into_iter()
                    .enumerate()
                    .map(|(i, node)| {
                        let text = steps0.get(i).map(|w| fmt_weight(*w)).unwrap_or_default();
                        view! {
                            <input
                                class="num"
                                type="text"
                                inputmode="decimal"
                                pattern="[0-9]*([.,][0-9]*)?"
                                value=text
                                node_ref=node
                                aria-label=t().settings.field_steps
                                data-testid="ex-step-input"
                                on:focusin=move |_| kb_focus(kb)
                                on:focusout=move |_| kb_blur(kb)
                                on:change=move |_| commit_steps()
                            />
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>
            <p class="settings-note muted" data-testid="ex-steps-note">
                {cur_lang().exercise_steps_note(&global_text)}
            </p>
        </div>

        <div class="field">
            <span>{t().settings.field_labels}</span>
            <div class="lbl-edit" data-testid="label-edit">
                <For
                    each=move || {
                        label_rows
                            .with(|rs| {
                                rs.iter()
                                    .map(|r| (r.key, r.name.clone(), r.color.clone()))
                                    .collect::<Vec<_>>()
                            })
                    }
                    key=|(key, _, _)| *key
                    children=move |(key, value, color)| {
                        view! {
                            <span class="lbl-chip">
                                // ★ 名前入力の**前**に置く。丸い色見本 → 名前 → ✕ の順は
                                //   推移タブのチップ（`<span class="dot">` + 名前）と同じ
                                //   並びで、設定シートで選んだ色がどこに出るかが読める
                                <input
                                    class="lbl-color"
                                    type="color"
                                    value=color
                                    // ★ `kb_focus` / `kb_blur` は付けない。色ピッカーは
                                    //   ソフトキーボードを出さないので、付けると
                                    //   ボトムタブが理由なく退避する（`group-color` と同じ）
                                    aria-label=move || {
                                        cur_lang()
                                            .color_of(
                                                &label_rows
                                                    .with(|rs| {
                                                        rs.iter()
                                                            .find(|r| r.key == key)
                                                            .map(|r| r.name.clone())
                                                            .unwrap_or_default()
                                                    }),
                                            )
                                    }
                                    data-testid="label-color"
                                    on:input=move |ev| {
                                        change_label_color(key, event_target_value(&ev))
                                    }
                                />
                                <input
                                    class="text-input lbl-name"
                                    // ★ `inputmode` を付けない = IME 付きのフルキーボードが
                                    //   出る。ボトムタブが被るので `kb_focus` / `kb_blur` は必須
                                    type="text"
                                    maxlength=MAX_LABEL_LEN.to_string()
                                    value=value
                                    aria-label=t().settings.label_value
                                    data-testid="label-name"
                                    on:focusin=move |_| kb_focus(kb)
                                    on:focusout=move |_| kb_blur(kb)
                                    // ★ `on:input` ではなく `on:change`（blur / Enter）。
                                    //   毎打鍵 commit すると既存 `P` があるとき `Power` と
                                    //   打つ途中の `P` が重複になる
                                    on:change=move |ev| {
                                        if let Some(revert)
                                            = change_label(key, event_target_value(&ev))
                                        {
                                            // ★ signal を書いても `value=` は初期値の
                                            //   ままなので DOM も直す。抜くと「画面は
                                            //   `H` 重複のまま・Db は `P`」になり、
                                            //   次の 1 打鍵で古い値が保存される
                                            if let Some(el) = ev
                                                .target()
                                                .and_then(|t| {
                                                    t.dyn_into::<web_sys::HtmlInputElement>().ok()
                                                })
                                            {
                                                el.set_value(&revert);
                                            }
                                        }
                                    }
                                />
                                <button
                                    // ★ class を必ず付ける（`smoke.spec.mjs` が
                                    //   `[data-testid=settings-sheet] button:not([class])` を
                                    //   0 件で固定している）。
                                    // ★ `.pin-remove` に倣った追加のクラスは付けない —
                                    //   `.icon-btn` が寸法とトークンを与えており、規則を
                                    //   持たないフックを CSS に残さない（参照点は
                                    //   `data-testid="label-remove"` が担う）
                                    class="icon-btn"
                                    aria-label=move || {
                                        cur_lang()
                                            .delete_label(
                                                &label_rows
                                                    .with(|rs| {
                                                        rs.iter()
                                                            .find(|r| r.key == key)
                                                            .map(|r| r.name.clone())
                                                            .unwrap_or_default()
                                                    }),
                                            )
                                    }
                                    data-testid="label-remove"
                                    on:click=move |_| confirm_label.set(Some(key))
                                >
                                    {icon(icon::X)}
                                </button>
                            </span>
                        }
                    }
                />
                // ★ 上限に達したら出さない（押しても何も起きないボタンを作らない）
                {move || {
                    (label_rows.with(Vec::len) < MAX_LABELS)
                        .then(|| {
                            view! {
                                <button
                                    class="link-btn lbl-add"
                                    aria-label=t().settings.label_add
                                    data-testid="label-add"
                                    on:click=add_label
                                >
                                    "＋"
                                </button>
                            }
                        })
                }}
            </div>
        </div>

        {move || {
            duplicate_label
                .get()
                .then(|| {
                    view! {
                        <div class="warn-box">
                            <p data-testid="duplicate-label">{t().settings.duplicate_label}</p>
                        </div>
                    }
                })
        }}

        // ★ **インライン `warn-box`**（`GroupEditor` / `routine.rs` と同じ形）。
        //   `Sheet` を重ねると「シートの中のシート」になる。
        {move || {
            confirm_label
                .get()
                .map(|key| {
                    view! {
                        <div class="warn-box" data-testid="label-delete-confirm">
                            <p>{t().settings.delete_label_confirm}</p>
                            <div class="sheet-actions">
                                <button
                                    class="primary"
                                    data-testid="label-delete-yes"
                                    on:click=move |_| remove_label(key)
                                >
                                    {t().settings.delete_yes}
                                </button>
                                <button
                                    class="link-btn"
                                    data-testid="label-delete-no"
                                    on:click=move |_| confirm_label.set(None)
                                >
                                    {t().settings.delete_no}
                                </button>
                            </div>
                        </div>
                    }
                })
        }}

        <p class="settings-note muted" data-testid="labels-note">
            {t().settings.labels_note}
        </p>

        <div class="sheet-actions">
            <button
                class="secondary"
                data-testid="archive-exercise"
                on:click=move |_| {
                    db.update(move |d| set_archived(d, id, true));
                    editor.set(None);
                }
            >
                {t().settings.archive_exercise}
            </button>
        </div>
        <p class="settings-note muted">
            {t().settings.archive_explain}
        </p>
    }
}

#[component]
fn NewExerciseEditor(
    group: GroupId,
    editor: RwSignal<Option<Editor>>,
    open_group: RwSignal<Option<GroupId>>,
) -> impl IntoView {
    let db = use_db();
    let kb = use_kb();

    let group_name = db
        .with_untracked(|d| d.group(group).map(grp_name).map(str::to_string))
        .unwrap_or_default();
    let name = RwSignal::new(String::new());
    let duplicate = RwSignal::new(false);

    let submit = move |_| {
        let value = name.get_untracked().trim().to_string();
        if value.is_empty() {
            return;
        }
        // アーカイブ済みも含めて全体で見る（同名があると移行時にプリセットの
        // 固定 ID へ寄せられなくなる — core::pin_presets が「ちょうど 1 件」を要求する）。
        // ★ 表示名で比べる理由は上の部位側と同じ
        if db.with_untracked(|d| d.exercises.iter().any(|e| ex_name(e) == value)) {
            duplicate.set(true);
            return;
        }
        let id = storage::alloc_id();
        db.update(move |d| add_exercise(d, id, group, value));
        // 追加した種目が見えるように開けておく（この経路は既に開いているはずだが、
        // 「追加したのに何も起きない」を構造的に起こさないため明示する）
        open_group.set(Some(group));
        editor.set(None);
    };

    view! {
        <p class="settings-note muted">{cur_lang().adding_to_group(&group_name)}</p>

        <label class="field">
            <span>{t().settings.field_name}</span>
            <input
                class="text-input"
                type="text"
                data-testid="new-exercise-name"
                on:focusin=move |_| kb_focus(kb)
                on:focusout=move |_| kb_blur(kb)
                on:input=move |ev| {
                    name.set(event_target_value(&ev));
                    duplicate.set(false);
                }
            />
        </label>

        {move || {
            duplicate
                .get()
                .then(|| {
                    view! {
                        <div class="warn-box">
                            <p data-testid="duplicate-name">{t().settings.duplicate_exercise}</p>
                        </div>
                    }
                })
        }}

        <div class="sheet-actions">
            <button class="primary" data-testid="new-exercise-submit" on:click=submit>
                {t().settings.add}
            </button>
        </div>
    }
}

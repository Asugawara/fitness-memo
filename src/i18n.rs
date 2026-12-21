//! 画面に出る文言の日英 2 か国語分。
//!
//! **ターゲット非依存**（`leptos` も `web_sys` も import しない）。`core` と `presets` が
//! 引くので wasm32 に閉じられないし、閉じないおかげで `cargo test` がホストで
//! 「TSV の見出しが日英で衝突しない」「プリセット名が両言語で一意」といった
//! 不変条件を検証できる（adr/architecture/i18n-hand-rolled-string-table.md）。
//!
//! # 表の持ち方
//!
//! [`S`] の各フィールドはソースファイルと 1:1 のサブ struct で、
//! `struct 定義 → const JA_X → const EN_X` を隣接させてある。**構造体リテラルなので
//! フィールドを 1 つでも書き忘れるとコンパイルが通らない** — 264 個の文言を人力で
//! 突き合わせずに済むのがこの形を選んだ理由。
//!
//! # 規約
//!
//! ★ **表示用の日本語リテラルはこのファイルの外に置かない。** 例外は開発者向けの
//!   `expect` / `debug_assert!` のメッセージ（利用者に出ないので翻訳しない）と、
//!   `presets.rs` の [`crate::presets::Names`]（あちらは文言ではなくデータ）。
//!
//!   検証: `rg '"[^"]*[ぁ-んァ-ヶ一-龠]' src/ -g '!src/i18n.rs'` の残りが
//!   `//` / `///` / `expect(` / `debug_assert!` / `Names` だけになること。
//!
//! ★ **引数が要る文言は表に置かず [`Lang`] のメソッドにする。** `format!` は
//!   フォーマット文字列がリテラルでなければならず、表から引いた `&'static str` は
//!   渡せない。メソッドなら `match self` の腕落としがコンパイルエラーになるので、
//!   表の struct リテラルと同じ強度が保てる。

/// UI の言語。**2 つだけ。**
///
/// ★ 3 つ目を足すときは、この enum に腕を足せばコンパイラが未対応箇所を全部挙げる
///   （[`S`] の `const` が 1 枚足りない、`impl Lang` の `match` の腕が足りない、…）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ja,
    En,
}

impl Lang {
    /// 言語切り替えの選択肢。`(言語, その言語自身での綴り)`。
    ///
    /// ★ 表記は必ず **endonym**（その言語自身での呼び名）。「Japanese」と英語で書くと、
    ///   英語を読めない人が自分の言語を選べない。
    pub const CHOICES: [(Lang, &'static str); 2] = [(Lang::Ja, "日本語"), (Lang::En, "English")];

    /// BCP-47 の言語タグ。`<html lang>` と `localStorage` の保存値に使う。
    pub const fn tag(self) -> &'static str {
        match self {
            Lang::Ja => "ja",
            Lang::En => "en",
        }
    }

    /// その言語自身での呼び名。設定画面の行に出す現在値。
    pub const fn endonym(self) -> &'static str {
        match self {
            Lang::Ja => "日本語",
            Lang::En => "English",
        }
    }

    /// この言語の文言表。
    pub const fn strings(self) -> &'static S {
        match self {
            Lang::Ja => &JA,
            Lang::En => &EN,
        }
    }
}

/// BCP-47 のタグ → 言語。**primary subtag だけを見る。**
///
/// ★ `starts_with("ja")` にしてはいけない — `jam`（ジャマイカ・クレオール）が日本語として
///   通る。区切り（`-` / `_`）で切ってから比較する。
///
/// ★ 知らない言語は**英語に倒す**。ここはブラウザの申告を解釈する入口で、
///   「日本語だと分かったときだけ日本語」が正しい既定
///   （adr/ux/language-follows-the-browser-then-the-setting.md）。
pub fn from_bcp47(tag: &str) -> Lang {
    let primary = tag.split(['-', '_']).next().unwrap_or("");
    if primary.eq_ignore_ascii_case("ja") {
        Lang::Ja
    } else {
        Lang::En
    }
}

/// `localStorage` の保存値 → 言語。**知らない綴りは `None`。**
///
/// ★ [`from_bcp47`] と分けるのが要点。あちらは「英語に倒す」が、こちらは
///   「未設定に倒す」必要がある — 保存値が壊れているときに英語で固定してしまうと、
///   ブラウザ言語に戻る道が塞がる。
pub fn parse_saved(s: &str) -> Option<Lang> {
    match s {
        "ja" => Some(Lang::Ja),
        "en" => Some(Lang::En),
        _ => None,
    }
}

/// 英語の単複を選ぶ。**辞書は持たない** — 呼び側が 2 語を書く。
///
/// ★ 不規則変化（`foot`/`feet`）まで面倒を見る仕組みは要らない。使うのは
///   `day`/`days` のような規則形だけで、呼び側が両方書けば規則も不規則も同じ扱いで済む。
pub const fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

// ── 表 ──────────────────────────────────────────────────────────────────────

/// 文言表。フィールドはソースファイルと 1:1。
pub struct S {
    /// `views/mod.rs` — タブ名・シートの閉じる・起動時の通知
    pub common: Common,
    /// カレンダーと日付の整形（`views/calendar.rs` / `views/mod.rs::fmt_date`）
    pub cal: Cal,
    /// `storage.rs` — 起動時に一度だけ出す通知
    pub boot: Boot,
    /// `views/settings.rs` — 設定タブ
    pub settings: Settings,
    /// `core.rs` — 指標のラベルと単位、経過時間の文言
    pub core: Core,
    /// `views/progress.rs` + `views/chart.rs` — 推移タブ
    pub progress: Progress,
    /// `views/routine.rs` — トレーニングメニューの編集
    pub routine: Routine,
    /// `views/day.rs` — 記録タブの入力欄
    pub day: Day,
    /// `views/help.rs` — ホーム画面への追加の案内
    pub help: Help,
    /// `views/manual.rs` — 設定タブの使い方マニュアル
    pub manual: Manual,
    /// `views/backup.rs` — エクスポート / インポート
    pub backup: Backup,
    /// `views/whatsnew.rs` — 新機能のお知らせバナーとシート。お知らせ本文自体は
    /// [`RELEASES`] にある（あちらは文言ではなくデータなので表に持たない）
    pub releases: Releases,
}

const JA: S = S {
    common: JA_COMMON,
    cal: JA_CAL,
    boot: JA_BOOT,
    settings: JA_SETTINGS,
    core: JA_CORE,
    progress: JA_PROGRESS,
    routine: JA_ROUTINE,
    day: JA_DAY,
    help: JA_HELP,
    manual: JA_MANUAL,
    backup: JA_BACKUP,
    releases: JA_RELEASES,
};

const EN: S = S {
    common: EN_COMMON,
    cal: EN_CAL,
    boot: EN_BOOT,
    settings: EN_SETTINGS,
    core: EN_CORE,
    progress: EN_PROGRESS,
    routine: EN_ROUTINE,
    day: EN_DAY,
    help: EN_HELP,
    manual: EN_MANUAL,
    backup: EN_BACKUP,
    releases: EN_RELEASES,
};

// ── views/mod.rs ────────────────────────────────────────────────────────────

pub struct Common {
    pub tab_record: &'static str,
    pub tab_progress: &'static str,
    pub tab_settings: &'static str,
    /// シート右上の × の `aria-label`
    pub close: &'static str,
    /// 通知バーの × の `aria-label`
    pub close_notice: &'static str,
    /// 保存に失敗していることが分かったときに出す。**控えを取る導線まで書く** —
    /// 「保存できていません」だけでは、この後どうすれば記録が守れるのか分からない
    pub save_failed: &'static str,
}

const JA_COMMON: Common = Common {
    tab_record: "記録",
    tab_progress: "推移",
    tab_settings: "設定",
    close: "閉じる",
    close_notice: "通知を閉じる",
    save_failed: "記録を保存できていません。設定タブの「データの書き出し / 読み込み」から今すぐ控えを取ってください",
};

const EN_COMMON: Common = Common {
    tab_record: "Record",
    tab_progress: "Progress",
    tab_settings: "Settings",
    close: "Close",
    close_notice: "Dismiss",
    save_failed: "Your log is not being saved. Open Settings › Export / Import and back it up now.",
};

// ── カレンダーと日付 ────────────────────────────────────────────────────────

pub struct Cal {
    /// 曜日（短縮）。**日曜始まり** — `Weekday::num_days_from_sunday()` の 0..=6 と
    /// インデックスが一致する。
    ///
    /// ★ かつて `views/mod.rs::weekday_ja` と `views/calendar.rs::WEEKDAYS` に
    ///   同じ表が二重にあった。ここに一本化してある。
    pub weekdays: [&'static str; 7],
    /// 月名（短縮）。日付 1 個の整形に使う
    pub months_short: [&'static str; 12],
    /// 月名（フル）。カレンダーの見出しに使う
    pub months_long: [&'static str; 12],
    /// 前後の月へ動かすボタンの `aria-label`
    pub prev_month: &'static str,
    pub next_month: &'static str,
    /// 月フッタの 3 つ。**「実施」は日数、「合計」はボリューム、「セット」はセット数**
    pub stat_trained: &'static str,
    pub stat_volume: &'static str,
    pub stat_sets: &'static str,
}

const JA_CAL: Cal = Cal {
    weekdays: ["日", "月", "火", "水", "木", "金", "土"],
    // 日本語の日付は "8/8" 形式なので短縮月名は使わないが、両言語で同じ形の表を
    // 持たせておく（片方だけ欠けた配列を作らない）
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_long: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    prev_month: "前の月",
    next_month: "次の月",
    stat_trained: "実施",
    stat_volume: "合計",
    stat_sets: "セット",
};

const EN_CAL: Cal = Cal {
    weekdays: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    months_long: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    prev_month: "Previous month",
    next_month: "Next month",
    stat_trained: "Days",
    stat_volume: "Volume",
    stat_sets: "Sets",
};

// ── storage.rs（起動時の通知） ──────────────────────────────────────────────

/// 起動時に一度だけ出す通知。**どれも「この後どうすればよいか」まで書く** —
/// 「復元できませんでした」だけでは、記録が消えたのか救えるのかが読み取れない。
pub struct Boot {
    /// `localStorage` 自体が使えない（プライベートブラウズ等）
    pub cannot_save: &'static str,
    /// 読めなかったデータの退避に失敗した。**この状態では保存しない**ので、そう伝える
    pub rescue_failed: &'static str,
    /// 旧世代から復元した（退避済みの壊れたデータがある）
    pub restored_from_backup: &'static str,
    /// どの世代も読めなかった
    pub restore_failed: &'static str,
}

const JA_BOOT: Boot = Boot {
    cannot_save: "この端末では記録を保存できません（プライベートブラウズ中かもしれません）",
    rescue_failed: "空き容量が足りず、読めなかったデータを保管できませんでした。以前のバックアップの内容を表示しています（この画面での変更はまだ保存されません。空き容量を空けてください）",
    restored_from_backup: "最新のデータを復元できなかったため、以前のバックアップから復元しました",
    restore_failed: "以前のデータを復元できませんでした（退避済み）",
};

const EN_BOOT: Boot = Boot {
    cannot_save: "This device cannot save your log (you may be browsing privately).",
    rescue_failed: "There was not enough space to set aside the data that could not be read, so an earlier backup is shown instead. Changes made here are not being saved yet — please free up some space.",
    restored_from_backup: "The most recent data could not be restored, so an earlier backup was loaded.",
    restore_failed: "Your earlier data could not be restored. It has been set aside.",
};

// ── views/settings.rs ───────────────────────────────────────────────────────

pub struct Settings {
    /// 設定トップの h1
    pub title: &'static str,
    /// 節ヘッダの「‹ 設定」ボタンの `aria-label`
    pub back: &'static str,
    pub row_backup: &'static str,
    pub row_routines: &'static str,
    pub row_exercises: &'static str,
    /// 過去の記録の件数の行 / そのサブページの h1。
    ///
    /// ★ **何の数かはラベルに書かない。** 右端に現在値（`1 回分`）が出ていて、
    ///   入れば注記が説明するので、行のラベルは他の 5 行と同じ短さで揃える
    pub row_history: &'static str,
    /// 件数サブページの注記。**ラベルが短いぶん、ここが説明を持つ。**
    /// 「表示数」だけでは何の数か読めないので、ここで種目カードの話だと言う
    pub history_note: &'static str,
    /// 推移タブにドロップセットを含めるかの行
    pub row_drop_sets: &'static str,
    pub drop_sets_note: &'static str,
    /// その 2 択のラベル。**行の右端の現在値にも同じものを使う**（言語行の endonym /
    /// 表示数行の `n_past_sessions` と同じ流儀）
    pub drop_sets_exclude: &'static str,
    pub drop_sets_include: &'static str,
    /// 落とし幅（%）の見出しと注記。段を足すときの重量をここから計算する
    pub drop_pct_label: &'static str,
    pub drop_pct_note: &'static str,
    /// 推移タブの体重の破線を日ごとに描くか週平均に落とすかの行 / そのサブページの h1
    pub row_weight_line: &'static str,
    /// 3M / 6M / 1Y それぞれの 2 択のラベル。**行の右端の現在値にも同じものを使う**
    /// （`drop_sets_exclude` / `drop_sets_include` と同じ流儀）
    pub weight_line_daily: &'static str,
    pub weight_line_weekly: &'static str,
    pub weight_line_note: &'static str,
    /// 言語の行 / 言語サブページの h1
    pub row_language: &'static str,
    /// 言語サブページの注記。**種目名が変わらないことを先に言う** —
    /// 切り替えてから「英語にしたのに種目名が日本語のまま」と迷わせない
    pub language_note: &'static str,

    /// 編集シートの見出し
    pub edit_group: &'static str,
    pub add_group: &'static str,
    pub edit_exercise: &'static str,
    pub add_exercise: &'static str,
    pub edit_routine: &'static str,
    pub add_routine: &'static str,
    /// 節が空のときの案内。**何のためのものかを書く**（「0 件です」で終わらせない）
    pub routines_empty: &'static str,
    pub archive_note: &'static str,
    /// 追加ボタン
    pub add_routine_cta: &'static str,
    pub add_group_cta: &'static str,
    pub add_exercise_cta: &'static str,
    /// 名前が空のまま保存された部位・種目
    pub unnamed: &'static str,
    /// 部位が記録タブに出ない理由
    pub no_usable_exercise: &'static str,
    pub archived_header: &'static str,
    pub no_group: &'static str,
    pub restore: &'static str,
    /// 編集フォームの項目名
    pub field_name: &'static str,
    pub field_color: &'static str,
    pub field_group: &'static str,
    /// 部位の削除
    pub delete_group: &'static str,
    pub move_exercises_first: &'static str,
    pub delete_group_confirm: &'static str,
    pub delete_yes: &'static str,
    pub delete_no: &'static str,
    pub close: &'static str,
    /// 名前の重複
    pub duplicate_group: &'static str,
    pub duplicate_exercise: &'static str,
    pub add: &'static str,
    /// 種目のアーカイブ
    pub archive_exercise: &'static str,
    pub archive_explain: &'static str,
    /// 種目ごとのラベル。**定義（作成・改名・削除）はこのシートだけに置く**
    /// （選択は記録タブのチップ行で 1 タップ）。
    /// adr/ux/label-chips-switch-the-history-and-the-copy.md
    pub field_labels: &'static str,
    /// ラベル欄の注記。**何のためのものかを書く**（`routines_empty` と同じ規則）
    pub labels_note: &'static str,
    pub label_value: &'static str,
    pub label_add: &'static str,
    pub duplicate_label: &'static str,
    /// 削除の確認。**「同じ名前で作り直しても戻らない」を必ず含める** —
    /// 参照は ID なので、消すと過去の記録はそのラベルから永久に外れる（本物の罠）
    pub delete_label_confirm: &'static str,
    /// 設定タブの「± ボタン」の行名。
    pub row_steps: &'static str,
    /// 節の注記。何のための箱かと、空欄の扱いを書く。
    pub steps_note: &'static str,
    /// 節の枠の行の見出し（重量 / 回数）。
    pub steps_weight: &'static str,
    pub steps_reps: &'static str,
    /// 全部空のときの行の右端。
    pub steps_none: &'static str,
    /// 節の注記。種目ごとの幅の場所を書く。
    pub steps_exercise_note: &'static str,
    /// 節の「位置」の見出しと、3 択の文字。並びは画面の並び（左端 / 欄の上 / 右端）。
    pub steps_side: &'static str,
    pub side_left: &'static str,
    pub side_above: &'static str,
    pub side_right: &'static str,
    /// キーボードの真上（adr/ux/stepper-above-the-keyboard.md）。並びの末尾に置く。
    pub side_keyboard: &'static str,
    /// 位置の注記。片手で持つときの使い道を 1 行で書く。
    pub steps_side_note: &'static str,
    /// 種目の編集シートの欄名。
    pub field_steps: &'static str,
    /// 設定の「休憩タイマー」行の名前と、右端の現在値・2 択の文字。並びは「カードの見出し」が左（既定）。
    pub row_rest_pos: &'static str,
    pub rest_pos_card: &'static str,
    pub rest_pos_bottom: &'static str,
    /// 2 択の注記。両方の場所が何を出すかを 1 文ずつ書く。
    pub rest_pos_note: &'static str,
}

const JA_SETTINGS: Settings = Settings {
    title: "設定",
    back: "設定へ戻る",
    row_backup: "エクスポート / インポート",
    row_routines: "トレーニングメニュー",
    row_exercises: "種目",
    row_history: "表示数",
    history_note: "種目カードに、その種目をやった直近の記録を何回分出すか。日付の新しい順に並びます",
    row_drop_sets: "ドロップセット",
    drop_sets_note: "推移タブのグラフ・統計・記録に、ドロップセットの段を入れるか。含めないと、落とした段を除いたメインセットだけで推移が出ます。記録タブの合計は設定にかかわらず全部を数えます",
    drop_sets_exclude: "含めない",
    drop_sets_include: "含める",
    drop_pct_label: "落とし幅",
    drop_pct_note: "段を 1 つ足すとき、メインセットの重量から何 % 落とすか。計算して入れるのは 1 段目だけで、2 段目からは前の段の重量をそのままコピーします。小数点以下 1 桁まで",
    row_weight_line: "体重の線",
    weight_line_daily: "日ごと",
    weight_line_weekly: "週平均",
    weight_line_note: "推移タブの体重の点線を、期間ごとに日ごとのまま描くか週平均に落とすか。1M は常に日ごと、「全期間」は常に週単位です。日ごとにすると計量の多い期間では線が細かく揺れます。週平均になるのは同じ週に 2 回以上計量した週があるときだけで、週 1 回以下なら線は変わりません。タップで読める体重はどちらでも記録した数字のままです",
    row_language: "言語",
    language_note: "種目名と部位名は変わりません（自分で付けた名前として扱うため）。変えたいときは「種目」から 1 つずつ編集してください",
    edit_group: "部位を編集",
    add_group: "部位を追加",
    edit_exercise: "種目を編集",
    add_exercise: "種目を追加",
    edit_routine: "メニューを編集",
    add_routine: "メニューを追加",
    routines_empty: "よくやる種目の組み合わせに名前を付けておくと、記録タブで 1 タップで呼び出せます",
    archive_note: "アーカイブした種目は「種目を追加」に出なくなりますが、過去の記録は残り推移タブから参照できます",
    add_routine_cta: "＋ メニューを追加",
    add_group_cta: "＋ 部位を追加",
    add_exercise_cta: "＋ 種目を追加",
    unnamed: "（名前なし）",
    no_usable_exercise: "使える種目がないため記録タブに出ません",
    archived_header: "アーカイブ済み ",
    no_group: "(部位なし)",
    restore: "戻す",
    field_name: "名前",
    field_color: "色",
    field_group: "部位",
    delete_group: "この部位を削除",
    move_exercises_first: "先に種目を別の部位へ移してください",
    delete_group_confirm: "この部位を削除します",
    delete_yes: "削除する",
    delete_no: "やめる",
    close: "閉じる",
    duplicate_group: "同じ名前の部位があります",
    duplicate_exercise: "同じ名前の種目があります",
    add: "追加",
    archive_exercise: "この種目をアーカイブ",
    archive_explain: "アーカイブは記録を消しません。過去のログは残り、「種目を追加」に出なくなります",
    field_labels: "ラベル",
    labels_note: "同じ種目で狙いを変えるとき（高重量・高回数など）に付けます。記録タブでラベルを選ぶと、そのラベルの前回だけが出ます",
    label_value: "ラベルの名前",
    label_add: "ラベルを追加",
    duplicate_label: "同じ名前のラベルがあります",
    delete_label_confirm: "このラベルを削除します。過去の記録は消えませんが、同じ名前で作り直しても過去の記録には戻りません",
    row_steps: "± ボタン",
    steps_note: "欄をタップすると − / ＋ が出ます。その幅をここで決めます。重量と回数はそれぞれ 3 つまで。空欄の枠は出しません。全部空にすると、その欄には − / ＋ が出なくなります（タップで空になる動きは残ります）",
    steps_weight: "重量",
    steps_reps: "回数",
    steps_none: "なし",
    steps_exercise_note: "種目ごとの重量の幅は、種目 › 編集 で変えられます",
    steps_side: "位置",
    side_left: "左端",
    side_above: "欄の上",
    side_right: "右端",
    side_keyboard: "キーボードの上",
    steps_side_note: "片手で持つときは、持つ手の側に寄せると親指で届きます",
    field_steps: "± の幅 (kg)",
    row_rest_pos: "休憩タイマー",
    rest_pos_card: "カードの見出し",
    rest_pos_bottom: "画面の下",
    rest_pos_note: "カードの見出し：今までどおり、種目カードの見出しの右端に出します。画面の下：数えている間だけ、タブバーの上に種目名と経過を出します。推移・設定タブでも見えます",
};

const EN_SETTINGS: Settings = Settings {
    title: "Settings",
    back: "Back to Settings",
    row_backup: "Export / Import",
    row_routines: "Routines",
    row_exercises: "Exercises",
    row_history: "Sessions shown",
    history_note: "How many of an exercise's most recent sessions its card shows, newest first.",
    row_drop_sets: "Drop sets",
    drop_sets_note: "Whether the drop-set stages count towards the Progress tab's chart, stats and records. Excluded, progress is based on your main sets alone. The Record tab's totals always count everything.",
    drop_sets_exclude: "Excluded",
    drop_sets_include: "Included",
    drop_pct_label: "Drop by",
    drop_pct_note: "When you add a stage, how much to take off the main set's weight. Only the first stage is worked out from it; from the second on, the previous stage's weight is copied. One decimal place.",
    row_weight_line: "Weight line",
    weight_line_daily: "Daily",
    weight_line_weekly: "Weekly average",
    weight_line_note: "Whether the Progress tab's body-weight line is drawn day by day or smoothed to a weekly average, per period. 1M is always daily and \"All\" is always weekly. Drawn daily, a period with many weigh-ins looks jagged. Only weeks with two or more weigh-ins are averaged; at one a week or fewer the line is unchanged. The weight you read by tapping is always the recorded figure.",
    row_language: "Language",
    language_note: "Exercise and muscle-group names do not change — they are treated as names you gave them. Edit them one by one under Exercises if you want them in another language.",
    edit_group: "Edit muscle group",
    add_group: "Add muscle group",
    edit_exercise: "Edit exercise",
    add_exercise: "Add exercise",
    edit_routine: "Edit routine",
    add_routine: "Add routine",
    routines_empty: "Name a set of exercises you often do together, and you can pull it up with one tap on the Record tab.",
    archive_note: "Archived exercises stop appearing under Add exercise, but their past records stay and can be seen on the Progress tab.",
    add_routine_cta: "+ Add routine",
    add_group_cta: "+ Add muscle group",
    add_exercise_cta: "+ Add exercise",
    unnamed: "(unnamed)",
    no_usable_exercise: "Not shown on the Record tab — it has no usable exercises",
    archived_header: "Archived ",
    no_group: "(no muscle group)",
    restore: "Restore",
    field_name: "Name",
    field_color: "Colour",
    field_group: "Muscle group",
    delete_group: "Delete this muscle group",
    move_exercises_first: "Move the exercises to another muscle group first.",
    delete_group_confirm: "Delete this muscle group?",
    delete_yes: "Delete",
    delete_no: "Cancel",
    close: "Close",
    duplicate_group: "A muscle group with that name already exists.",
    duplicate_exercise: "An exercise with that name already exists.",
    add: "Add",
    archive_exercise: "Archive this exercise",
    archive_explain: "Archiving deletes nothing. Past records stay, and the exercise stops appearing under Add exercise.",
    field_labels: "Labels",
    labels_note: "Use these when you vary your aim on the same exercise — heavy singles, high reps, and so on. Pick a label on the Record tab and you see only that label's last session.",
    label_value: "Label name",
    label_add: "Add a label",
    duplicate_label: "A label with that name already exists.",
    delete_label_confirm: "Delete this label? Your records stay, but making a label with the same name again will not bring them back to it.",
    row_steps: "± buttons",
    steps_note: "Tap a field and − / + appear. Set their steps here: up to three each for weight and reps. Blank slots are not shown; if all are blank, that field shows no − / +. Tapping still clears the field.",
    steps_weight: "Weight",
    steps_reps: "Reps",
    steps_none: "None",
    steps_exercise_note: "Weight steps for each exercise can be set under Exercises › Edit.",
    steps_side: "Position",
    side_left: "Left edge",
    side_above: "Above field",
    side_right: "Right edge",
    side_keyboard: "Above keys",
    steps_side_note: "Holding the phone in one hand? Put them on that side so your thumb can reach.",
    field_steps: "± step (kg)",
    row_rest_pos: "Rest timer",
    rest_pos_card: "Card header",
    rest_pos_bottom: "Bottom of screen",
    rest_pos_note: "Card header: shown at the right of each exercise card's heading, as before. Bottom of screen: while counting, the exercise name and elapsed time show just above the tab bar, also on the Progress and Settings tabs.",
};

// ── core.rs ─────────────────────────────────────────────────────────────────

pub struct Core {
    pub metric_volume: &'static str,
    pub metric_sets: &'static str,
    pub metric_reps: &'static str,
    /// 指標に添える単位。**ボリュームは重量と回数の合成量なので単位を持たない**
    pub unit_sets: &'static str,
    pub unit_reps: &'static str,
    /// 有酸素の指標（推移タブで有酸素の種目を選んだときの 2 択）と単位
    pub metric_time: &'static str,
    pub metric_distance: &'static str,
    pub unit_min: &'static str,
    pub unit_km: &'static str,
    /// 経過表示（日粒度）
    pub today: &'static str,
    pub yesterday: &'static str,
    /// 経過表示（時刻粒度、1 分未満）
    pub just_now: &'static str,
    /// 取り込みが失敗したときの文言。**どれも「次に何をすればよいか」まで書く**
    pub err_empty: &'static str,
    pub err_not_json: &'static str,
    pub err_not_db: &'static str,
    pub err_no_header: &'static str,
    pub err_no_records: &'static str,
    pub err_unreadable: &'static str,
}

const JA_CORE: Core = Core {
    metric_volume: "ボリューム",
    metric_sets: "セット数",
    metric_reps: "回数",
    unit_sets: "セット",
    unit_reps: "回",
    metric_time: "時間",
    metric_distance: "距離",
    unit_min: "分",
    unit_km: "km",
    today: "今日",
    yesterday: "昨日",
    just_now: "たった今",
    err_empty: "中身がありません",
    err_not_json: "データが途中で切れているようです（全文がコピーできているか確認してください）",
    err_not_db: "このアプリの記録ではないようです",
    err_no_header: "1 行目の見出しが読めません（書き出したファイルをそのまま選んでください）",
    err_no_records: "取り込める記録が入っていません",
    err_unreadable: "日付や回数の書き方が変わっていて読めませんでした（日付は 2026-08-01、回数は 10 の形で書いてください）",
};

const EN_CORE: Core = Core {
    metric_volume: "Volume",
    metric_sets: "Sets",
    metric_reps: "Reps",
    unit_sets: "sets",
    unit_reps: "reps",
    metric_time: "Time",
    metric_distance: "Distance",
    unit_min: "min",
    unit_km: "km",
    today: "Today",
    yesterday: "Yesterday",
    just_now: "Just now",
    err_empty: "There is nothing in it.",
    err_not_json: "The data looks cut off — check that you copied all of it.",
    err_not_db: "This does not look like a log from this app.",
    err_no_header: "The header row cannot be read. Please pick the file exactly as it was exported.",
    err_no_records: "There are no records to import.",
    err_unreadable: "The dates or reps are written in a way that cannot be read. Use 2026-08-01 for dates and 10 for reps.",
};

// ── views/progress.rs + views/chart.rs ──────────────────────────────────────

pub struct Progress {
    pub title: &'static str,
    /// 期間セレクタの最後の 1 つ。**他の 4 つ（1M/3M/6M/1Y）は両言語で同じ**なので
    /// 表に持たない（記号に近い短縮で、訳すと逆に読みにくい）
    pub period_all: &'static str,
    /// 記録がまだ 1 件も無い
    pub empty_all: &'static str,
    /// 指標 / 期間セグメントの `aria-label`
    pub pick_metric: &'static str,
    pub pick_period: &'static str,
    /// 対象セレクタ 2 つの `aria-label`。見えるラベルは置かないのでここだけが頼り
    pub pick_group: &'static str,
    pub pick_exercise: &'static str,
    /// 部位セレクタの先頭（部位を選んでいない）。「すべて」ではない — 選ぶと体重の推移だけが出る状態
    pub group_placeholder: &'static str,
    /// 種目セレクタの先頭（部位を選んでいない）。種目が決まっていないことを言う
    pub exercise_placeholder: &'static str,
    /// 種目セレクタの先頭（部位を選んでいる）。その部位の全種目を日ごとに足した 1 本を指す
    pub group_total: &'static str,
    /// 部位も種目も選んでいない（体重の推移だけを出している）ときに、グラフ下へ添える 1 行
    pub weight_only_note: &'static str,
    /// 種目セレクタの `<optgroup>` の見出し
    pub optgroup_exercises: &'static str,
    pub optgroup_archived: &'static str,
    /// 全期間だけ週単位に落ちることの断り。体重の線が出ているかで文が変わる
    pub weekly_note: &'static str,
    pub weekly_note_with_weight: &'static str,
    /// ドロップセットを集計から外していることの断り。**外したことを黙らない**
    /// （記録タブは常に全部数えるので、黙ると同じ日の合計が食い違う理由が出ない）
    pub drops_hidden_note: &'static str,
    /// ラベルのチップ行の `aria-label`。見えるラベルは置かないのでここだけが頼り
    /// （対象セレクタ 2 つと同じ作法）
    pub pick_label: &'static str,
    /// ラベルのチップ行の先頭（絞り込みなし）。
    ///
    /// ★ **`group_placeholder` / `exercise_placeholder` / `group_total` / `period_all` と同語にしない。**
    ///   期間の「全期間」/"All" と 2 つのセレクタの先頭がすぐ隣に並ぶので、
    ///   同じ語だとどれの「すべて」か取り違える（`group_placeholder` の ★ と同じ理由）。
    ///
    /// ★ 記録タブのチップ行の「指定なし」/"Any" とも別語。あちらのチップは
    ///   **今日のログの宛先**も兼ねるので「絞らない」ではなく「付けない」で、
    ///   こちらは表示の絞り込みしか意味しない
    ///   （adr/ux/label-colour-on-the-progress-dots.md）
    pub all_labels: &'static str,
    /// この期間・この対象に記録が無い
    pub empty_period_exercise: &'static str,
    pub empty_period: &'static str,
    /// ラベルで絞った結果が 0 件。**`empty_period_exercise` と分ける** —
    /// 種目には記録があるのにチップで絞って消えた、が読み取れないと
    /// 「すべて」に戻せば見えることに気づけない
    pub empty_period_label: &'static str,
    /// サマリの 3 つ
    pub stat_delta: &'static str,
    pub stat_best: &'static str,
    pub stat_average: &'static str,
    /// 記録テーブルの見出し
    pub col_date: &'static str,
    pub col_content: &'static str,
    pub col_metric: &'static str,
    /// グラフに 1 点も無い
    pub chart_empty: &'static str,
    /// 記録テーブルのページ送りの `aria-label`（ボタンは見た目が記号なので、ここだけが頼り）。
    /// 範囲の表示（`1 – 10 / 全 37 件`）は [`Lang::records_range`] が作る。
    pub pager: &'static str,
    /// 1 ページの件数の選択欄のラベル（見えるラベル）
    pub page_size: &'static str,
    pub page_first: &'static str,
    pub page_prev: &'static str,
    pub page_next: &'static str,
    pub page_last: &'static str,
}

const JA_PROGRESS: Progress = Progress {
    title: "推移",
    period_all: "全期間",
    empty_all: "まだ記録がありません。記録タブで種目を追加すると、ここに推移が出ます",
    pick_metric: "指標",
    pick_period: "期間",
    pick_group: "部位",
    pick_exercise: "種目",
    group_placeholder: "部位を選ぶ",
    exercise_placeholder: "種目を選ぶ",
    group_total: "全種目の合計",
    weight_only_note: "体重の推移です。部位か種目を選ぶと切り替わります",
    optgroup_exercises: "種目",
    optgroup_archived: "アーカイブ済み",
    weekly_note: "全期間は週単位で集計しています",
    weekly_note_with_weight: "全期間は週単位で集計しています（体重は週平均）",
    drops_hidden_note: "ドロップセットの段は含めていません（設定で変えられます）",
    pick_label: "ラベル",
    all_labels: "すべて",
    empty_period_exercise: "この期間、この種目の記録はありません",
    empty_period: "この期間の記録はありません",
    empty_period_label: "この期間、このラベルの記録はありません",
    stat_delta: "前回比",
    stat_best: "期間内ベスト",
    stat_average: "期間内平均",
    col_date: "日付",
    col_content: "内容",
    col_metric: "指標",
    chart_empty: "記録がありません",
    pager: "記録のページ",
    page_size: "表示件数",
    page_first: "最初のページ",
    page_prev: "前のページ",
    page_next: "次のページ",
    page_last: "最後のページ",
};

const EN_PROGRESS: Progress = Progress {
    title: "Progress",
    period_all: "All",
    empty_all: "Nothing recorded yet. Add an exercise on the Record tab and your progress will show up here.",
    pick_metric: "Metric",
    pick_period: "Period",
    pick_group: "Muscle group",
    pick_exercise: "Exercise",
    group_placeholder: "Pick group",
    exercise_placeholder: "Pick exercise",
    group_total: "Group total",
    weight_only_note: "Body weight over time. Pick a group or an exercise to switch.",
    optgroup_exercises: "Exercises",
    optgroup_archived: "Archived",
    weekly_note: "Over all time, figures are grouped by week.",
    weekly_note_with_weight: "Over all time, figures are grouped by week (body weight is a weekly average).",
    drops_hidden_note: "Drop sets are not included. You can change this in Settings.",
    pick_label: "Label",
    all_labels: "All labels",
    empty_period_exercise: "No records for this exercise in this period.",
    empty_period: "No records in this period.",
    empty_period_label: "No records for this label in this period.",
    stat_delta: "vs. last",
    stat_best: "Best in period",
    stat_average: "Average in period",
    col_date: "Date",
    col_content: "Sets",
    col_metric: "Metric",
    chart_empty: "No records",
    pager: "Record pages",
    page_size: "Per page",
    page_first: "First page",
    page_prev: "Previous page",
    page_next: "Next page",
    page_last: "Last page",
};

// ── views/routine.rs ────────────────────────────────────────────────────────

pub struct Routine {
    /// 記録タブの「この日をメニューにする」ボタンとそのシート見出し
    pub save_day_button: &'static str,
    pub save_day_title: &'static str,
    /// 入力の検証。**何を直せばよいかだけを書く**（責める文にしない）
    pub need_name: &'static str,
    pub need_exercise: &'static str,
    pub name_label: &'static str,
    /// メニューが参照している種目が消えている
    pub deleted_exercise: &'static str,
    /// 削除の確認
    pub delete: &'static str,
    pub delete_confirm: &'static str,
    /// **記録が消えないことを先に言う。** ここが一番不安な点
    pub delete_note: &'static str,
    pub delete_yes: &'static str,
    pub delete_no: &'static str,
    pub save: &'static str,
}

const JA_ROUTINE: Routine = Routine {
    save_day_button: "＋ この日をメニューにする",
    save_day_title: "この日をメニューにする",
    need_name: "メニュー名を入れてください",
    need_exercise: "種目を 1 つ以上選んでください",
    name_label: "メニュー名（必須）",
    deleted_exercise: "（削除された種目）",
    delete: "このメニューを削除",
    delete_confirm: "このメニューを削除します",
    delete_note: "記録は 1 件も消えません（メニューは種目の組み合わせを覚えているだけです）",
    delete_yes: "削除する",
    delete_no: "やめる",
    save: "保存",
};

const EN_ROUTINE: Routine = Routine {
    save_day_button: "+ Save this day as a routine",
    save_day_title: "Save this day as a routine",
    need_name: "Please enter a name for the routine.",
    need_exercise: "Please pick at least one exercise.",
    name_label: "Routine name (required)",
    deleted_exercise: "(deleted exercise)",
    delete: "Delete this routine",
    delete_confirm: "Delete this routine?",
    delete_note: "No records are deleted — a routine only remembers which exercises go together.",
    delete_yes: "Delete",
    delete_no: "Cancel",
    save: "Save",
};

// ── views/day.rs ────────────────────────────────────────────────────────────

pub struct Day {
    /// 名前を付けずに保存されたメニュー
    pub unnamed: &'static str,
    /// ヒーローの「最後から N」。**ラベルと値を分けて持つ**（値だけ読めるように）
    pub since_last: &'static str,
    pub back_to_today: &'static str,
    pub today_badge: &'static str,
    /// コピー元の見出し。メニューと日付の両方が出るときだけ文が変わる
    pub menu_heading: &'static str,
    pub from_recent: &'static str,
    pub from_last_menu: &'static str,
    pub add_exercise: &'static str,
    pub body_weight: &'static str,
    pub note: &'static str,
    pub deleted_exercise: &'static str,
    /// 前回までの記録が 1 件も無い
    pub no_last_log: &'static str,
    pub copy_last: &'static str,
    /// 休憩タイマーの見出し語（「休憩 1:23」）
    pub rest: &'static str,
    /// 履歴ブロックの `aria-label`。**表記が日付になると
    /// 「これは過去の記録だ」という語が画面から消える**ので、ここで補う
    pub past_records: &'static str,
    /// セット行の入力欄
    pub weight: &'static str,
    pub reps: &'static str,
    pub delete_set: &'static str,
    /// 段を 1 つ足すボタンの `aria-label`（表示は lucide の
    /// `arrow-down-wide-narrow` のみ）/ 段の入力欄 / 段を消すボタン
    pub drop_add: &'static str,
    pub drop_weight: &'static str,
    pub drop_reps: &'static str,
    pub drop_delete: &'static str,
    /// 保存されない理由。**責めずに「あと何をすれば保存されるか」を書く**
    pub weight_missing: &'static str,
    pub reps_missing: &'static str,
    pub add_set: &'static str,
    /// 有酸素のカード（adr 無し: 部位「有酸素」の種目だけ）。行 = 区間
    pub add_interval: &'static str,
    pub cardio_missing: &'static str,
    pub cardio_total: &'static str,
    pub cardio_time: &'static str,
    pub cardio_speed: &'static str,
    pub cardio_incline: &'static str,
    pub cardio_level: &'static str,
    pub cardio_distance: &'static str,
    pub delete_interval: &'static str,
    /// マシンのピン。**ラベル 1 語で種目メモと読み分ける**
    /// （adr/ux/machine-pins-on-the-exercise.md 決定 3）
    pub pins: &'static str,
    pub pin_value: &'static str,
    pub pin_delete: &'static str,
    pub pin_add: &'static str,
    /// セット間のインターバル。ラベルと単位を分けて持つ（値だけ読めるように）
    /// adr/ux/interval-seconds-on-the-exercise.md
    pub interval: &'static str,
    pub interval_unit: &'static str,
    pub exercise_note: &'static str,
    pub note_open: &'static str,
    pub note_close: &'static str,
    /// 種目をその日から外す
    pub remove_from_day: &'static str,
    pub remove_confirm: &'static str,
    pub remove_yes: &'static str,
    pub remove_no: &'static str,
    /// ラベルのチップ行の `aria-label`。**定義がある種目にしか出ない**
    /// （adr/ux/label-chips-switch-the-history-and-the-copy.md）
    pub labels: &'static str,
    /// 先頭のチップ。**「ラベルなし」にしない** — これは `LabelFilter::Any`
    /// （絞らない）であって「ラベルが無いログだけ」ではない。半年ラベルなしで
    /// 記録してきた利用者が押したときに昨日の記録が出る側の意味にする
    pub label_any: &'static str,
}

const JA_DAY: Day = Day {
    unnamed: "（名前なし）",
    since_last: "最後から ",
    back_to_today: "今日へ戻る",
    today_badge: "今日",
    menu_heading: "トレーニングメニュー",
    from_recent: "最近の記録から",
    from_last_menu: "前回のメニューから始める",
    add_exercise: "種目を追加",
    body_weight: "体重",
    note: "メモ",
    deleted_exercise: "(削除された種目)",
    no_last_log: "記録なし",
    copy_last: "前回をコピー",
    rest: "休憩",
    past_records: "前回までの記録",
    weight: "重量",
    reps: "回数",
    delete_set: "このセットを削除",
    drop_add: "ドロップを足す",
    drop_weight: "ドロップの重量",
    drop_reps: "ドロップの回数",
    drop_delete: "この段を削除",
    weight_missing: "重量未入力",
    reps_missing: "回数を入れると保存されます",
    add_set: "+ セット",
    add_interval: "+ 区間",
    cardio_missing: "どれか 1 つ入れると保存されます",
    cardio_total: "計",
    cardio_time: "時間（分）",
    cardio_speed: "速度（km/h）",
    cardio_incline: "傾斜（%）",
    cardio_level: "レベル",
    cardio_distance: "距離",
    delete_interval: "この区間を削除",
    pins: "ピン",
    pin_value: "ピンの番号",
    pin_delete: "このピンを削除",
    pin_add: "ピンを追加",
    interval: "インターバル",
    interval_unit: "秒",
    exercise_note: "この種目のメモ",
    note_open: "＋ メモ",
    note_close: "－ メモ",
    remove_from_day: "この日から外す",
    remove_confirm: "この日の記録が消えます",
    remove_yes: "外す",
    remove_no: "やめる",
    labels: "ラベル",
    label_any: "指定なし",
};

const EN_DAY: Day = Day {
    unnamed: "(unnamed)",
    since_last: "Last trained ",
    back_to_today: "Back to today",
    today_badge: "Today",
    menu_heading: "Routines",
    from_recent: "From recent records",
    from_last_menu: "Start from your last routine",
    add_exercise: "Add exercise",
    body_weight: "Body weight",
    note: "Note",
    deleted_exercise: "(deleted exercise)",
    no_last_log: "No records",
    copy_last: "Copy last time",
    rest: "Rest",
    past_records: "Past records",
    weight: "Weight",
    reps: "Reps",
    delete_set: "Delete this set",
    drop_add: "Add a drop stage",
    drop_weight: "Drop weight",
    drop_reps: "Drop reps",
    drop_delete: "Delete this stage",
    weight_missing: "No weight yet",
    reps_missing: "Enter reps and this set is saved",
    add_set: "+ Set",
    add_interval: "+ Interval",
    cardio_missing: "Fill in any field and this interval is saved",
    cardio_total: "Total",
    cardio_time: "Time (min)",
    cardio_speed: "Speed (km/h)",
    cardio_incline: "Incline (%)",
    cardio_level: "Level",
    cardio_distance: "Distance",
    delete_interval: "Delete this interval",
    pins: "Pins",
    pin_value: "Pin number",
    pin_delete: "Delete this pin",
    pin_add: "Add a pin",
    interval: "Interval",
    interval_unit: "s",
    exercise_note: "Note for this exercise",
    note_open: "+ Note",
    note_close: "- Note",
    remove_from_day: "Remove from this day",
    remove_confirm: "This day's record will be deleted.",
    remove_yes: "Remove",
    remove_no: "Cancel",
    labels: "Labels",
    label_any: "Any",
};

// ── views/help.rs ───────────────────────────────────────────────────────────

/// ホーム画面への追加の案内。
///
/// ★ **iOS では Safari のタブと standalone PWA で `localStorage` が共有されない。**
/// 先に追加しないと記録が引き継がれないので、この文言群は「損失を防ぐ案内」であって
/// 単なる使い方の説明ではない（adr/ux/install-guide-banner-and-sheet.md）。
pub struct Help {
    pub banner_title: &'static str,
    pub banner_body: &'static str,
    pub banner_cta: &'static str,
    pub banner_dismiss: &'static str,
    pub row_label: &'static str,
    pub sheet_title: &'static str,
    pub why_split: &'static str,
    pub why_invisible: &'static str,
    pub why_offline: &'static str,
    pub step1: &'static str,
    pub step1_safari: &'static str,
    pub step1_other: &'static str,
    pub step2: &'static str,
    pub step2_note: &'static str,
    pub step3: &'static str,
    pub ipad_note: &'static str,
    pub verify_title: &'static str,
    pub verify_body: &'static str,
    pub already_title: &'static str,
    pub already_lead: &'static str,
    pub already_where: &'static str,
    pub already_body: &'static str,
    pub already_order: &'static str,
}

const JA_HELP: Help = Help {
    banner_title: "記録を付ける前にホーム画面に追加してください",
    banner_body: "Safari のタブで付けた記録は引き継がれません",
    banner_cta: "追加のしかた ›",
    banner_dismiss: "この案内を今後表示しない",
    row_label: "ホーム画面への追加のしかた",
    sheet_title: "ホーム画面に追加",
    why_split: "iPhone では、Safari のタブとホーム画面のアプリで記録の保存場所が分かれています。",
    why_invisible: "Safari のタブで付けた記録は、ホーム画面に追加したあとでは見えません。まだ記録していないなら、先に追加してください。",
    why_offline: "追加すると、電波の届かないジムでも開けて、ホーム画面のアイコンから 1 タップで起動します。",
    step1: "1. 画面の下のまん中にある共有ボタンを押す",
    step1_safari: "Safari で開いてください。",
    step1_other: "他のブラウザだとこの手順は使えません。",
    step2: "2. 「ホーム画面に追加」を選ぶ",
    step2_note: "リストを下にスクロールすると出てきます。",
    step3: "3. 右上の「追加」を押す",
    ipad_note: "図は iPhone を縦向きで使っているときの画面です。iPad では共有ボタンは画面の上のほうにあります。",
    verify_title: "追加できたかの確かめ方",
    verify_body: "ホーム画面のアイコンから開くと、この注意書きが出なくなります。まだ出ているならブラウザのタブのままです。",
    already_title: "すでに Safari で記録してしまった場合",
    already_lead: "移せます。",
    already_where: "Safari のタブのまま",
    already_body: "設定タブを開いて「エクスポート」でファイルに保存し、ホーム画面のアプリ側の「インポート」で取り込んでください。",
    already_order: "ホーム画面に追加してから書き出そうとしても、そちらは空なので意味がありません。順番に注意してください。",
};

const EN_HELP: Help = Help {
    banner_title: "Add this to your home screen before you start logging",
    banner_body: "Records made in a Safari tab are not carried over.",
    banner_cta: "How to add it ›",
    banner_dismiss: "Do not show this again",
    row_label: "How to add it to your home screen",
    sheet_title: "Add to home screen",
    why_split: "On iPhone, a Safari tab and a home-screen app store your records in separate places.",
    why_invisible: "Records made in a Safari tab are not visible once you add the app to your home screen. If you have not logged anything yet, add it first.",
    why_offline: "Once added, it opens in a gym with no signal, and launches in one tap from the home-screen icon.",
    step1: "1. Tap the share button at the bottom centre of the screen",
    step1_safari: "Open this in Safari.",
    step1_other: "These steps do not work in other browsers.",
    step2: "2. Choose \"Add to Home Screen\"",
    step2_note: "Scroll down the list to find it.",
    step3: "3. Tap \"Add\" at the top right",
    ipad_note: "The figures show an iPhone held upright. On iPad the share button is near the top of the screen.",
    verify_title: "How to check it worked",
    verify_body: "Open it from the home-screen icon and this notice stops appearing. If it is still there, you are in a browser tab.",
    already_title: "If you already logged records in Safari",
    already_lead: "You can move them.",
    already_where: "While still in the Safari tab,",
    already_body: "open the Settings tab, save a file with Export, then load it with Import in the home-screen app.",
    already_order: "Exporting after you add it to the home screen achieves nothing — that side is empty. The order matters.",
};

// ── views/manual.rs ─────────────────────────────────────────────────────────

/// マニュアルの 1 章の文言。**章の骨格（順序・図の有無）は `manual.rs` の
/// [`crate::manual::Chapter`] / [`crate::manual::MANUAL_CHAPTERS`] が持つ。**
///
/// ★ **`fig` は言語別。** クリップは要素の外接矩形なので内容依存で、同じ章でも
///   ja / en で寸法が違いうる（`adr/architecture/manual-figures-as-served-screenshots.md`）。
pub struct ChapterText {
    pub title: &'static str,
    /// 段落 3〜5。**図が無くても本文だけで手順が完結すること**
    /// （図はオフラインでは出ないので、あくまで補助）。
    pub body: &'static [&'static str],
    /// 図の alt。**1 行に収まる短いラベル**にすること。説明は `body` が持つ。
    ///
    /// ★ **WebKit は alt を折り返さない。** `RenderImage::paintMissingImageState` →
    ///   `hasRoomForAltText` が alt 全文を 1 本の `TextRun` として測り、幅に収まらなければ
    ///   **何も描かない**。Blink は折り返して出すので Chrome で見ても気づけないが、
    ///   主対象は iPhone なので、長い alt は圏外で**図の代わりに何も出ない**ことになる。
    ///   上限は `every_language_has_the_same_manual_chapters` が言語別に固定している。
    pub fig_alt: &'static str,
    /// 図の宣言寸法（デバイスピクセル）。`<img width height>` に出してレイアウトシフトを
    /// 防ぐ値で、`manual::tests::every_manual_figure_exists_with_the_declared_size` が
    /// `public/manual/<lang>/<id>.webp` の実ファイルと突き合わせる。
    ///
    /// ★ 撮り直して寸法が動いたらここを手で直す。放っておくと E2E（配信物の
    ///   `<img>` と実ファイルの比較）が落ちる。`.githooks/pre-commit` のコメント参照。
    pub fig: Option<(u32, u32)>,
}

/// 使い方マニュアル全体の文言。
///
/// ★ **設定タブの節として持つ**（シートにしない）理由と、記録タブに出す
///   `hint_*` の排他条件・配置は `adr/ux/manual-as-a-settings-section-with-one-open-chapter.md`
///   に書く。
pub struct Manual {
    /// 設定タブの行ラベル。マニュアル節の `<h1>` にも使う。
    pub row_label: &'static str,
    /// 圏外では図が出ないことを先に言う。「黙って欠ける」を作らない
    pub offline_note: &'static str,
    /// 図はライトテーマの画面であることを断る（ダークテーマ利用者への注記）
    pub light_note: &'static str,
    /// ホーム画面追加は `help.rs` の手順シートが説明済みなので、重複させず 1 行で誘導する
    pub see_install_help: &'static str,
    /// 記録タブに初回だけ出す手掛かり（`install_hint` と同じ 3 点セット）の本文
    pub hint_body: &'static str,
    pub hint_cta: &'static str,
    /// ✕ の `aria-label`（見た目は ✕ でも支援技術には言葉で届く）
    pub hint_dismiss: &'static str,
    /// [`crate::manual::MANUAL_CHAPTERS`] と同じ順・同じ長さ
    pub chapters: &'static [ChapterText],
}

const JA_MANUAL: Manual = Manual {
    row_label: "活用方法",
    offline_note: "圏外では図が表示されません。文章だけで手順が分かるようにしてあります。",
    light_note: "図はライトテーマの画面です。ダークテーマで使っていても配置は同じです。",
    see_install_help: "ホーム画面への追加は「ホーム画面への追加のしかた」を見てください。",
    hint_body: "設定タブの「活用方法」でまとめて確認できます。",
    hint_cta: "活用方法を見る ›",
    hint_dismiss: "この案内を今後表示しない",
    chapters: &[
        ChapterText {
            title: "推移タブの絞り込み",
            body: &[
                "推移タブには「部位」と「種目」の2つのセレクタがあります。",
                "部位を選ぶと、種目セレクタの候補はその部位の種目だけになります。",
                "種目を直接選ぶと、部位セレクタは自動でその種目の部位に切り替わります。",
                "部位セレクタを「部位を選ぶ」に戻すと種目の選択も外れ、体重の推移だけが出ます。",
                "部位だけ選ぶと種目セレクタは「全種目の合計」になり、その部位の全種目を日ごとに足した 1 本が出ます。",
                "最後に選んだ組み合わせは端末に残り、次に開いたときも引き継がれます。",
            ],
            fig_alt: "部位と種目のセレクタ",
            fig: Some((770, 128)),
        },
        ChapterText {
            title: "グラフの読み取り欄",
            body: &[
                "読み取り欄は常に表示され、既定では一番新しい点の日付と数値を示します。",
                "グラフをタップすると、読み取り欄はタップした点へ移動します（値は変わりません）。",
                "指標が「ボリューム」のとき、重量未入力のセットは1kgとして計算されます。",
                "自重種目では実質「総レップ数」、時間で数える種目では「総秒数」になります。",
                "期間を「全期間」にすると、日ごとの点が週単位にまとめられます。",
                "週単位では、指標は週の合計、体重は週の平均です。",
                "3M・6M・1Yの体重の線は、設定タブの「体重の線」で日ごとか週平均かを期間ごとに選べます。",
                "既定は3M・6Mが日ごと、1Yが週平均。1Mは常に日ごとです。週1回以下の計量なら週平均でも線は変わりません。",
                "体重の第2軸は、指標のグラフが表示されているときだけ重ねて出ます。",
                "指標に記録が無い期間では、体重の記録があっても第2軸は出ません。",
            ],
            fig_alt: "グラフと下の読み取り欄",
            fig: Some((734, 438)),
        },
        ChapterText {
            title: "前回をコピー",
            body: &[
                "「前回をコピー」はその日のセットが空のときだけ出ます。",
                "入るのは直近1回分だけ。表示件数を2〜3件にしても変わりません。",
                "種目メモは今日の欄が空のときだけ入ります。書いてあれば上書きしません。",
                "セットメモは今日その行に書いた内容が優先。空の行にだけ前回のメモが入ります。",
                "体重とその日の体調メモは持ち込みません。",
                "コピーで入ったセットには時刻が付きません。重量か回数を打ち直した行にだけ、その時刻が入ります。",
                "時刻が入ったセットがあると、その種目のカードの見出しに「休憩 m:ss」が出ます。打ち直しでは戻らず、次の行の回数を打つと0:00から数え直します。",
                "インターバル秒に達すると✓が付き、10分経つと消えます。画面を消しても、点け直せば正しい秒数になります（ロック画面には出ません）。設定タブの『休憩タイマー』で「画面の下」にすると、タブバーの上にも出せます。",
                "直すときは欄をタップすると空になるので、そのまま打てます。何も打たずに離れれば元に戻ります。欄の上に出る − / ＋ の幅と位置（左端・右端・欄の上・キーボードの上）は設定タブの『± ボタン』で、種目ごとには種目の編集で変えられます。",
            ],
            fig_alt: "空のカードと「前回をコピー」",
            fig: Some((762, 618)),
        },
        ChapterText {
            title: "種目ごとのラベル",
            body: &[
                "ラベルは種目ごとに、設定タブの「種目」→編集シート→「ラベル」で定義します（1種目6個、名前12文字まで）。",
                "最初からある種目にはラベルがなく、用途は同じ種目で狙い（高重量・高回数など）を変えることです。",
                "行の左端の色見本で色を選べます。新規ラベルには重ならない色が自動で付き、色の意味は推移タブに出ます。",
                "定義すると記録タブのカードにチップが出ます（種目名の下）。先頭は「指定なし」（絞らない意味）。",
                "ラベルを選ぶと「前回までの記録」と「前回をコピー」がそのラベルの回だけになります。",
                "記録が無ければ「記録なし」と出てコピーのボタンも出ません。ラベルなしの前回には落ちません。",
                "ラベルは「その日・その種目に1つ」。セットを入れないと保存されず「指定なし」に戻ります。",
                "定義を消すのは行の✕だけ（確認あり）。名前を空にしても定義は消えません。",
                "削除しても過去の記録は消えず、同名で作り直しても紐づき直しません。",
                "削除したラベルを選んでいた場合は「指定なし」に戻ります。",
                "書き出すTSVには「ラベル」列がありますが、色は含まれません。",
            ],
            fig_alt: "カードのラベルのチップ行",
            fig: Some((710, 164)),
        },
        ChapterText {
            title: "ラベルで推移を絞る",
            body: &[
                "推移タブでラベル定義のある種目を選ぶと、セレクタの下にチップの行が出ます。",
                "部位だけの選択時や、ラベル未定義の種目では出ません（複数種目の合算はできないため）。",
                "先頭チップは「すべて」。押すとグラフの点・記録の表・統計がそのラベルの日だけに絞られます。",
                "記録タブの先頭チップは「指定なし」で語が違います。",
                "「すべて」のとき、ラベル付きの日の点だけがその色で出ます。折れ線・軸・体重の破線は色を変えません。",
                "チップ行そのものが凡例で、グラフの上に別の凡例はありません。",
                "各チップの丸が色を示し、先頭「すべて」の丸はラベルなしの色を指します。",
                "色が読めなくてもグラフの意味は変わりません。",
                "この絞り込みは端末に残りません。部位・種目の選択とは違い、指標や期間と同じ「今の見方」の扱いです。",
                "種目を切り替えると絞りは外れます（ラベルは種目ごとに別のIDのため）。部位だけの変更では外れません。",
                "ラベルを削除すると「すべて」に戻ります。",
                "絞った結果記録が無ければ「この期間、このラベルの記録はありません」と出ます。「すべて」に戻すか期間を広げれば見えます。",
                "点が多いと最新の点にしか色が出ません。",
                "チップで1つに絞ると点数が減り、色も戻ります（推移を追うにはチップ絞りが本線です）。",
                "「全期間」では週単位にまとまり、週の点が全部同じラベルのときだけ色が残ります（1つに絞れば消えません）。",
            ],
            fig_alt: "ラベルのチップと色付きの点",
            fig: Some((770, 738)),
        },
        ChapterText {
            title: "「＋ メモ」で開く4つ",
            body: &[
                "「＋ メモ」を押すと、ピン・インターバル（秒）・種目メモ・セット行のメモの4つが一度に開きます。",
                "「－ メモ」を押すと4つまとめて畳まれます。",
                "ピンとインターバルは種目そのものに貼り付く設定で、日をまたいで残ります（マシンの設定値の打ち直しを防ぎます）。",
                "閉じているあいだも、入力済みの内容は薄い字で読めます。確認のためだけに開き直す必要はありません。",
                "インターバルは参考の秒数の表示で、カウントダウンはありません。",
                "開いているあいだ、その日に打ったセットの右端に時刻が出ます（コピーのまま触っていない行は空）。日付の横の開始–終了はいつでも見えます。",
            ],
            fig_alt: "一斉に開いた4つの入力欄",
            fig: Some((718, 1024)),
        },
        ChapterText {
            title: "ドロップセット",
            body: &[
                "セット行の回数欄の右のアイコン（下向き矢印）で、メインセットの下に段が1行増えます（＋メモを開かなくても押せます）。",
                "段には番号が付きません（メインセットとの違いです）。",
                "1段目の重量は、メインセットの重量から落とし幅を引いた値が入ります（既定20%、設定タブの「ドロップセット」で変更可）。",
                "2段目からは落とし幅を掛け直さず、前の段の重量をそのままコピーします。回数はどの段も空で始まります。",
                "重量が入らないセット（自重種目など）は、段の重量も空のままです。",
                "段の行の＋でさらに足せます（1メインセットにつき4段まで、上限で＋が消えます）。行ごとの✕で消せます。",
                "段を足しただけで回数が空の行は保存されず、「回数を入れると保存されます」と出ます。",
                "推移タブは既定で段を含めません（含めると基準が日によって膨らむため）。",
                "設定タブの「ドロップセット」で切り替えられ、効く範囲はグラフ・統計・記録の一覧です。",
                "含めない設定で実際に段があると、推移タブに「ドロップセットの段は含めていません（設定で変えられます）」と出ます。",
                "記録タブの合計・カレンダー・月ごとの集計は、設定にかかわらず常に段も数えます。",
                "そのため同じ日でも記録タブと推移タブで合計が違って見えることがあります。",
                "「＋ セット」の行には段が付きません。",
                "前回をコピー・メニューの展開・日のコピーは段ごと持ってきます。",
                "カードの「前回までの記録」にはメインセットだけ出ます。",
            ],
            fig_alt: "段が2つ入ったセット行",
            fig: Some((710, 510)),
        },
        ChapterText {
            title: "有酸素を記録する",
            body: &[
                "「種目を追加」で部位「有酸素」を開き、機種を選びます。カードには、その機種の欄が出ます。",
                "1 行が 1 区間です。時間・速度・傾斜などを打つと、カードの下の合計の行に、計算できる距離やペースが出ます。",
                "途中で速度や傾斜を変えたら「+ 区間」を押します。直前の行の値が写り、時間欄にフォーカスが移るので、変えた欄だけ打ち直せます。",
                "時間は分で打ちます。7.5 と打てば 7 分 30 秒として保存されます。",
                "単位は km・km/h・%・m に固定です。設定では変わりません。",
                "有酸素の行には重量と回数が無いので、「前回をコピー」は区間をそのまま持ち込みます。",
                "推移タブでは、有酸素の種目を時間（分）か距離（km）でグラフにします。",
            ],
            fig_alt: "2 区間と合計",
            fig: Some((762, 676)),
        },
        ChapterText {
            title: "空の日から始める",
            body: &[
                "候補リストは、その日にまだ1枚もカードが無いときだけ出ます。",
                "1種目でも追加すると候補は消え、未来の日には出ません。",
                "「最近の記録から」は直近180日以内・最大4件まで遡ります。種目名も表示され、同じ部位の日でも見分けられます。",
                "候補を選ぶとその日は「実施済み」として扱われ、カレンダーのドット・月末の集計・グラフに反映されます。",
                "「最近の記録から」はセット付きの記録をそのままコピーするので必ず実施済みになります。",
                "保存したメニューを展開する場合は違い、履歴の無い種目は空のカードだけになります。",
                "メニューの全種目に履歴が無ければ、その日は実施済みになりません。",
                "やらなかった種目があれば、そのカードの「この日から外す」で取り消せます。",
            ],
            fig_alt: "空の日に出る候補リスト",
            fig: Some((762, 734)),
        },
        ChapterText {
            title: "部位の折りたたみ",
            body: &[
                "部位ごとに折りたためる一覧は3か所にありますが、同時に開ける数が違います。",
                "設定タブの「種目」節と、記録タブの「種目を追加」シートは、どちらも一度に1つの部位しか開けません。",
                "メニュー編集シートの「選択中」だけは複数の部位を同時に開けます（胸と脚を行き来する使い方を想定）。",
                "メニューを作る入口は2つあります。",
                "「＋ この日をメニューにする」は、その日に実際にセット付きの記録があるときだけ出ます（空のカードだけでは出ません）。",
            ],
            fig_alt: "1つだけ開く種目の追加シート",
            fig: Some((786, 1030)),
        },
        ChapterText {
            title: "並び替え",
            body: &[
                "並び替えは3か所で掴む場所と待ち時間が違います。",
                "種目カードの見出し行とメニュー編集シートの行は、掴んでから250ミリ秒待つと始まります。",
                "セット行だけは違い、左端のセット番号を掴んだ瞬間に動き始めます（待ち時間はありません）。",
                "見出し行やメニューの行が待つのは、即座に動くと縦のフリックスクロールと区別できないためです。",
                "キーボードでの並び替えはAlt+↑/↓で行えます（矢印キーだけでは入力欄のカーソル移動と衝突します）。",
            ],
            fig_alt: "番号で持ち上げたセット行",
            fig: Some((710, 332)),
        },
        ChapterText {
            title: "書き出しと読み込み",
            body: &[
                "設定タブの「エクスポート / インポート」でTSV形式のファイルを書き出せます。",
                "TSVファイルは表計算ソフトでそのまま開けます。",
                "iOSでは共有シートから「ファイルに保存」を選んでください。",
                "読み込みは基本的に追加だけです。",
                "同じ日・同じ種目でセットの内容が食い違う場合は、「セット数→ボリューム→各セットの中身」の順で比べて多いほうが残ります。",
                "ファイル側が多ければ今ある記録が入れ替わり、確認画面に「入れ替わる記録があります」と出ます。",
                "今ある記録のほうが多ければ何も起きず「新しく取り込むものはありません」と出ます。",
                "この場合、ファイルの内容は捨てられます。",
                "取り込んだ直後なら「元に戻す」で戻せます。",
                "1度目は確認表示、もう一度押すと実際に戻ります。",
                "シートを閉じるとこの機会は失われます。",
                "TSVには種目のID・色・並び順・アーカイブ状態は含まれません。",
                "記録時刻の列は書き出されますが、読み込み時には使われません。",
            ],
            fig_alt: "書き出しと読み込みのシート",
            fig: Some((786, 540)),
        },
        ChapterText {
            title: "新機能のお知らせ",
            body: &[
                "新しい機能が入ると、画面の一番上に細い帯が出ます。",
                "記録・推移・設定のどのタブでも同じ位置に出ます。",
                "押すと、まだ読んでいないぶんをまとめて1枚で読めます。",
                "複数回分たまっていても1回で読み切れます。",
                "帯の✕を押すか開いた画面を閉じると既読になり、その回のお知らせは二度と出ません。",
                "アプリの中に読み返す場所はありません。",
                "開いたまま閉じずに離れると未読のままで、次も出ます。",
                "使い始めたばかりの端末や、この仕組みが入る前から使っている端末には過去のお知らせは出ません。",
                "次の新しいお知らせが入ったときから出ます。",
            ],
            fig_alt: "画面最上段のお知らせの帯",
            fig: Some((786, 202)),
        },
    ],
};

const EN_MANUAL: Manual = Manual {
    row_label: "Making the most of it",
    offline_note: "Offline, the figures do not load. The text alone is enough to follow each step.",
    light_note: "The figures show the light theme. The layout is the same if you use the dark theme.",
    see_install_help: "See \"How to add it to your home screen\" for adding this app to your home screen.",
    hint_body: "See \"Making the most of it\" in the Settings tab for a rundown.",
    hint_cta: "Make the most of it ›",
    hint_dismiss: "Do not show this again",
    chapters: &[
        ChapterText {
            title: "Filtering on the Progress tab",
            body: &[
                "The Progress tab has two selectors: muscle group and exercise.",
                "Choosing a group narrows the exercise selector to that group's exercises only.",
                "Choosing an exercise switches the group selector to that exercise's group automatically.",
                "Setting the group back to \"Pick group\" also clears the exercise, and only body weight over time is shown.",
                "Picking only a group sets the exercise selector to \"Group total\", which shows one line adding up every exercise in that group, day by day.",
                "The last combination picked stays on the device and persists next time you open the tab.",
            ],
            fig_alt: "The group and exercise selectors",
            fig: Some((770, 128)),
        },
        ChapterText {
            title: "Reading the chart",
            body: &[
                "The readout line under the chart is always visible and shows the latest point by default.",
                "Tapping the chart moves the readout to that point — tapping doesn't change a value.",
                "When the metric is Volume, a set with no weight counts as 1kg.",
                "For bodyweight exercises this becomes \"total reps\"; for time-based ones, \"total seconds.\"",
                "Setting the period to \"All\" groups the daily points by week.",
                "Weekly, the metric becomes a sum and body weight becomes an average.",
                "For 3M, 6M and 1Y, choose per period under \"Weight line\" in Settings whether the body-weight line is daily or a weekly average.",
                "By default 3M and 6M are daily and 1Y is weekly; 1M is always daily. At one weigh-in a week or fewer, weekly changes nothing.",
                "The body-weight second axis only overlays when the metric chart has something to show.",
                "In a period with no metric records, the second axis doesn't appear even with body weight logged.",
            ],
            fig_alt: "A chart with the readout line below it",
            fig: Some((734, 438)),
        },
        ChapterText {
            title: "Copy last time",
            body: &[
                "\"Copy last time\" only appears while today's sets are still empty.",
                "Only the single most recent record loads, even with the history count set to 2 or 3.",
                "The exercise note fills in only when today's is empty; it never overwrites what you typed.",
                "A set's note keeps what you typed today; the previous note fills only empty rows.",
                "Body weight and the day's condition note are never copied.",
                "Copied sets carry no time. Only a row whose weight or reps you retype gets the time you typed it.",
                "When a set has a time, its exercise card shows \"Rest m:ss\" in the heading. Retyping does not reset it; typing reps on the next row starts it again at 0:00.",
                "It shows ✓ once the interval is reached and disappears after 10 minutes. Switching the screen off and back on shows the right time (it does not appear on the lock screen). Under Settings › Rest timer, \"Bottom of screen\" also shows it just above the tab bar.",
                "To fix a value, tap the field: it clears, so you can type straight over it. Leave it without typing and the value comes back. The − / + steps and their position (left edge, right edge or above the field) are set under Settings › ± buttons, and per exercise under Exercises › Edit.",
            ],
            fig_alt: "An empty card with Copy last time",
            fig: Some((762, 618)),
        },
        ChapterText {
            title: "Labels on an exercise",
            body: &[
                "Labels are defined per exercise, from Settings → \"Exercises\" → the edit sheet → \"Labels\" (up to 6 per exercise, names up to 12 characters).",
                "Exercises that ship with the app have no labels; they exist for switching the goal on the same exercise — heavy weight vs. high reps.",
                "Pick a colour from the swatch at the row's left edge. New labels get an automatic non-colliding colour, shown on the Progress tab.",
                "Once defined, a chip row appears on that exercise's Record-tab card, below the name. The first chip, \"Any,\" is the default (no filter).",
                "Picking a label narrows \"Past records\" and \"Copy last time\" to sessions with that label.",
                "With no records for that label, it shows \"No records\" and hides \"Copy last time\" — it never falls back to the label-less record.",
                "A label applies to one exercise per day; picking one without entering a set isn't saved and resets to \"Any.\"",
                "Only the row's ✕ deletes a label (with confirmation) — clearing its name does not.",
                "Deleting a label keeps past records; recreating the same name doesn't relink them.",
                "A deleted, selected label resets to \"Any.\"",
                "The exported TSV has a \"Label\" column, but not the colour.",
            ],
            fig_alt: "The label chips on a card",
            fig: Some((710, 164)),
        },
        ChapterText {
            title: "Filtering progress by label",
            body: &[
                "On the Progress tab, choosing an exercise with labels defined shows a chip row below the selectors.",
                "It doesn't appear for a muscle-group-only selection or for an exercise with no labels (labels can't combine across exercises).",
                "The first chip, \"All labels,\" narrows the chart's points, the record table, and the stats to that label's days.",
                "The Record tab's first chip reads \"Any\" instead — a different word.",
                "Under \"All labels,\" only labelled days are drawn in their colour. The line, axes, and body-weight dashed line never change colour.",
                "The chip row itself is the legend, with no separate legend above the chart.",
                "Each dot shows a colour, and the \"All labels\" dot is the unlabelled colour.",
                "The chart's meaning holds even if you can't tell colours apart.",
                "This filter isn't remembered on the device — unlike the group and exercise, it's treated like the metric or period, as \"how you're looking now.\"",
                "Switching exercises clears the filter (labels use a separate ID per exercise); changing only the group doesn't.",
                "Deleting the label resets the filter to \"All labels.\"",
                "If filtering leaves no records, it shows \"No records for this label in this period.\" Switch back to \"All labels\" or widen the period to see them.",
                "With many points, colour only shows on the latest one.",
                "Narrowing to one chip brings the point count down and the colour back — narrowing is the main way to follow one label's trend.",
                "Setting the period to \"All\" groups points by week; a week keeps its colour only when every point shares one label (narrowing to one label keeps colour, even under \"All\").",
            ],
            fig_alt: "Label chips and coloured dots",
            fig: Some((770, 738)),
        },
        ChapterText {
            title: "The four things \"+ Note\" opens",
            body: &[
                "Tapping \"+ Note\" opens four things at once: pins, interval (seconds), the exercise note, and each set's note.",
                "Tapping \"- Note\" folds all four back up together.",
                "Pins and interval attach to the exercise itself and carry over across days (so you don't retype a machine's settings each time).",
                "Anything already filled in stays visible in dim text while closed — no need to reopen just to check it.",
                "The interval is only a reference number of seconds; there's no countdown.",
                "While open, each set you typed today shows its time at the right edge (rows left as copied stay blank). The day's start–end next to the date is always visible.",
            ],
            fig_alt: "The four fields opened at once",
            fig: Some((718, 1024)),
        },
        ChapterText {
            title: "Drop sets",
            body: &[
                "Tapping the icon (a down arrow) next to a set row's reps field adds one drop below the main set (works without opening \"+ Note\").",
                "Drops have no number, unlike a main set.",
                "The first drop's weight is prefilled as the main weight minus the drop percentage (default 20%, changeable under \"Drop sets\" in Settings).",
                "From the second drop onward, the percentage isn't reapplied — each drop copies the weight above it. Reps always start empty on every drop.",
                "For sets with no weight (bodyweight exercises, for example), a drop's weight also starts empty.",
                "The + on a drop's row adds another drop (up to 4 per main set; the + disappears at the limit). Each drop has its own ✕ to remove it.",
                "A drop with empty reps isn't saved; that row shows \"Enter reps and this set is saved.\"",
                "The Progress tab excludes drops by default (including them would inflate the day's baseline).",
                "Toggle it under \"Drop sets\" in Settings — it affects the chart, stats, and record list.",
                "When drops are excluded and the range actually has some, the Progress tab shows \"Drop sets are not included. You can change this in Settings.\"",
                "The Record tab's totals, calendar, and monthly aggregates always count drops, whatever the setting says.",
                "Because of that, the same day's total can differ between the Record tab and the Progress tab.",
                "A row added with \"+ Set\" never gets a drop.",
                "\"Copy last time,\" expanding a routine, and copying a day all bring drops along.",
                "The card's \"Past records\" shows only the main set.",
            ],
            fig_alt: "A set row with two drop stages",
            fig: Some((710, 510)),
        },
        ChapterText {
            title: "Logging cardio",
            body: &[
                "Pick the Cardio group in \"+ Add exercise\", then a machine. The card shows that machine's fields.",
                "One row is one interval. Fill in the minutes, speed, incline and so on; the total row below the card works out the distance or pace it can.",
                "When you change the speed or incline partway through, tap \"+ Interval\". The row copies the previous values and the minutes field takes focus, so you only retype what changed.",
                "Minutes are typed as minutes: 7.5 is saved as 7 min 30 s.",
                "The units are fixed at km, km/h, % and m. Settings don't change them.",
                "A cardio row has no weight or reps, so \"Copy last time\" carries the intervals across as they are.",
                "On the Progress tab, a cardio exercise is charted by time (min) or distance (km).",
            ],
            fig_alt: "2 intervals and their total",
            fig: Some((762, 676)),
        },
        ChapterText {
            title: "Starting from an empty day",
            body: &[
                "The candidate list only appears on a day with no cards yet.",
                "It disappears once a card is added, and never appears on a future day.",
                "\"From recent records\" looks back up to 180 days and shows at most 4 candidates, with exercise names shown so same-group days can be told apart.",
                "Picking a candidate marks the day as trained, reflected in the calendar dot, month totals, and the chart.",
                "\"From recent records\" always copies actual sets, so it always counts as trained.",
                "Expanding a saved routine differs: exercises with no history get only an empty card.",
                "If none of the routine's exercises have history, the day isn't marked as trained at all.",
                "Use \"Remove from this day\" on a card to take back out an exercise you didn't actually do.",
            ],
            fig_alt: "The candidate list on an empty day",
            fig: Some((762, 734)),
        },
        ChapterText {
            title: "Collapsing by muscle group",
            body: &[
                "There are three places with a fold-by-muscle-group list, and each allows a different number open at once.",
                "The \"Exercises\" section in Settings and the \"Add exercise\" sheet on the Record tab both allow only one group open at a time.",
                "The routine-editing sheet's \"Selected\" list is the exception — it allows several groups open at once (for jumping between, say, chest and legs).",
                "There are two entry points for creating a routine.",
                "\"+ Save this day as a routine\" only appears once the day has logged sets — an empty card alone isn't enough.",
            ],
            fig_alt: "The Add exercise sheet, one group open",
            fig: Some((786, 1030)),
        },
        ChapterText {
            title: "Reordering",
            body: &[
                "The three places you can drag to reorder differ in where you grab and how long you wait.",
                "An exercise card's header row and a row in the routine-editing sheet start reordering after you hold for 250 milliseconds.",
                "Set rows are the exception — grabbing the set number at the left edge starts moving it instantly, with no wait.",
                "Header and routine rows wait because moving instantly would be indistinguishable from a vertical scroll flick.",
                "From a keyboard, reorder with Alt+↑/↓ — plain arrow keys are reserved for moving the cursor inside the input.",
            ],
            fig_alt: "A set row lifted by its number",
            fig: Some((710, 332)),
        },
        ChapterText {
            title: "Export and import",
            body: &[
                "\"Export / Import\" in the Settings tab writes out a TSV file.",
                "The TSV file opens directly in a spreadsheet app.",
                "On iOS, choose \"Save to Files\" from the share sheet.",
                "Importing only ever adds.",
                "When the same day and exercise have sets that disagree, they're compared in order — set count, then volume, then each set's contents — and the larger one wins.",
                "If the file has more, it replaces what you have; the confirmation screen shows \"Some records will be replaced.\"",
                "If what you have is larger, nothing happens and it shows \"There is nothing new to import.\"",
                "In that case, the file's version is discarded.",
                "Right after an import, \"Undo\" can reverse it.",
                "The first press only arms a confirmation, and a second press undoes it.",
                "Closing the sheet gives up that chance to undo.",
                "A TSV file doesn't include an exercise's ID, colour, sort order, or archived state.",
                "The time-of-day column is written on export but not read back on import.",
            ],
            fig_alt: "The export and import sheet",
            fig: Some((786, 540)),
        },
        ChapterText {
            title: "What's new",
            body: &[
                "When a new feature ships, a thin banner appears at the top of the screen.",
                "It appears in the same place on the Record, Progress, or Settings tab.",
                "Tapping it lets you read everything unread as one sheet.",
                "Even if several releases have piled up, you can read them all in one go.",
                "Closing the banner's ✕ or the sheet it opens marks it read — that release's announcement never shows again.",
                "There's no place inside the app to read it back later.",
                "Leaving it open and walking away keeps it unread, and it shows again next time.",
                "On a device you just started using, or one from before this feature existed, past announcements don't appear.",
                "They only start showing from the next new announcement onward.",
            ],
            fig_alt: "The banner at the top",
            fig: Some((786, 202)),
        },
    ],
};

// ── views/backup.rs ─────────────────────────────────────────────────────────

pub struct Backup {
    pub sheet_title: &'static str,
    /// 取り込む前と後の見出し
    pub before: &'static str,
    pub after: &'static str,
    /// **今ある記録が消えないことを先に言う。** ここが一番不安な点
    pub merge_only: &'static str,
    pub apply: &'static str,
    pub cancel: &'static str,
    pub undo: &'static str,
    pub export: &'static str,
    pub copy_text: &'static str,
    pub import: &'static str,
    /// 書き出しの結果
    pub exported_share: &'static str,
    pub export_cancelled: &'static str,
    pub share_failed: &'static str,
    pub copied: &'static str,
    pub copy_failed: &'static str,
    /// 取り込みの結果
    pub file_unreadable: &'static str,
    pub imported: &'static str,
    pub imported_nothing_new: &'static str,
    /// 控えが取れなかったので元に戻せない、の追記。**先頭の改行込みで持つ**
    pub no_undo_available: &'static str,
    pub undo_unreadable: &'static str,
    pub undone: &'static str,
    pub undone_no_redo: &'static str,
    /// 何も増えないが差し替えは起きる / 本当に何も起きない
    pub replaces_records: &'static str,
    pub nothing_new: &'static str,
    /// 控えの日時が読めない
    pub unknown_time: &'static str,
    /// 無名のメニュー（他画面と同じ表記に寄せる）
    pub unnamed_routine: &'static str,
    /// `added_text` の区切り
    pub join: &'static str,
}

const JA_BACKUP: Backup = Backup {
    sheet_title: "エクスポート / インポート",
    before: "現在",
    after: "取り込み後",
    merge_only: "今ある記録は消えません。無い日と無い種目だけを足します",
    apply: "取り込む",
    cancel: "やめる",
    undo: "元に戻す",
    export: "エクスポート",
    copy_text: "文字でコピー",
    import: "インポート",
    exported_share: "エクスポートしました。「ファイルに保存」を選ぶと、機種を替えても残ります",
    export_cancelled: "保存を中止しました（データは変わっていません）",
    share_failed: "共有できませんでした。「文字でコピー」でメモや自分宛メールに貼り付けてください",
    copied: "コピーしました。メモや自分宛メールに貼り付けて保存してください",
    copy_failed: "コピーできませんでした（この端末ではエクスポートする手段がありません）",
    file_unreadable: "ファイルを読めませんでした",
    imported: "取り込みました",
    imported_nothing_new: "取り込みましたが、新しく増えたものはありませんでした",
    no_undo_available: "\n（控えを保存できなかったので、元に戻せません）",
    undo_unreadable: "控えを読み出せませんでした",
    undone: "元に戻しました",
    undone_no_redo: "元に戻しました（戻す前の状態は保管できませんでした）",
    replaces_records: "入れ替わる記録があります",
    nothing_new: "新しく取り込むものはありません",
    unknown_time: "日時不明",
    unnamed_routine: "無名のメニューは元の内容を残しました",
    join: " ・ ",
};

const EN_BACKUP: Backup = Backup {
    sheet_title: "Export / Import",
    before: "Now",
    after: "After import",
    merge_only: "Nothing you already have is deleted. Only missing days and missing exercises are added.",
    apply: "Import",
    cancel: "Cancel",
    undo: "Undo",
    export: "Export",
    copy_text: "Copy as text",
    import: "Import",
    exported_share: "Exported. Choose \"Save to Files\" and it survives changing phones.",
    export_cancelled: "Saving was cancelled. Nothing changed.",
    share_failed: "Could not share. Use \"Copy as text\" and paste it into a note or an email to yourself.",
    copied: "Copied. Paste it into a note or an email to yourself to keep it.",
    copy_failed: "Could not copy — this device offers no way to export.",
    file_unreadable: "The file could not be read.",
    imported: "Imported.",
    imported_nothing_new: "Imported, but there was nothing new to add.",
    no_undo_available: "\n(A backup could not be saved, so this cannot be undone.)",
    undo_unreadable: "The backup could not be read.",
    undone: "Undone.",
    undone_no_redo: "Undone. The state before undoing could not be kept.",
    replaces_records: "Some records will be replaced.",
    nothing_new: "There is nothing new to import.",
    unknown_time: "time unknown",
    unnamed_routine: "The unnamed routine kept its original contents.",
    join: ", ",
};

// ── views/whatsnew.rs ───────────────────────────────────────────────────────

/// バナーとシートの固定文言。**お知らせ本文自体はここに置かない**（[`RELEASES`] へ）。
pub struct Releases {
    /// バナーの CTA。「見る ›」のように短く保つ（本文は [`Lang::whatsnew_banner`] が持つ）
    pub banner_cta: &'static str,
    /// バナーの ✕ の `aria-label`
    pub banner_dismiss: &'static str,
    pub sheet_title: &'static str,
    /// 図が読めなかったときの代替文。`<img on:error>` で `<p>` に差し替える。
    ///
    /// ★ **「圏外では」と断定しない。** `on:error` は 404（版ずれ: 旧 wasm が撤去済みの
    ///   図を参照、Pages 反映の最悪 20 分）でも発火するので、原因を決め打ちしない。
    pub fig_missing: &'static str,
    /// ダークテーマ利用者への断り。図は常にライトテーマの画面（[`EN_MANUAL`] の
    /// `light_note` と同じ役割・同じ理由）。
    pub fig_light: &'static str,
}

const JA_RELEASES: Releases = Releases {
    banner_cta: "見る ›",
    banner_dismiss: "このお知らせを閉じる",
    sheet_title: "新機能のお知らせ",
    fig_missing: "図を読み込めませんでした（圏外では表示されません）",
    fig_light: "図はライトテーマの画面です。ダークテーマで使っていても配置は同じです。",
};

const EN_RELEASES: Releases = Releases {
    banner_cta: "See what's new ›",
    banner_dismiss: "Dismiss this notice",
    sheet_title: "What's new",
    fig_missing: "Couldn't load the figure (it may not show up when you're offline)",
    fig_light: "The figures show the light theme. The layout is the same if you use the dark theme.",
};

/// お知らせの項目に付ける図。**被写体は「今の画面」**（そのときの画面ではない）。
///
/// 被写体を消す・動かす改修をする PR は、同 PR で撮影の setup と `fig` を外し、
/// ファイルを消す（文言は残す）。setup を追従修正して延命しない。
pub struct ReleaseFig {
    /// ASCII スラッグ。ファイル名 `public/whatsnew/{lang}/{id}.webp` になる。全体で一意。
    /// 同じ被写体を別の項目で再び写すときは `<slug>-<release id>`（図は「今の画面」なので
    /// 番号は被写体の一部ではなく、再登場を示すためだけに前置する）。
    pub id: &'static str,
    /// 1 行に収まる名詞句。**ja ≤ 16 字 / en ≤ 33 字**（マニュアルの 20/45 より厳しい。
    /// `.sheet-body` の実効幅と `.wn-fig img` の 12px から算出、2 割以上余らせてある。
    /// 根拠は AT 向けの短い名詞句 + `on:error` の代替表示に切り替わる保険であって、
    /// マニュアルの「WebKit は 1 行に収まらない alt を描かない」制約はここでは無関係
    /// — 失敗時は `<img>` ごと `<p>` に差し替えるので alt が描かれない局面が無い）
    pub alt_ja: &'static str,
    pub alt_en: &'static str,
    /// 実測寸法（device px）。`<img width height>` に出す。クリップが外接矩形で
    /// 内容依存なので言語ごとに持つ（マニュアルの `fig` と同じ理由）
    pub size_ja: (u32, u32),
    pub size_en: (u32, u32),
}

impl ReleaseFig {
    pub const fn alt(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Ja => self.alt_ja,
            Lang::En => self.alt_en,
        }
    }

    pub const fn size(&self, lang: Lang) -> (u32, u32) {
        match lang {
            Lang::Ja => self.size_ja,
            Lang::En => self.size_en,
        }
    }
}

/// お知らせ 1 件（= 1 機能）ぶんの項目。
///
/// ★ 言語ごとにリストを分けず、フィールドの中で分岐する（[`crate::presets::Names`] と
///   同じ形）。リストを 2 本にすると片方への足し忘れがコンパイルを通ってしまう
///   （`ja.len() == en.len()` を人力で揃える必要が無くなる）。
pub struct ReleaseItem {
    pub ja: &'static str,
    pub en: &'static str,
    pub fig: Option<ReleaseFig>,
}

impl ReleaseItem {
    /// 図を持たない項目。既存 id 1〜4（基準制定前）はすべてこれで移す。
    pub const fn plain(ja: &'static str, en: &'static str) -> Self {
        Self { ja, en, fig: None }
    }

    pub const fn text(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Ja => self.ja,
            Lang::En => self.en,
        }
    }
}

/// 1 リリースぶんのお知らせ。
pub struct ReleaseNote {
    /// お知らせ番号。**単調増加。二度と振り直さない**（`storage::release_seen` の基準値）
    pub id: u32,
    /// ISO 8601。表示はこのまま出す
    pub date: &'static str,
    pub items: &'static [ReleaseItem],
}

/// **新しい順。先頭が最新。** `id` は厳密減少（`core::unseen_releases` が prefix 切り出しの
/// 前提にしている）。
///
/// リリースのたびに機能 PR が自分のエントリを先頭に足す。`date` はマージ日、`id` は
/// 直前の最新から 1 つ進める。`&'static [ReleaseNote]` ではなく `&[ReleaseNote]` と書く
/// （clippy::redundant_static_lifetimes。`presets::PRESETS` と同じ書き方）。
///
/// ## 書く基準 — 利用者が新しくできるようになったことだけ
///
/// **判定文**: 以前はどんな操作でもできなかったことができる、または得られなかった
/// 情報が得られる → 書く。同じ結果に別の操作で至るだけ → 書かない。
///
/// - 書く: 設定の追加、新しい入力・記録の種類、新しい表示（それまで無かった情報）、
///   言語追加（図なし）、エクスポート形式の追加
/// - 書かない: 既定値だけの変更、並び替え・アコーディオン化・セレクタ分割
///   （負例: id 1 の 2 段セレクタ化、id 2 のアコーディオン化。文言は触らない）、
///   スクロール位置・アニメーション・フォーカス、不具合修正、性能、内部構造、
///   文言修正、ドキュメント、開発手順、テスト
/// - 1 項目 = 1 機能。本文は 1〜2 文（旧挙動・仕組みの説明は書かない。詳しい説明は
///   マニュアルへ）
/// - 図: 新しい操作・設定が**指で指せる場所**にあるとき付ける（新しい設定行・チップ・
///   グラフ）。画面に現れないものには付けない。図は**今の画面**を写す
/// - `fig.id` は被写体のスラッグ。同じ被写体を別の項目で再び写すときは
///   `<slug>-<release id>`（例 `weight-line-9`）
/// - **既存 id 1〜5 は基準より前のものなので触らない**（文言もフィールド割当も）
pub const RELEASES: &[ReleaseNote] = &[
    ReleaseNote {
        id: 10,
        date: "2026-12-22",
        items: &[ReleaseItem {
            ja: "推移タブの記録の表をページで送れるようになりました。表の下の「表示件数」で 1 ページを 10・20・50 件から選べます。",
            en: "The records table on the Progress tab now has pages. Choose 10, 20 or 50 rows with \"Per page\" below it.",
            fig: Some(ReleaseFig {
                id: "records-pager",
                alt_ja: "表の下のページ送り",
                alt_en: "Pager under the records table",
                size_ja: (762, 314),
                size_en: (762, 314),
            }),
        }],
    },
    ReleaseNote {
        id: 9,
        date: "2026-12-07",
        items: &[ReleaseItem {
            ja: "休憩タイマーを、種目カードの見出しに加えて「画面の下」（タブバーの上の細い帯）にも出せるようになりました。設定タブ → 休憩タイマー で選べます。",
            en: "The rest timer can now also show at the bottom of the screen, as a thin strip just above the tab bar, besides the card heading. Choose it under Settings › Rest timer.",
            fig: Some(ReleaseFig {
                id: "rest-bottom",
                alt_ja: "タブバー上の休憩タイマー",
                alt_en: "Rest timer above the tab bar",
                size_ja: (786, 192),
                size_en: (786, 192),
            }),
        }],
    },
    ReleaseNote {
        id: 8,
        date: "2026-12-01",
        items: &[
            ReleaseItem {
                ja: "最後にセットを打った種目のカード見出しに「休憩 m:ss」が出るようになりました。種目のインターバルに達すると ✓ が付きます。",
                en: "The card for the exercise you last logged a set on now shows \"Rest m:ss\" in its heading, with a ✓ once that exercise's interval is reached.",
                fig: Some(ReleaseFig {
                    id: "rest-timer",
                    alt_ja: "見出しの休憩タイマー",
                    alt_en: "Rest timer in a card heading",
                    size_ja: (710, 64),
                    size_en: (710, 64),
                }),
            },
            ReleaseItem {
                ja: "数字の欄をタップすると − / ＋ が出て、決めた幅で増減できるようになりました。幅と位置（左端・欄の上・右端・キーボードの上）は設定タブ → ± ボタン で変えられます。",
                en: "Tapping a number field now shows − / + buttons that change it by steps you choose. Set the steps and their position (left edge, above the field, right edge or above the keys) under Settings › ± buttons.",
                fig: Some(ReleaseFig {
                    id: "stepper",
                    alt_ja: "欄の上に出る − / ＋",
                    alt_en: "− / + above a field",
                    size_ja: (710, 226),
                    size_en: (710, 226),
                }),
            },
        ],
    },
    ReleaseNote {
        id: 7,
        date: "2026-10-27",
        items: &[ReleaseItem {
            ja: "有酸素を記録できるようにしました。種目を追加 → 有酸素 から機種を選ぶと、時間・速度・傾斜などを 1 行で打てます。途中で変えたら「+ 区間」で行を足せます。",
            en: "Cardio can now be recorded. Add an exercise from the Cardio group and pick a machine, then fill in time, speed, incline and so on in one row. Changed something partway through? \"+ Interval\" adds another row.",
            fig: Some(ReleaseFig {
                id: "cardio-card",
                alt_ja: "有酸素のカード",
                alt_en: "A cardio card",
                size_ja: (762, 676),
                size_en: (762, 676),
            }),
        }],
    },
    ReleaseNote {
        id: 6,
        date: "2026-09-22",
        items: &[ReleaseItem::plain(
            "記録タブで、その日に打ったセットに時刻が自動で残るようになりました。日付の横にその日の開始–終了が薄く出て、「＋ メモ」を開くとセットごとの時刻が見えます。「前回をコピー」して触らなかったセットには付きません。",
            "Sets you type in the Record tab now keep the time you logged them. The day's start–end shows next to the date in dim text, and opening \"+ Note\" shows each set's time. Sets copied from last time and left untouched get no time.",
        )],
    },
    ReleaseNote {
        id: 5,
        date: "2026-09-21",
        items: &[ReleaseItem {
            ja: "推移タブの体重の線を、3M・6M・1Y のそれぞれで日ごとに描くか週平均にするか選べるようにしました（設定タブ → 体重の線）。これまでは点が多いと自動で週平均になっていましたが、3M・6M は既定で日ごと、1Y は計量の回数に関係なく既定で週平均です。",
            en: "The Progress tab's body-weight line can now be drawn daily or as a weekly average, chosen separately for 3M, 6M and 1Y (Settings › Weight line). It used to switch to a weekly average on its own once a period held many weigh-ins; 3M and 6M now default to daily, and 1Y defaults to weekly however often you weigh in.",
            fig: Some(ReleaseFig {
                id: "weight-line",
                alt_ja: "体重の線の設定",
                alt_en: "The weight-line setting",
                size_ja: (746, 424),
                size_en: (746, 424),
            }),
        }],
    },
    ReleaseNote {
        id: 4,
        date: "2026-09-11",
        items: &[
            ReleaseItem::plain(
                "種目ごとにラベルを作れるようにしました。記録タブでラベルを選ぶと、そのラベルの前回だけが出て、「前回をコピー」もそのラベルの前回から入ります。",
                "Exercises can now have labels. Pick one on the Record tab and you see only that label's last session, and \"Copy last time\" takes its sets from there too.",
            ),
            ReleaseItem::plain(
                "ドロップセットを記録できるようにしました。セット行の回数欄の右にあるアイコンから段を足せます。推移タブは既定で段を含めません。",
                "Drop sets can now be recorded. Add a stage from the icon to the right of a set row's reps field. The Progress tab leaves them out by default.",
            ),
            ReleaseItem::plain(
                "設定タブに「活用方法」を足しました。気づきにくい操作を図つきでまとめてあります。",
                "Added \"Making the most of it\" to the Settings tab — a rundown of the parts that are easy to miss, with screenshots.",
            ),
        ],
    },
    ReleaseNote {
        id: 3,
        date: "2026-09-10",
        items: &[
            ReleaseItem::plain(
                "ラベルごとに色を選べるようにしました。設定タブ → 種目 のラベルの行に色見本が出ます。新しいラベルには互いに重ならない色が自動で付きます。",
                "Labels can have a colour. A swatch now sits on each label row under Settings › Exercises, and new labels get colours that never repeat each other.",
            ),
            ReleaseItem::plain(
                "推移タブでラベルを絞り込めるようにしました。種目を選ぶとラベルのチップが並び、押すとグラフの点も記録の表もそのラベルだけになります。「すべて」ではラベルの付いた日がその色の点で出ます。",
                "The Progress tab can be filtered by label. Pick an exercise and its labels appear as chips; tapping one narrows both the graph and the records table to that label. Under \"All labels\", labelled days are drawn in their label's colour.",
            ),
        ],
    },
    ReleaseNote {
        id: 2,
        date: "2026-09-09",
        items: &[
            ReleaseItem::plain(
                "記録タブの「種目を追加」を部位ごとのアコーディオンにしました。部位を開くとその種目だけが並び、同時に開くのは 1 つです。",
                "The Record tab's \"Add exercise\" sheet is now a muscle-group accordion. Opening a group shows only its exercises, and only one opens at a time.",
            ),
            ReleaseItem::plain(
                "新機能をまとめて知らせるこのバナーを追加しました。閉じると次のお知らせまで出ません。",
                "Added this banner to announce new features together. Once you close it, it stays away until the next release.",
            ),
        ],
    },
    ReleaseNote {
        id: 1,
        date: "2026-08-25",
        items: &[ReleaseItem::plain(
            "推移タブの対象を「部位」と「種目」の 2 段セレクタにしました。部位を選ぶと種目の候補がその部位だけに絞られます。",
            "The Progress tab's target is now two selects, muscle group and exercise. Picking a group narrows the exercise list to it.",
        )],
    },
];

// ── 引数が要る文言 ──────────────────────────────────────────────────────────
//
// ★ `format!` はフォーマット文字列がリテラルでなければならず、表から引いた
//   `&'static str` は渡せない。ここだけメソッドにして両言語を `match` の 2 腕に書く
//   （腕を落とせばコンパイルが通らないので、表の struct リテラルと同じ強度になる）。

impl Lang {
    /// 未来の版が書いたデータを踏み越えて旧世代から復元した。
    pub fn boot_restored_over_newer(self, version: u32) -> String {
        match self {
            Lang::Ja => format!(
                "新しい版（形式 {version}）で作られた記録は開けないので、そのまま保管しています。以前のバックアップから復元しました"
            ),
            Lang::En => format!(
                "Records created by a newer version (format {version}) cannot be opened, so they have been set aside. An earlier backup was loaded instead."
            ),
        }
    }

    /// 未来の版が書いたデータしか無かった。**新しい版に戻せば読めることを伝える。**
    pub fn boot_found_newer(self, version: u32) -> String {
        match self {
            Lang::Ja => format!(
                "新しい版（形式 {version}）で作られた記録が見つかりました。このままでは開けないので、そのまま保管しています（新しい版に戻すと読めます）"
            ),
            Lang::En => format!(
                "Records created by a newer version (format {version}) were found. They cannot be opened here, so they have been set aside — go back to the newer version to read them."
            ),
        }
    }

    /// 新しい版で作られた記録を取り込もうとした。
    pub fn err_unsupported(self, version: u32) -> String {
        match self {
            Lang::Ja => {
                format!("新しい版（形式 {version}）で作られた記録です。アプリを更新してください")
            }
            Lang::En => format!(
                "This log was created by a newer version (format {version}). Please update the app."
            ),
        }
    }

    /// 取り込み前後のサマリ。「種目 28 ・ 記録 12 日 ・ 90 セット ・ 2026-08-01 〜 2026-08-19」
    ///
    /// ★ 助詞と中黒で繋いでいた組み立てをここに畳んである（`chart_summary` と同じ理由）。
    pub fn db_summary(
        self,
        exercises: usize,
        days: usize,
        sets: usize,
        range: Option<(&str, &str)>,
    ) -> String {
        let sep = self.strings().backup.join;
        let span = match range {
            Some((a, b)) if a == b => format!("{sep}{a}"),
            Some((a, b)) => match self {
                Lang::Ja => format!("{sep}{a} 〜 {b}"),
                Lang::En => format!("{sep}{a} – {b}"),
            },
            None => String::new(),
        };
        match self {
            Lang::Ja => format!("種目 {exercises} ・ 記録 {days} 日 ・ {sets} セット{span}"),
            Lang::En => format!(
                "{exercises} {} {sep}{days} {} logged{sep}{sets} {}{span}",
                plural(exercises, "exercise", "exercises"),
                plural(days, "day", "days"),
                plural(sets, "set", "sets"),
            ),
        }
    }

    /// マージで起きた食い違い 1 件の説明。
    pub fn conflict_renamed(self, incoming: &str, kept: &str) -> String {
        match self {
            Lang::Ja => format!("「{incoming}」は「{kept}」として扱いました"),
            Lang::En => format!("\"{incoming}\" was treated as \"{kept}\""),
        }
    }

    pub fn conflict_name_matched(self, name: &str) -> String {
        match self {
            Lang::Ja => format!("「{name}」は同じ種目とみなしました"),
            Lang::En => format!("\"{name}\" was taken to be the same exercise"),
        }
    }

    pub fn conflict_sets_diverged(self, date: &str, name: &str) -> String {
        match self {
            Lang::Ja => format!("{date} の「{name}」は取り込んだ側のセットを採りました"),
            Lang::En => format!("For \"{name}\" on {date}, the imported sets were used"),
        }
    }

    pub fn conflict_body_weight(self, date: &str) -> String {
        match self {
            Lang::Ja => format!("{date} の体重は元の値を残しました"),
            Lang::En => format!("The body weight on {date} kept its original value"),
        }
    }

    pub fn conflict_routine_diverged(self, name: &str) -> String {
        match self {
            Lang::Ja => format!("メニュー「{name}」は元の内容を残しました"),
            Lang::En => format!("The routine \"{name}\" kept its original contents"),
        }
    }

    /// ラベルで絞っているときの履歴ブロックの `aria-label`。
    ///
    /// ★ `Day::past_records` と別に持つのは、`format!` がリテラルな書式文字列しか
    /// 取れないので `&'static str` では組み立てられないため。
    pub fn past_records_of(self, label: &str) -> String {
        match self {
            Lang::Ja => format!("{label} の前回までの記録"),
            Lang::En => format!("Past {label} sessions"),
        }
    }

    /// ラベルの ✕ ボタンの `aria-label`。
    ///
    /// ★ 名前を `delete_label` にする（`remove_label` にすると
    /// `core::remove_label` と読み分けられない）。
    pub fn delete_label(self, name: &str) -> String {
        match self {
            Lang::Ja => format!("{name} を削除"),
            Lang::En => format!("Delete {name}"),
        }
    }

    /// ラベルの色ピッカーの `aria-label`。
    ///
    /// ★ **空名なら `settings.field_color`（「色」/ "Colour"）へ落とす。** `＋` で
    /// 足した直後の行は名前がまだ無く、そのまま埋め込むと「 の色」/"Colour of "
    /// という尻切れの読み上げになる。部位編集の色ピッカーと同じ語に落ちるだけなので
    /// 意味も失われない。
    pub fn color_of(self, name: &str) -> String {
        if name.trim().is_empty() {
            return self.strings().settings.field_color.to_string();
        }
        match self {
            Lang::Ja => format!("{name} の色"),
            Lang::En => format!("Colour of {name}"),
        }
    }

    /// 増えるものの名詞句の部品。**語尾を付けない** — 確認では「を追加します」、
    /// 実行後は「を追加」と付け替えるので、ここで文にすると両方に使えない。
    pub fn added_days(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 日分"),
            Lang::En => format!("{n} {}", plural(n, "day", "days")),
        }
    }

    pub fn added_logs(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件の記録"),
            Lang::En => format!("{n} {}", plural(n, "record", "records")),
        }
    }

    pub fn added_notes(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件のメモ"),
            Lang::En => format!("{n} {}", plural(n, "note", "notes")),
        }
    }

    /// 取り込みで新しく段が入ったセットの数。
    pub fn added_drops(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件のドロップ"),
            Lang::En => format!("{n} {}", plural(n, "drop set", "drop sets")),
        }
    }

    /// 休憩タイマーの読み上げ（`aria-label`）。`ready` なら目標到達を足す。
    pub fn rest_since(self, secs: u32, ready: bool) -> String {
        let (m, s) = (secs / 60, secs % 60);
        match self {
            Lang::Ja => format!(
                "前のセットから{m}分{s}秒{}",
                if ready {
                    "（インターバル経過）"
                } else {
                    ""
                }
            ),
            Lang::En => format!(
                "{m} min {s} s since last set{}",
                if ready { " (interval reached)" } else { "" }
            ),
        }
    }

    pub fn added_times(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件の時刻"),
            Lang::En => format!("{n} {}", plural(n, "set time", "set times")),
        }
    }

    pub fn added_groups(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 部位"),
            Lang::En => format!("{n} muscle {}", plural(n, "group", "groups")),
        }
    }

    pub fn added_routines(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件のメニュー"),
            Lang::En => format!("{n} {}", plural(n, "routine", "routines")),
        }
    }

    /// ラベルの定義の追加とログへの付与を**合算した** 1 本のカウンタ
    /// （`added_notes` が既に異種混合の先例）。
    pub fn added_labels(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件のラベル"),
            Lang::En => format!("{n} {}", plural(n, "label", "labels")),
        }
    }

    /// 上限に達していて取り込めなかったラベル定義の警告。
    ///
    /// ★ **`Conflict` としては出さない。** あちらは「記録の食い違い」の型で、
    /// 確認画面が `conflicts.is_empty()` で「入れ替わる記録があります」に分岐するので、
    /// 記録が 1 件も入れ替わらないこの事象を積むと確認画面が嘘をつく。
    ///
    /// ★ **責めずに「何が起きたか」と「何をすれば直るか」を書く**
    /// （`Day::weight_missing` の「回数を入れると保存されます」と同じ作法）。
    /// 落ちた定義を指す記録は消えていない — 「指定なし」で見られる。
    pub fn dropped_labels(self, n: usize) -> String {
        match self {
            Lang::Ja => format!(
                "{n} 件のラベルは、その種目のラベルが上限に達していたため取り込みませんでした。記録は消えていないので「指定なし」で見られます。使わないラベルを設定タブで消してから取り込み直すと入ります"
            ),
            Lang::En => format!(
                "{n} label {} {} not imported — that exercise is already at its label limit. No records were lost; they are still visible under Any. Delete a label you no longer use under Settings, then import again.",
                plural(n, "definition", "definitions"),
                plural(n, "was", "were"),
            ),
        }
    }

    /// 確認画面の 1 行目（増えるものがあるとき）。
    pub fn will_add(self, added: &str) -> String {
        match self {
            Lang::Ja => format!("{added} を追加します"),
            Lang::En => format!("Will add {added}."),
        }
    }

    /// 実行後の報告（増えたものがあるとき）。
    pub fn imported_with(self, added: &str) -> String {
        match self {
            Lang::Ja => format!("取り込みました（{added} を追加）"),
            Lang::En => format!("Imported. Added {added}."),
        }
    }

    /// 書き出し先の名前。
    pub fn exported_to(self, name: &str) -> String {
        match self {
            Lang::Ja => format!("{name} にエクスポートしました"),
            Lang::En => format!("Exported to {name}."),
        }
    }

    /// 「元に戻す」の武装。**押すと何が消えるかを書く。**
    pub fn undo_arm(self, when: &str) -> String {
        match self {
            Lang::Ja => format!(
                "{when} の状態に戻します。それ以降に付けた記録は消えます。もう一度押すと実行します"
            ),
            Lang::En => format!(
                "This restores the state from {when}. Anything recorded after that is deleted. Press again to go ahead."
            ),
        }
    }

    /// アーカイブ済み種目があるため記録タブに出ない、の説明。
    pub fn archived_only(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("アーカイブ済みの {n} 種目は記録タブに出ません"),
            Lang::En => format!(
                "{n} archived {} do not appear on the Record tab",
                plural(n, "exercise", "exercises")
            ),
        }
    }

    /// ± ボタンの `aria-label`。`n` は幅の絶対値（"2.5" / "1"）、`up` は増やす側か。
    pub fn step_aria(self, n: &str, up: bool, weight: bool) -> String {
        match (self, weight, up) {
            (Lang::Ja, true, true) => format!("重量を{n}kg増やす"),
            (Lang::Ja, true, false) => format!("重量を{n}kg減らす"),
            (Lang::Ja, false, true) => format!("回数を{n}増やす"),
            (Lang::Ja, false, false) => format!("回数を{n}減らす"),
            (Lang::En, true, true) => format!("Add {n} kg"),
            (Lang::En, true, false) => format!("Subtract {n} kg"),
            (Lang::En, false, true) => format!("Add {n} to reps"),
            (Lang::En, false, false) => format!("Subtract {n} from reps"),
        }
    }

    /// 種目の編集シートの「± の幅」欄の注記。空欄のときに使われる全体の幅を括弧で見せる。
    pub fn exercise_steps_note(self, global: &str) -> String {
        match self {
            Lang::Ja => format!("空欄なら全体の幅（{global}）を使います"),
            Lang::En => format!("Blank uses the overall steps ({global})."),
        }
    }

    /// 部位の編集ボタンの `aria-label`。
    pub fn edit_group_label(self, name: &str) -> String {
        match self {
            Lang::Ja => format!("{name} の名前と色を編集"),
            Lang::En => format!("Edit the name and colour of {name}"),
        }
    }

    /// アーカイブ済みの件数。「{n} 件」/ "{n}"。
    pub fn n_items(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件"),
            Lang::En => format!("{n}"),
        }
    }

    /// 部位を消せない理由。`archived` はそのうちアーカイブ済みの数。
    pub fn cannot_delete_group(self, total: usize, archived_only: bool) -> String {
        match (self, archived_only) {
            (Lang::Ja, true) => format!("アーカイブ済み種目が {total} 件あるため削除できません"),
            (Lang::Ja, false) => format!("種目が {total} 件あるため削除できません"),
            (Lang::En, true) => format!(
                "Cannot delete — it still has {total} archived {}",
                plural(total, "exercise", "exercises")
            ),
            (Lang::En, false) => format!(
                "Cannot delete — it still has {total} {}",
                plural(total, "exercise", "exercises")
            ),
        }
    }

    /// うち何件がアーカイブ済みか。
    pub fn of_which_archived(self, archived: usize) -> String {
        match self {
            Lang::Ja => format!("うち {archived} 件はアーカイブ済みです"),
            Lang::En => format!("{archived} of them are archived"),
        }
    }

    /// 種目の追加先。
    pub fn adding_to_group(self, group_name: &str) -> String {
        match self {
            Lang::Ja => format!("{group_name} に追加します"),
            Lang::En => format!("Adding to {group_name}"),
        }
    }

    /// メニューのコピー候補で、収まらなかった部位名を畳む語。「 他」/ " +more"。
    pub fn and_more(self) -> String {
        match self {
            Lang::Ja => " 他".to_string(),
            Lang::En => " +more".to_string(),
        }
    }

    /// 同上、種目名を畳むとき。「 他{n}種目」/ " +{n} more"。
    pub fn and_n_more_exercises(self, n: usize) -> String {
        match self {
            Lang::Ja => format!(" 他{n}種目"),
            Lang::En => format!(" +{n} more"),
        }
    }

    /// 選択日を編集していることの断り。
    pub fn editing_day(self, date: &str) -> String {
        match self {
            Lang::Ja => format!("{date} を編集中"),
            Lang::En => format!("Editing {date}"),
        }
    }

    /// セットメモ欄の `aria-label`。「{n} セット目のメモ」。
    pub fn set_note_label(self, index: usize) -> String {
        match self {
            Lang::Ja => format!("{index} セット目のメモ"),
            Lang::En => format!("Note for set {index}"),
        }
    }

    /// メニュー編集で「選択中」から 1 件外すボタンの `aria-label`。
    pub fn remove_from_routine(self, name: &str) -> String {
        match self {
            Lang::Ja => format!("{name} を外す"),
            Lang::En => format!("Remove {name}"),
        }
    }

    /// 「{n} 種目」/ "{n} exercises"。メニューの行に出す件数。
    pub fn n_exercises(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 種目"),
            Lang::En => format!("{n} {}", plural(n, "exercise", "exercises")),
        }
    }

    /// 種目カードに出す過去の記録の件数。「3 回分」/ "3 sessions"。
    ///
    /// ★ **「日」ではなく「回」。** 出すのは直近 N 日ではなく**その種目をやった直近 N 回**で、
    ///   3 回分が 3 週間にまたがることがある。
    /// ★ 設定行の右端とセグメントのラベルで**同じこれを使う**（`endonym()` と同じ作法）。
    ///   素の数字だと「種目 28」「メニュー 0」と同じ件数に見えて意味が読めない
    pub fn n_past_sessions(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 回分"),
            Lang::En => format!("{n} {}", plural(n, "session", "sessions")),
        }
    }

    /// 設定行の右端に出す、体重の線が週平均になっている期間のまとめ。
    /// 週平均の期間を 3M → 6M → 1Y の順に集める。無ければ「日ごと」/"Daily"、
    /// あれば「週平均 6M・1Y」（`・` 区切り）/ "Weekly 6M, 1Y"（`, ` 区切り）。
    pub fn weight_line_summary(self, w: crate::core::WeightLines) -> String {
        use crate::core::WeightLine;
        let periods: Vec<&str> = [("3M", w.m3), ("6M", w.m6), ("1Y", w.y1)]
            .into_iter()
            .filter(|(_, l)| *l == WeightLine::Weekly)
            .map(|(label, _)| label)
            .collect();
        if periods.is_empty() {
            match self {
                Lang::Ja => "日ごと".to_string(),
                Lang::En => "Daily".to_string(),
            }
        } else {
            match self {
                Lang::Ja => format!("週平均 {}", periods.join("・")),
                Lang::En => format!("Weekly {}", periods.join(", ")),
            }
        }
    }

    /// 体重の線の設定サブページ、期間ごとの `.segmented` の `aria-label`。
    /// 「3M の体重の線」/ "Weight line for 3M"
    pub fn weight_line_for(self, period: &str) -> String {
        match self {
            Lang::Ja => format!("{period} の体重の線"),
            Lang::En => format!("Weight line for {period}"),
        }
    }

    /// グラフの `aria-label`。**1 本のメソッドに畳んである。**
    ///
    /// ★ 日本語版は「{期間}の推移。最大 {n} {単位}。体重 {min}〜{max} kg。体重の線は週平均」と
    ///   助詞で部品を繋いでいた。助詞の連結は英語に移せない（語順も接続詞も違う）ので、
    ///   組み立てごと言語ごとに書く。日本語の腕は元の文を 1 文字も変えずに再現してある。
    ///
    /// - `span`: `(始まりの日, 終わりの日)`。点が無ければ `None`
    /// - `metric`: `(最大値, 単位)`。体重だけのグラフなら `None`
    /// - `weight`: `(最小, 最大)` kg。体重の線が出ていなければ `None`
    /// - `smoothed`: 体重の線が週平均に落ちているか
    pub fn chart_summary(
        self,
        span: Option<(&str, &str)>,
        metric: Option<(&str, &str)>,
        weight: Option<(&str, &str)>,
        smoothed: bool,
    ) -> String {
        let mut out = String::new();
        match self {
            Lang::Ja => {
                if let Some((from, to)) = span {
                    out.push_str(&format!("{from} から {to} まで"));
                }
                match metric {
                    Some((max, unit)) => out.push_str(&format!("の推移。最大 {max} {unit}")),
                    None => out.push_str("の体重の推移"),
                }
                if let Some((min, max)) = weight {
                    out.push_str(&format!("。体重 {min}〜{max} kg"));
                }
                if smoothed {
                    out.push_str("。体重の線は週平均");
                }
            }
            Lang::En => {
                if let Some((from, to)) = span {
                    out.push_str(&format!("{from} to {to}. "));
                }
                match metric {
                    // ★ ボリュームは単位を持たないので、空文字を挟んで
                    //   "Peak 1,080 ." にしない
                    Some((max, "")) => out.push_str(&format!("Peak {max}.")),
                    Some((max, unit)) => out.push_str(&format!("Peak {max} {unit}.")),
                    None => out.push_str("Body weight over time."),
                }
                if let Some((min, max)) = weight {
                    out.push_str(&format!(" Body weight {min}–{max} kg."));
                }
                if smoothed {
                    out.push_str(" The body-weight line is a weekly average.");
                }
            }
        }
        out
    }

    /// 記録テーブルの省略行。「他 {n} 件は表示していません」。
    /// 記録テーブルの範囲表示。`from..=to` を出し、`total` 件中であることを添える。
    /// 例: ja `1 – 10 / 全 37 件` / en `1 – 10 of 37`。
    pub fn records_range(self, from: usize, to: usize, total: usize) -> String {
        match self {
            Lang::Ja => format!("{from} – {to} / 全 {total} 件"),
            Lang::En => format!("{from} – {to} of {total}"),
        }
    }

    /// 「{n}日前」/ "{n} days ago"。
    ///
    /// ★ 英語の単複はここでは出ない — 呼び側の `humanize_days` が 0 と 1 を
    ///   `today` / `yesterday` で先に返すので、ここへ来る `n` は必ず 2 以上。
    ///   それでも `plural` を通しておく（後から 1 を渡す人が罠を踏まない）。
    pub fn days_ago(self, n: i64) -> String {
        match self {
            Lang::Ja => format!("{n}日前"),
            Lang::En => format!(
                "{n} {} ago",
                plural(n.unsigned_abs() as usize, "day", "days")
            ),
        }
    }

    /// 「{n}分」/ "{n} min"。同じ暦日の時刻粒度。
    pub fn minutes_ago(self, n: i64) -> String {
        match self {
            Lang::Ja => format!("{n}分"),
            Lang::En => format!("{n} min"),
        }
    }

    /// 「{n}時間」/ "{n} hr"。
    pub fn hours_ago(self, n: i64) -> String {
        match self {
            Lang::Ja => format!("{n}時間"),
            Lang::En => format!("{n} hr"),
        }
    }

    /// カレンダー月フッタの「実施」の値。「{n} 日」/ "{n} days"。
    pub fn n_days(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 日"),
            Lang::En => format!("{n} {}", plural(n, "day", "days")),
        }
    }

    /// カレンダーの見出し。"2026年8月" / "August 2026"。
    pub fn month_heading(self, year: i32, month0: usize) -> String {
        let m = self.strings().cal.months_long[month0];
        match self {
            Lang::Ja => format!("{year}年{m}"),
            Lang::En => format!("{m} {year}"),
        }
    }

    /// 旧世代キーのほうに新しい記録が残っている。**消えていないことだけを伝える。**
    pub fn boot_newer_legacy(self, date: &str) -> String {
        match self {
            Lang::Ja => format!(
                "以前のバージョンで付けた記録が {date} まで残っています（今の表示には含まれていません）"
            ),
            Lang::En => format!(
                "Records made in an earlier version go up to {date}. They are kept, but are not included in what you see now."
            ),
        }
    }

    /// 一番上のバナーの本文。`n` は未読リリースの**項目の総数**（リリース数ではない）。
    ///
    /// ★ 件数を含む文言は表に置けない（`format!` はフォーマット文字列がリテラルを
    ///   要求するので、表から引いた `&'static str` は渡せない）。ここに置いて
    ///   `match` の腕を 1 つでも落とせばコンパイルが通らないようにする。
    pub fn whatsnew_banner(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("新しい機能が {n} 件あります"),
            Lang::En => format!("{n} new {} to see", plural(n, "feature", "features")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_tags_resolve_to_japanese_only_for_the_ja_primary_subtag() {
        assert_eq!(from_bcp47("ja"), Lang::Ja);
        assert_eq!(from_bcp47("ja-JP"), Lang::Ja);
        assert_eq!(from_bcp47("ja_JP"), Lang::Ja);
        assert_eq!(from_bcp47("JA-jp"), Lang::Ja);

        assert_eq!(from_bcp47("en"), Lang::En);
        assert_eq!(from_bcp47("en-US"), Lang::En);
        assert_eq!(from_bcp47("fr"), Lang::En);
        assert_eq!(from_bcp47(""), Lang::En);
    }

    /// ★ `starts_with("ja")` で書くと通ってしまう綴り。回帰で落とすために単独で持つ。
    #[test]
    fn a_language_whose_tag_merely_starts_with_ja_is_not_japanese() {
        assert_eq!(from_bcp47("jam"), Lang::En); // ジャマイカ・クレオール
        assert_eq!(from_bcp47("jav"), Lang::En); // ジャワ語
        assert_eq!(from_bcp47("jbo"), Lang::En); // ロジバン
    }

    #[test]
    fn an_unknown_saved_value_falls_back_to_unset_rather_than_a_language() {
        assert_eq!(parse_saved("ja"), Some(Lang::Ja));
        assert_eq!(parse_saved("en"), Some(Lang::En));

        // 手で編集された / 将来の言語が書いた値。英語で固定せず「未設定」に落ちる
        assert_eq!(parse_saved("fr"), None);
        assert_eq!(parse_saved("ja-JP"), None);
        assert_eq!(parse_saved(""), None);
    }

    /// 保存 → 復元の往復。`tag()` が書いた値は `parse_saved` が必ず読める。
    #[test]
    fn every_language_round_trips_through_its_tag() {
        for (lang, _) in Lang::CHOICES {
            assert_eq!(parse_saved(lang.tag()), Some(lang));
        }
    }

    #[test]
    fn choices_cover_every_language_and_label_each_in_its_own_script() {
        assert_eq!(Lang::CHOICES.len(), 2);
        for (lang, label) in Lang::CHOICES {
            assert_eq!(label, lang.endonym());
        }
        // `endonym()` 同士の比較だけだと綴りを誰も見ていないので、リテラルで固定する
        assert_eq!(Lang::Ja.endonym(), "日本語");
        assert_eq!(Lang::En.endonym(), "English");
    }

    #[test]
    fn plural_switches_only_at_one() {
        assert_eq!(plural(0, "day", "days"), "days");
        assert_eq!(plural(1, "day", "days"), "day");
        assert_eq!(plural(2, "day", "days"), "days");
    }

    /// 2 つの select は横に並ぶ。先頭の文言が同じ語だと、どちらを
    /// 触っているのか分からなくなる。ラベルも同様。
    /// 先頭は 3 つ（部位・種目・種目の合計）が互いに別語であることを見る。
    #[test]
    fn the_two_progress_selectors_read_apart_in_every_language() {
        for (lang, _) in Lang::CHOICES {
            let p = &lang.strings().progress;
            let heads = [p.group_placeholder, p.exercise_placeholder, p.group_total];
            let uniq: std::collections::HashSet<&str> = heads.into_iter().collect();
            assert_eq!(
                uniq.len(),
                heads.len(),
                "{lang:?} の先頭文言が同語: {heads:?}"
            );
            assert_ne!(p.pick_group, p.pick_exercise, "{lang:?} のラベルが同語");
        }
    }

    /// 対象セレクタには見えるラベルが無く、`aria-label` だけが読み上げの頼り。
    /// 体重ビューの案内 1 行も空だと何が出ているのか分からないので同じ検査に入れる。
    #[test]
    fn the_progress_selector_labels_are_never_empty() {
        for (lang, _) in Lang::CHOICES {
            let p = &lang.strings().progress;
            for s in [
                p.pick_group,
                p.pick_exercise,
                p.group_placeholder,
                p.exercise_placeholder,
                p.group_total,
                p.weight_only_note,
            ] {
                assert!(!s.is_empty(), "{lang:?} に空の文言がある");
            }
        }
    }

    /// 先頭のチップは `LabelFilter::Any`（絞らない）で、利用者が定義した
    /// どのラベルとも別の状態。名詞句が「ラベル」自体と同語だと、押したときに
    /// 何が起きるのか読めない。
    #[test]
    fn the_any_label_chip_reads_apart_from_the_label_row_itself() {
        for (lang, _) in Lang::CHOICES {
            let d = &lang.strings().day;
            assert_ne!(d.label_any, d.labels, "{lang:?} のチップと行が同語");
            assert!(!d.label_any.is_empty(), "{lang:?} に空の文言がある");
            assert!(!d.labels.is_empty(), "{lang:?} に空の文言がある");
        }
    }

    /// ラベル名を埋め込む文言は `&'static str` では作れないので `impl Lang` 側に
    /// ある。**名前が本文に必ず出ること**を見る（消えると「何を削除するのか」が
    /// 読めないボタンになる）。削除の確認は「作り直しても戻らない」まで言う。
    #[test]
    fn the_label_texts_carry_the_name_and_warn_that_deleting_is_final() {
        for (lang, _) in Lang::CHOICES {
            assert!(lang.past_records_of("Power").contains("Power"), "{lang:?}");
            assert!(lang.delete_label("Power").contains("Power"), "{lang:?}");
            assert!(lang.added_labels(2).contains('2'), "{lang:?}");
            assert!(lang.color_of("Power").contains("Power"), "{lang:?}");
            // ★ 空名は「 の色」/"Colour of " と尻切れにせず、部位の色と同じ語へ落とす
            assert_eq!(
                lang.color_of("  "),
                lang.strings().settings.field_color,
                "{lang:?}: 名前の無い行の色ピッカーが尻切れの読み上げになる"
            );

            let confirm = lang.strings().settings.delete_label_confirm;
            assert!(!confirm.is_empty(), "{lang:?} に空の文言がある");
            // 同じ名前で作り直しても ID が変わるので過去の記録は戻らない
            let again = match lang {
                Lang::Ja => "同じ名前",
                Lang::En => "same name",
            };
            assert!(confirm.contains(again), "{lang:?}: {confirm}");
        }
    }

    #[test]
    fn weight_line_summary_lists_weekly_periods_in_order() {
        use crate::core::{WeightLine, WeightLines};
        assert_eq!(
            Lang::Ja.weight_line_summary(WeightLines::default()),
            "週平均 1Y"
        );
        assert_eq!(
            Lang::En.weight_line_summary(WeightLines::default()),
            "Weekly 1Y"
        );

        let all_daily = WeightLines {
            m3: WeightLine::Daily,
            m6: WeightLine::Daily,
            y1: WeightLine::Daily,
        };
        assert_eq!(Lang::Ja.weight_line_summary(all_daily), "日ごと");
        assert_eq!(Lang::En.weight_line_summary(all_daily), "Daily");

        let m3_and_y1 = WeightLines {
            m3: WeightLine::Weekly,
            m6: WeightLine::Daily,
            y1: WeightLine::Weekly,
        };
        assert_eq!(Lang::Ja.weight_line_summary(m3_and_y1), "週平均 3M・1Y");
        assert_eq!(Lang::En.weight_line_summary(m3_and_y1), "Weekly 3M, 1Y");
    }

    /// ★ **推移タブのラベルのチップは、隣の 2 つのセレクタとも期間とも別語。**
    /// `.selectors` の中に「部位を選ぶ」「種目を選ぶ」「全種目の合計」「全期間」「すべて」が
    /// 同時に並ぶので、どれか 2 つが同語だとどれの「すべて」か取り違える
    /// （`group_placeholder` の ★ と同じ理由を、面が 1 つ増えたぶんまで広げたもの）。
    #[test]
    fn the_progress_label_chip_reads_apart_from_the_selectors_and_the_period() {
        for (lang, _) in Lang::CHOICES {
            let p = &lang.strings().progress;
            let words = [
                p.all_labels,
                p.group_placeholder,
                p.exercise_placeholder,
                p.group_total,
                p.period_all,
                p.pick_label,
                p.empty_period_label,
            ];
            for w in words {
                assert!(!w.is_empty(), "{lang:?} に空の文言がある");
            }
            let uniq: std::collections::HashSet<&str> = words.into_iter().collect();
            assert_eq!(uniq.len(), words.len(), "{lang:?}: {words:?} に同語がある");
            // 絞って 0 件の文言は、種目の 0 件とも別（「すべて」に戻せることが読めない）
            assert_ne!(p.empty_period_label, p.empty_period_exercise, "{lang:?}");
            assert_ne!(p.empty_period_label, p.empty_period, "{lang:?}");
        }
    }

    // ── お知らせ（新機能バナー） ────────────────────────────────────────────

    /// 各リリースの `items` が非空、各項目の `ja` / `en` が非空、`fig_missing` /
    /// `fig_light` が両言語とも非空であること。
    ///
    /// ★ `ja.len() == en.len()` はもう見ない。`ReleaseItem` が 1 個の構造体で日英を
    ///   両方持つ型になったので、型そのものが「片方だけ書き忘れる」を防いでいる
    ///   （`ReleaseNote { ja: &[..], en: &[..] }` だった旧形だけが必要としていた検証）。
    #[test]
    fn release_items_line_up_across_languages() {
        for r in RELEASES {
            assert!(!r.items.is_empty(), "id={} の items が空", r.id);
            for item in r.items {
                assert!(!item.ja.is_empty(), "id={} に空の ja 項目がある", r.id);
                assert!(!item.en.is_empty(), "id={} に空の en 項目がある", r.id);
            }
        }
        for (lang, _) in Lang::CHOICES {
            let r = &lang.strings().releases;
            assert!(!r.fig_missing.is_empty(), "{lang:?} の fig_missing が空");
            assert!(!r.fig_light.is_empty(), "{lang:?} の fig_light が空");
        }
    }

    /// 図を持つ項目の `fig.id` がスラッグとして妥当（`[a-z0-9-]` のみ・非空・先頭末尾が
    /// `-` でない）で全体一意、`alt_ja` ≤ 16 / `alt_en` ≤ 33 文字（非空）であること。
    ///
    /// ★ 上限はマニュアル（20/45）より厳しい。`.sheet-body` の実効幅と `.wn-fig img` の
    ///   12px から算出した値で、`ReleaseFig` の doc に根拠がある。
    #[test]
    fn every_release_figure_has_a_slug_and_short_alt() {
        let mut seen_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for r in RELEASES {
            for item in r.items {
                let Some(fig) = &item.fig else { continue };
                assert!(!fig.id.is_empty(), "id={} に空の fig.id がある", r.id);
                assert!(
                    fig.id
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                    "fig.id={} は [a-z0-9-] 以外を含む",
                    fig.id
                );
                assert!(
                    !fig.id.starts_with('-') && !fig.id.ends_with('-'),
                    "fig.id={} の先頭か末尾が '-'",
                    fig.id
                );
                assert!(
                    seen_ids.insert(fig.id),
                    "fig.id={} が複数のリリースで重複している",
                    fig.id
                );
                assert!(!fig.alt_ja.is_empty(), "fig.id={} の alt_ja が空", fig.id);
                assert!(!fig.alt_en.is_empty(), "fig.id={} の alt_en が空", fig.id);
                assert!(
                    fig.alt_ja.chars().count() <= 16,
                    "fig.id={} の alt_ja が 16 字を超える: {:?}",
                    fig.id,
                    fig.alt_ja
                );
                assert!(
                    fig.alt_en.chars().count() <= 33,
                    "fig.id={} の alt_en が 33 字を超える: {:?}",
                    fig.id,
                    fig.alt_en
                );
            }
        }
    }

    /// 宣言した図が実在し、**宣言寸法が実ファイルと言語ごとに一致**していること。
    /// 逆向き（どの項目からも参照されていない図が残っていないこと）も見る。
    ///
    /// ★ `src/manual.rs` の `every_manual_figure_exists_with_the_declared_size` と同じ形。
    ///   `read_dir_sorted` はあちらの `tests` モジュール private fn なので、ここに
    ///   8 行複製する（元は `src/manual.rs` の同名関数）。
    ///
    /// ★ **`RELEASES` に `fig` が 1 つも無いときは `public/whatsnew` 不在を許容**する
    ///   （逆向き検査だけスキップ）。撤去規則で図が 0 枚になっても panic しないため。
    #[test]
    fn every_release_figure_exists_with_the_declared_size() {
        fn read_dir_sorted(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
            let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
                .unwrap_or_else(|e| panic!("{} が読めない: {e}", dir.display()))
                .map(|e| e.expect("ディレクトリの走査").path())
                .collect();
            paths.sort();
            paths
        }

        let root =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/public/whatsnew"));
        let has_any_fig = RELEASES
            .iter()
            .any(|r| r.items.iter().any(|i| i.fig.is_some()));
        if !has_any_fig && !root.exists() {
            return;
        }

        let mut referenced: std::collections::HashSet<std::path::PathBuf> =
            std::collections::HashSet::new();
        for (lang, _) in Lang::CHOICES {
            let dir = root.join(lang.tag());
            for r in RELEASES {
                for item in r.items {
                    let Some(fig) = &item.fig else { continue };
                    let path = dir.join(format!("{}.webp", fig.id));
                    let declared = fig.size(lang);
                    let bytes = std::fs::read(&path)
                        .unwrap_or_else(|e| panic!("{} が読めない: {e}", path.display()));
                    let actual = crate::manual::webp_size(&bytes)
                        .unwrap_or_else(|| panic!("{} の WebP ヘッダが読めない", path.display()));
                    assert_eq!(
                        actual,
                        declared,
                        "{} の実寸法 {actual:?} が宣言 {declared:?} と食い違う。\
                         `node scripts/shots.mjs --only=whatsnew` で撮り直したなら \
                         src/i18n.rs の size_* を実測値へ直すこと",
                        path.display()
                    );
                    referenced.insert(path);
                }
            }
        }

        // ── 逆向き: 孤児が残っていないこと ──────────────────────────────────
        let langs: std::collections::HashSet<&str> =
            Lang::CHOICES.iter().map(|(l, _)| l.tag()).collect();
        for lang_dir in read_dir_sorted(&root) {
            let name = lang_dir
                .file_name()
                .expect("public/whatsnew の直下")
                .to_string_lossy()
                .into_owned();
            if name.starts_with('.') {
                continue;
            }
            assert!(
                langs.contains(name.as_str()),
                "public/whatsnew/{name} はどの言語にも対応しない"
            );
            for fig in read_dir_sorted(&lang_dir) {
                if fig
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                assert!(
                    referenced.contains(&fig),
                    "{} はどの項目からも参照されていない（項目を消したら図も消すこと）",
                    fig.display()
                );
            }
        }
    }

    /// マニュアルの章数・見出し・本文が日英とも `MANUAL_CHAPTERS` と揃っていること、
    /// および `has_fig` / `fig` / `fig_alt` の 3 者が食い違っていないことを見る。
    #[test]
    fn every_language_has_the_same_manual_chapters() {
        let want = crate::manual::MANUAL_CHAPTERS.len();
        assert_eq!(
            JA_MANUAL.chapters.len(),
            want,
            "日本語の章数が MANUAL_CHAPTERS と食い違う"
        );
        assert_eq!(
            EN_MANUAL.chapters.len(),
            want,
            "英語の章数が MANUAL_CHAPTERS と食い違う"
        );

        for (lang, _) in Lang::CHOICES {
            let m = &lang.strings().manual;
            for (skeleton, text) in crate::manual::MANUAL_CHAPTERS.iter().zip(m.chapters) {
                assert!(
                    !text.title.is_empty(),
                    "{lang:?} の {} に空の見出し",
                    skeleton.id
                );
                assert!(
                    !text.body.is_empty(),
                    "{lang:?} の {} に本文が無い",
                    skeleton.id
                );
                for p in text.body {
                    assert!(
                        !p.is_empty(),
                        "{lang:?} の {} に空の段落がある",
                        skeleton.id
                    );
                }
                assert_eq!(
                    skeleton.has_fig,
                    text.fig.is_some(),
                    "{lang:?} の {} で has_fig と fig の有無が食い違う",
                    skeleton.id
                );
                assert_eq!(
                    text.fig.is_some(),
                    !text.fig_alt.is_empty(),
                    "{lang:?} の {} で fig と fig_alt の有無が食い違う",
                    skeleton.id
                );
                // ★ **上限は px 幅で決まるので言語別。** WebKit は alt を折り返さず、
                //   1 行に収まらなければ何も描かない（`ChapterText::fig_alt` の doc 参照）。
                //   `.man-fig img` は 12px で、幅は `.man-fig` の max-width 365px が上限だが、
                //   狭い端末では `.screen` の左右 padding 14px を引いた値になる。320px 幅なら
                //   365px には届かず 292px、`missingImageBorderWidth` の 2px を引いて 290px。
                //   全角は 12px/字なので ja ≈ 24 字、ラテン文字は 6px/字前後なので en ≈ 48 字。
                //   実機の WebKit が同じ計算とは限らないので、そこから 2 割ほど余らせる。
                // ★ **`chars().count()` で測る。** `len()` はバイト数なので、全角では
                //   3 倍に数えて上限が実質 1/3 になる。
                let limit = match lang {
                    Lang::Ja => 20,
                    Lang::En => 45,
                };
                let n = text.fig_alt.chars().count();
                assert!(
                    n <= limit,
                    "{lang:?} の {} の fig_alt が長すぎる（{n} 字 > {limit} 字）。\
                     iOS Safari は 1 行に収まらない alt を**描かない**ので、\
                     説明は body へ移して名詞句にすること: {}",
                    skeleton.id,
                    text.fig_alt
                );
            }
        }
    }

    /// 新しい順で id が厳密減少する（`core::unseen_releases` が prefix 切り出しの前提にしている）。
    #[test]
    fn release_ids_run_strictly_downward() {
        for pair in RELEASES.windows(2) {
            assert!(
                pair[0].id > pair[1].id,
                "id={} の次に id={} が来ている（新しい順・厳密減少ではない）",
                pair[0].id,
                pair[1].id
            );
        }
    }

    /// `RELEASES` が非空。**空だと `None` が永久に残る**（`whatsnew::bootstrap` が
    /// `latest_release_id` を引けず基準値を書かないため、次のリリースも出なくなる）。
    #[test]
    fn there_is_always_at_least_one_release() {
        assert!(!RELEASES.is_empty(), "RELEASES を空のまま出荷しない");
    }

    /// ★ `assert_ne!(banner(1), banner(2))` では**何も検証できない**。`n` が本文に
    ///   埋まるので数字だけで必ず異なり、`plural` を外しても通ってしまう。語形そのものを見る。
    #[test]
    fn the_whatsnew_banner_switches_at_one() {
        // 前後の空白まで含めて見る。`" feature "` は "features to see" には一致しない
        assert!(
            Lang::En.whatsnew_banner(1).contains(" feature "),
            "英語の 1 件が単数形になっていない"
        );
        assert!(
            Lang::En.whatsnew_banner(2).contains(" features "),
            "英語の 2 件が複数形になっていない"
        );
        // 日本語は単複で語形が変わらない。数字以外が同形であることを確かめる
        assert_eq!(
            Lang::Ja.whatsnew_banner(1).replace('1', "N"),
            Lang::Ja.whatsnew_banner(2).replace('2', "N"),
            "日本語で数字以外が変わっている"
        );
    }
    /// 段落数の日英ずれを検出する（片方だけ 1 段落増えるのがドリフトの典型）。
    #[test]
    fn the_manual_paragraph_counts_match_across_languages() {
        for ((skeleton, ja), en) in crate::manual::MANUAL_CHAPTERS
            .iter()
            .zip(JA_MANUAL.chapters)
            .zip(EN_MANUAL.chapters)
        {
            assert_eq!(
                ja.body.len(),
                en.body.len(),
                "{} の段落数が日英で食い違う",
                skeleton.id
            );
        }
    }
}

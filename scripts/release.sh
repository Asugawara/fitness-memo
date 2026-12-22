#!/usr/bin/env bash
#
# fitness-memo — 公開用の PR（main → release）を作る。作るだけで、手元ではビルドも E2E もしない。
#
# 流れ: このスクリプトが release への PR を作る → merge コミットでマージする →
#       .github/workflows/release.yml がビルド・公開・本番の照合までやる。
# 重い検証（E2E・図のずれ）は main への PR（ci.yml）で済んでいる。protect-main が
# ci-ok を必須にしているので、origin/main は必ず検証済みの中身になる。
#
# ★ 作業ツリーもローカルブランチも触らない。origin/main をそのまま release-<日時> ブランチとして
#   push するだけなので、どのブランチ・worktree から実行してもよい。
#
# `set -o pipefail` は POSIX sh に無いので shebang は bash。

set -euo pipefail

REPO="Asugawara/fitness-memo"
MAIN_BRANCH="main"
RELEASE_BRANCH="release"
SITE_URL="https://asugawara.github.io/fitness-memo/"

STAGE="起動"

die() {
  echo "error: $*" >&2
  exit 1
}

step() {
  STAGE="$1"
  echo ""
  echo "==> $1"
}

on_exit() {
  local code=$?
  [ "$code" -eq 0 ] && return 0
  {
    echo ""
    echo "!! 失敗しました (exit ${code}) / 失敗箇所: ${STAGE}"
    echo "   origin に release-* ブランチだけができていたら、不要なら次で消せます:"
    echo "     git push origin --delete <ブランチ名>"
  } >&2
}
trap on_exit EXIT

step "前提の確認"
command -v git >/dev/null 2>&1 || die "git が見つかりません"
command -v gh >/dev/null 2>&1 || die "gh が見つかりません。brew install gh"
gh auth status >/dev/null 2>&1 || die "gh が未認証です。gh auth login を実行してください"

step "origin の取得"
git fetch origin

git rev-parse --verify --quiet "refs/remotes/origin/${RELEASE_BRANCH}" >/dev/null \
  || die "origin/${RELEASE_BRANCH} がありません"

# ★ main に docs/ が混入していないこと。docs/ は release 側にだけ残してある過去の公開物で、
#   main に入ると以後の main → release のマージが modify/delete コンフリクトで止まる
if git cat-file -e "origin/${MAIN_BRANCH}:docs" 2>/dev/null; then
  die "origin/${MAIN_BRANCH} に docs/ がコミットされています。docs/ は release 専用です。main から取り除いてください"
fi

# 公開するものが無ければ PR を作らない（release に main の全コミットが入っていれば空）
if [ -z "$(git rev-list "origin/${RELEASE_BRANCH}..origin/${MAIN_BRANCH}" | head -n 1)" ]; then
  echo "公開するものは無いので PR は作りません（origin/${MAIN_BRANCH} は origin/${RELEASE_BRANCH} に取り込み済み）。"
  exit 0
fi

step "release ブランチの push"
BRANCH="release-$(date +%Y%m%d-%H%M)"
git ls-remote --exit-code --heads origin "$BRANCH" >/dev/null 2>&1 \
  && die "origin に ${BRANCH} が既にあります。1 分待ってから再実行してください"
git push origin "origin/${MAIN_BRANCH}:refs/heads/${BRANCH}"

step "PR の作成"
# 今回公開される PR の一覧（main に merge コミットで入った PR）
BODY="$(git log --merges --first-parent --format='- %b (%s)' "origin/${RELEASE_BRANCH}..origin/${MAIN_BRANCH}")"
[ -n "$BODY" ] || BODY="（PR 経由でないコミットのみ）"
PR_URL="$(gh pr create --base "$RELEASE_BRANCH" --head "$BRANCH" \
  --title "release $(date +%F)" \
  --body "$(printf '今回公開される変更:\n\n%s\n' "$BODY")")"

cat <<EOM

==> 公開用の PR を作成しました

  PR       : ${PR_URL}
  公開 URL : ${SITE_URL}

次の一手:
  1. PR の内容を確認する
  2. **merge コミットでマージする**（squash / rebase は release.yml が公開を拒否する）
  3. マージすると release.yml が公開する。ビルド → 公開 → 本番の全ファイル照合まで見届ける:
       gh run watch -R ${REPO}
  4. Service Worker は cache-first + skipWaiting なので、**更新の反映は次回起動から**。
     iPhone 側で一度アプリを開いて閉じ、もう一度開いて確認すること
EOM

#!/usr/bin/env bash
# Install Drafting Desk on a machine that doesn't have it, or update one that does.
#
#   scripts/install.sh            install or update to origin/master
#   scripts/install.sh --check    say what is installed, what is latest, and what is missing
#   scripts/install.sh --ref v    build a branch or tag instead of master
#   scripts/install.sh --force    rebuild even when already up to date
#   scripts/install.sh --root d   install into d/bin instead of ~/.cargo/bin
#
# Run from inside a checkout, it builds that repo; from anywhere else, it clones
# devergehq/drafting-desk into ~/.drafting-desk/src (or reuses that clone). Either way it
# builds origin/master (or --ref) in a temporary worktree, so your own branch and any
# uncommitted work are never touched. Before replacing the binary it backs up the store
# (~/.drafting-desk/desk.db, or $DRAFTING_DESK_DB) and checks the copy opens.
#
# Environment: DRAFTING_DESK_DB (the store), DRAFTING_DESK_SRC (the clone, default
# ~/.drafting-desk/src), DRAFTING_DESK_INSTALL_ROOT (as --root), DRAFTING_DESK_TARGET (the
# cargo build cache, default ~/.drafting-desk/target).
set -euo pipefail

REPO="devergehq/drafting-desk"
SRC="${DRAFTING_DESK_SRC:-$HOME/.drafting-desk/src}"
ROOT="${DRAFTING_DESK_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}"
TARGET_DIR="${DRAFTING_DESK_TARGET:-$HOME/.drafting-desk/target}"
DB="${DRAFTING_DESK_DB:-$HOME/.drafting-desk/desk.db}"
NODE_MAJOR=24
PNPM_MAJOR=10

CHECK=0
FORCE=0
REF="master"

say() { printf '%s\n' "$*"; }
step() { printf '\n==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

usage() { sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; }

while [ $# -gt 0 ]; do
  case "$1" in
    --check) CHECK=1 ;;
    --force) FORCE=1 ;;
    --ref) [ $# -ge 2 ] || die "--ref needs a branch or tag"; REF="$2"; shift ;;
    --ref=*) REF="${1#--ref=}" ;;
    --root) [ $# -ge 2 ] || die "--root needs a directory"; ROOT="$2"; shift ;;
    --root=*) ROOT="${1#--root=}" ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option $1 (try --help)" ;;
  esac
  shift
done
BIN="$ROOT/bin/drafting-desk"

# ------------------------------------------------------------------------ prerequisites

PROBLEMS=()
NODE_VIA_NVM=0
PNPM=()

have() { command -v "$1" >/dev/null 2>&1; }
major() { printf '%s' "$1" | sed -E 's/^[^0-9]*([0-9]+).*/\1/'; }

load_nvm() {
  local dir="${NVM_DIR:-$HOME/.nvm}"
  if ! have nvm && [ -s "$dir/nvm.sh" ]; then
    # nvm.sh is not written for `set -u`.
    set +u
    # shellcheck source=/dev/null
    . "$dir/nvm.sh" --no-use
    set -u
  fi
  have nvm
}

check_prereqs() {
  have git || PROBLEMS+=("git is missing. Install it: xcode-select --install (macOS) or sudo apt install git (Linux)")

  if have cargo && have rustc; then
    :
  else
    PROBLEMS+=("Rust is missing. Install stable Rust: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh")
  fi

  local node_ok=0
  if have node && [ "$(major "$(node --version)")" -ge "$NODE_MAJOR" ]; then
    node_ok=1
  elif load_nvm; then
    NODE_VIA_NVM=1
    node_ok=1
  fi
  if [ "$node_ok" = 0 ]; then
    if have node; then
      PROBLEMS+=("Node $(node --version) is too old; $NODE_MAJOR or newer is needed. Install it: brew install node@$NODE_MAJOR, or install nvm (https://github.com/nvm-sh/nvm) and run: nvm install $NODE_MAJOR")
    else
      PROBLEMS+=("Node is missing. Install Node $NODE_MAJOR: brew install node@$NODE_MAJOR, or install nvm (https://github.com/nvm-sh/nvm) and run: nvm install $NODE_MAJOR")
    fi
  fi
}

# Use Node 24 for this run only. nvm's default is never changed.
use_node() {
  if [ "$NODE_VIA_NVM" = 1 ]; then
    set +u
    if ! nvm use "$NODE_MAJOR" >/dev/null 2>&1; then
      say "Installing Node $NODE_MAJOR with nvm, for this run only (your nvm default is not changed)."
      nvm install "$NODE_MAJOR" >/dev/null || die "nvm install $NODE_MAJOR failed"
      nvm use "$NODE_MAJOR" >/dev/null
    fi
    set -u
  fi
  say "node $(node --version)"
}

# pnpm 10: the one on PATH if it is 10, else corepack's.
find_pnpm() {
  if have pnpm && [ "$(major "$(pnpm --version 2>/dev/null || echo 0)")" = "$PNPM_MAJOR" ]; then
    PNPM=(pnpm)
  elif have corepack; then
    PNPM=(env COREPACK_ENABLE_DOWNLOAD_PROMPT=0 corepack "pnpm@$PNPM_MAJOR")
  else
    return 1
  fi
}

# ----------------------------------------------------------------------------- versions

installed_version() {
  if [ -x "$BIN" ]; then
    "$BIN" --version 2>/dev/null | awk '{print $2}'
  fi
}

# The repo to build: this checkout, the one this script lives in, or ~/.drafting-desk/src.
is_desk_repo() { [ -f "$1/crates/cli/Cargo.toml" ] && [ -d "$1/web" ]; }

find_repo() {
  local top
  if top="$(git rev-parse --show-toplevel 2>/dev/null)" && is_desk_repo "$top"; then
    printf '%s' "$top"; return
  fi
  local here
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  if top="$(git -C "$here" rev-parse --show-toplevel 2>/dev/null)" && is_desk_repo "$top"; then
    printf '%s' "$top"; return
  fi
  if is_desk_repo "$SRC"; then
    printf '%s' "$SRC"; return
  fi
}

clone_repo() {
  mkdir -p "$(dirname "$SRC")"
  if have gh && gh auth status >/dev/null 2>&1; then
    gh repo clone "$REPO" "$SRC" -- --quiet
  else
    git clone --quiet "git@github.com:$REPO.git" "$SRC"
  fi
}

# git over the network. When gh is signed in, it answers for github.com credentials on this
# one command, so a clone made with gh can fetch over https without changing git's config.
git_net() {
  if have gh && gh auth status >/dev/null 2>&1; then
    git -c credential.https://github.com.helper= -c 'credential.https://github.com.helper=!gh auth git-credential' "$@"
  else
    git "$@"
  fi
}

# The commit to build, after fetching it: origin/<ref>, or a tag.
resolve_ref() {
  local repo="$1"
  git_net -C "$repo" fetch --quiet --tags origin >&2 || die "could not fetch from origin in $repo"
  if git -C "$repo" rev-parse --verify --quiet "origin/$REF^{commit}" >/dev/null; then
    git -C "$repo" rev-parse "origin/$REF^{commit}"
  elif git -C "$repo" rev-parse --verify --quiet "refs/tags/$REF^{commit}" >/dev/null; then
    git -C "$repo" rev-parse "refs/tags/$REF^{commit}"
  else
    die "no branch or tag called $REF on origin"
  fi
}

version_at() { git -C "$1" show "$2:Cargo.toml" | sed -nE 's/^version = "([^"]+)"/\1/p' | head -1; }

# Without a clone, ask GitHub for master's Cargo.toml.
remote_version() {
  if have gh && gh auth status >/dev/null 2>&1; then
    gh api "repos/$REPO/contents/Cargo.toml?ref=$REF" -H "Accept: application/vnd.github.raw" 2>/dev/null \
      | sed -nE 's/^version = "([^"]+)"/\1/p' | head -1
  fi
}

session_count() {
  # `session list` prints one "slug" per session.
  DRAFTING_DESK_DB="$2" "$1" session list | grep -c '"slug":' || true
}

# ---------------------------------------------------------------------------------- run

say "Drafting Desk installer"
check_prereqs
INSTALLED="$(installed_version || true)"
REPO_DIR="$(find_repo || true)"

if [ "$CHECK" = 1 ]; then
  step "What is installed"
  if [ -n "$INSTALLED" ]; then say "installed $INSTALLED at $BIN"; else say "not installed (looked for $BIN)"; fi
  step "Latest ($REF)"
  if [ -n "$REPO_DIR" ] && have git; then
    LATEST="$(version_at "$REPO_DIR" "$(resolve_ref "$REPO_DIR")")"
    say "$LATEST, from $REPO_DIR"
  else
    LATEST="$(remote_version || true)"
    say "${LATEST:-unknown: no clone yet and gh is not signed in} (from GitHub)"
  fi
  if [ -n "$INSTALLED" ] && [ -n "${LATEST:-}" ]; then
    if [ "$INSTALLED" = "$LATEST" ]; then say "already up to date"; else say "update available: $INSTALLED → $LATEST"; fi
  fi
  step "Prerequisites"
  if have git; then say "ok  git $(git --version | awk '{print $3}')"; fi
  if have cargo; then say "ok  $(cargo --version)"; fi
  if have node && [ "$(major "$(node --version)")" -ge "$NODE_MAJOR" ]; then
    say "ok  node $(node --version)"
  elif [ "$NODE_VIA_NVM" = 1 ]; then
    say "ok  node: nvm will use Node $NODE_MAJOR for the install (your default stays $(node --version 2>/dev/null || echo unset))"
  fi
  if find_pnpm; then say "ok  pnpm $PNPM_MAJOR$([ "${PNPM[0]}" = pnpm ] && echo " ($(pnpm --version))" || echo " through corepack")"; elif [ "$NODE_VIA_NVM" = 1 ]; then say "ok  pnpm: corepack, from Node $NODE_MAJOR"; else PROBLEMS+=("pnpm $PNPM_MAJOR is missing. Run: corepack enable pnpm (comes with Node), or npm install -g pnpm@$PNPM_MAJOR"); fi
  step "Store"
  if [ -f "$DB" ]; then say "$DB (backed up before any update)"; else say "no store at $DB yet: the first run of drafting-desk creates it"; fi
  if [ "${#PROBLEMS[@]}" -gt 0 ]; then
    step "Fix these first"
    for p in "${PROBLEMS[@]}"; do say "  - $p"; done
    exit 1
  fi
  say ""
  say "Nothing was changed."
  exit 0
fi

if [ "${#PROBLEMS[@]}" -gt 0 ]; then
  say ""
  say "Fix these first, then run this again:"
  for p in "${PROBLEMS[@]}"; do say "  - $p"; done
  exit 1
fi

step "What is installed"
if [ -n "$INSTALLED" ]; then say "installed $INSTALLED at $BIN"; else say "not installed (looked for $BIN)"; fi

if [ -z "$REPO_DIR" ]; then
  step "Getting the source"
  say "cloning $REPO into $SRC"
  clone_repo
  REPO_DIR="$SRC"
fi
COMMIT="$(resolve_ref "$REPO_DIR")"
TARGET="$(version_at "$REPO_DIR" "$COMMIT")"
step "Target"
say "$TARGET ($REF at ${COMMIT:0:7}, from $REPO_DIR)"

if [ "$INSTALLED" = "$TARGET" ] && [ "$FORCE" = 0 ]; then
  say "already up to date"
  exit 0
fi

# A temporary worktree at the target commit, removed on any exit.
WORK="$(mktemp -d "${TMPDIR:-/tmp}/drafting-desk-build.XXXXXX")"
cleanup() {
  git -C "$REPO_DIR" worktree remove --force "$WORK" >/dev/null 2>&1 || rm -rf "$WORK"
  git -C "$REPO_DIR" worktree prune >/dev/null 2>&1 || true
}
trap cleanup EXIT
git -C "$REPO_DIR" worktree add --quiet --detach "$WORK" "$COMMIT"

step "Backing up the store"
BACKUP=""
BEFORE=""
if [ -f "$DB" ]; then
  BACKUP="$(dirname "$DB")/backup-pre-$TARGET-$(date +%Y%m%d-%H%M%S)"
  mkdir -p "$BACKUP"
  for f in "$DB" "$DB-wal" "$DB-shm"; do
    if [ -f "$f" ]; then cp -p "$f" "$BACKUP/"; fi
  done
  say "copied $(basename "$DB") (with its -wal and -shm, if any) to $BACKUP"
  OLD="$BIN"
  [ -x "$OLD" ] || OLD="$(command -v drafting-desk || true)"
  if [ -n "$OLD" ]; then
    BEFORE="$(session_count "$OLD" "$DB")"
    COPIED="$(session_count "$OLD" "$BACKUP/$(basename "$DB")")"
    [ "$BEFORE" = "$COPIED" ] || die "the backup opens with $COPIED sessions but the store has $BEFORE; nothing was changed"
    say "the copy opens with the installed binary: $COPIED sessions, the same as the store"
  else
    say "no installed binary to open the copy with; it is a plain file copy"
  fi
else
  say "no store at $DB yet, so nothing to back up"
fi

step "Building $TARGET"
use_node
find_pnpm || die "pnpm $PNPM_MAJOR is not available even through corepack"
say "pnpm $("${PNPM[@]}" --version)"
# The build is long and loud: keep it in a log, and show its end only if it fails.
LOG="$(dirname "$DB")/install-$TARGET.log"
mkdir -p "$(dirname "$LOG")"
say "building the dashboard, then the binary (log: $LOG)"
if ! { ( cd "$WORK/web" && "${PNPM[@]}" install --frozen-lockfile && "${PNPM[@]}" run generate ) \
    && cargo install --path "$WORK/crates/cli" --force --locked --root "$ROOT" --target-dir "$TARGET_DIR"; } >"$LOG" 2>&1; then
  tail -n 40 "$LOG" >&2
  die "the build failed; the full log is $LOG. Nothing was installed${BACKUP:+, and the store is untouched (backup: $BACKUP)}"
fi

step "Checking"
NOW="$("$BIN" --version | awk '{print $2}')"
[ "$NOW" = "$TARGET" ] || die "$BIN reports $NOW, expected $TARGET"
say "$BIN --version: $NOW"
AFTER="$(session_count "$BIN" "$DB")"
say "the store opens: $AFTER sessions ($DB)"
if [ -n "$BEFORE" ] && [ "$BEFORE" != "$AFTER" ]; then
  die "the store had $BEFORE sessions before and $AFTER now; the backup is $BACKUP"
fi

step "Done"
say "${INSTALLED:-not installed} → $NOW"
if [ -n "$BACKUP" ]; then say "backup: $BACKUP"; fi
say "sessions: $AFTER"
case ":$PATH:" in
  *":$ROOT/bin:"*) ;;
  *) say "note: $ROOT/bin is not on your PATH; add it to run drafting-desk" ;;
esac
# A server still running the old binary: this one by path, or a bare `drafting-desk` when this
# is the one on PATH.
ON_PATH="$(command -v drafting-desk || true)"
serving() { have pgrep && pgrep -f "$1" >/dev/null 2>&1; }
if serving "^$BIN( .*)? serve( |$)" || { [ "$ON_PATH" = "$BIN" ] && serving "^drafting-desk( .*)? serve( |$)"; }; then
  say "drafting-desk serve is running: restart it to use $NOW"
fi

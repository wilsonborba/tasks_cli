#!/usr/bin/env bash
set -euo pipefail

REPOSITORY="wilsonborba/tasks_cli"
INSTALL_DIR="${TKS_INSTALL_DIR:-}"
VERSION=""
DRY_RUN=0
DEFAULT_INSTALL=0
ELEVATE=0

usage() {
  cat <<'EOF'
Usage: cli.sh [--version VERSION] [--install-dir DIR] [--dry-run]

Downloads a published Tasks CLI (tks) release from GitHub Releases, verifies
its SHA-256 checksum, checks binary startup, and installs it atomically into
a standard directory already on PATH without editing shell profiles.

Options:
  --version VERSION     Release version (defaults to latest published stable release)
  --install-dir DIR     Explicit absolute destination directory
  --dry-run             Print planned URLs and destination without network writes
  -h, --help            Show this help
EOF
}

while (($#)); do
  case "$1" in
    --version)
      (($# >= 2)) || { echo "--version needs a value." >&2; exit 2; }
      VERSION="$2"
      shift 2
      ;;
    --install-dir)
      (($# >= 2)) || { echo "--install-dir needs a value." >&2; exit 2; }
      INSTALL_DIR="$2"
      shift 2
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -z "$VERSION" ]]; then
  if ((DRY_RUN)); then
    echo "Provide --version when using --dry-run." >&2
    exit 2
  fi
  if ! command -v curl >/dev/null 2>&1; then
    echo "curl is required to resolve the latest release version." >&2
    exit 1
  fi
  TAG="$(curl --fail --silent --show-error \
    -H 'Accept: application/vnd.github+json' \
    "https://api.github.com/repos/${REPOSITORY}/releases/latest" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  [[ -n "$TAG" ]] || { echo "Could not resolve latest stable release for ${REPOSITORY}." >&2; exit 1; }
  VERSION="${TAG#v}"
fi

if [[ ! "$VERSION" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]]; then
  echo "Invalid semantic version: $VERSION" >&2
  exit 2
fi
VERSION="${VERSION#v}"

PLATFORM="$(uname -s)"
ARCH="$(uname -m)"
IS_TERMUX=0
if [[ "$PLATFORM" == Linux && "$(uname -o 2>/dev/null || true)" == Android ]]; then
  case "${PREFIX:-}" in
    /data/data/com.termux/files/usr|/data/user/[0-9]*/com.termux/files/usr) IS_TERMUX=1 ;;
    *) echo "Native Android CLI installation requires Termux." >&2; exit 2 ;;
  esac
  case "$ARCH" in
    aarch64|arm64) TARGET="aarch64-linux-android" ;;
    x86_64|amd64) TARGET="x86_64-linux-android" ;;
    *) echo "Termux packages support arm64 and x86_64." >&2; exit 2 ;;
  esac
else
  case "$PLATFORM:$ARCH" in
    Linux:x86_64|Linux:amd64) TARGET="x86_64-unknown-linux-gnu" ;;
    Linux:aarch64|Linux:arm64) TARGET="aarch64-unknown-linux-gnu" ;;
    Darwin:x86_64|Darwin:amd64) TARGET="x86_64-apple-darwin" ;;
    Darwin:arm64|Darwin:aarch64) TARGET="aarch64-apple-darwin" ;;
    *) echo "Supported platforms: Linux and macOS (x86_64 and arm64) and Termux." >&2; exit 2 ;;
  esac
fi

on_path() {
  local entry
  local entries=()
  IFS=: read -r -a entries <<< "${PATH:-}"
  for entry in "${entries[@]}"; do
    [[ "${entry%/}" == "${1%/}" ]] && return 0
  done
  return 1
}

can_write_directory() {
  local parent="$1"
  while [[ ! -e "$parent" ]]; do parent="$(dirname "$parent")"; done
  [[ -d "$parent" && -w "$parent" && -x "$parent" ]]
}

if [[ -z "$INSTALL_DIR" ]]; then
  DEFAULT_INSTALL=1
  if ((IS_TERMUX)); then
    INSTALL_DIR="$PREFIX/bin"
    on_path "$INSTALL_DIR" || { echo 'Termux PREFIX/bin must be on PATH.' >&2; exit 1; }
  else
    candidates=("${HOME:?HOME must be set}/.local/bin" "$HOME/bin" "$HOME/.cargo/bin" /usr/local/bin /opt/homebrew/bin)
    existing="$(type -P tks || true)"
    if [[ -n "$existing" ]]; then
      existing_dir="$(dirname "$existing")"
      for candidate in "${candidates[@]}"; do
        if [[ "$candidate" == "$existing_dir" ]]; then INSTALL_DIR="$candidate"; break; fi
      done
      [[ -n "$INSTALL_DIR" ]] || {
        echo 'An existing tks binary is outside standard directories. Pass --install-dir explicitly.' >&2
        exit 1
      }
    else
      for candidate in "${candidates[@]}"; do
        if on_path "$candidate" && can_write_directory "$candidate"; then INSTALL_DIR="$candidate"; break; fi
      done
      if [[ -z "$INSTALL_DIR" ]] && on_path /usr/local/bin; then INSTALL_DIR=/usr/local/bin; fi
    fi
    [[ -n "$INSTALL_DIR" ]] || {
      echo 'No standard command directory is on PATH. Add ~/.local/bin to PATH or pass --install-dir.' >&2
      exit 1
    }
  fi
fi

[[ "$INSTALL_DIR" == /* ]] || { echo "--install-dir must be an absolute path." >&2; exit 2; }
[[ ! -d "$INSTALL_DIR/tks" ]] || { echo "Destination $INSTALL_DIR/tks is a directory." >&2; exit 1; }

if ((!DRY_RUN)) && ! can_write_directory "$INSTALL_DIR"; then
  if [[ "$INSTALL_DIR" == /usr/local/bin ]] && command -v sudo >/dev/null 2>&1; then
    ELEVATE=1
  else
    echo "Installation directory is not writable: $INSTALL_DIR" >&2
    exit 1
  fi
fi

ASSET="tks-v${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPOSITORY}/releases/download/v${VERSION}"
ARCHIVE_URL="${BASE_URL}/${ASSET}"
CHECKSUMS_URL="${BASE_URL}/SHA256SUMS"

if ((DRY_RUN)); then
  printf 'Version: v%s\nTarget: %s\nArchive: %s\nChecksums: %s\nInstall: %s/tks\n' \
    "$VERSION" "$TARGET" "$ARCHIVE_URL" "$CHECKSUMS_URL" "$INSTALL_DIR"
  exit 0
fi

if command -v curl >/dev/null 2>&1; then
  download() { curl --fail --location --silent --show-error "$1" --output "$2"; }
elif command -v wget >/dev/null 2>&1; then
  download() { wget --quiet "$1" --output-document="$2"; }
else
  echo "curl or wget is required." >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  hash_file() { sha256sum "$1" | awk '{print $1}'; }
elif command -v shasum >/dev/null 2>&1; then
  hash_file() { shasum -a 256 "$1" | awk '{print $1}'; }
else
  echo "sha256sum or shasum is required." >&2
  exit 1
fi

TEMP_DIR="$(mktemp -d)"
STAGED_INSTALL=""
cleanup() {
  if [[ -n "$STAGED_INSTALL" ]]; then
    privileged rm -f "$STAGED_INSTALL"
  fi
  rm -rf "$TEMP_DIR"
}
trap cleanup EXIT
privileged() {
  if ((ELEVATE)); then sudo -- "$@"; else "$@"; fi
}

download "$ARCHIVE_URL" "$TEMP_DIR/$ASSET"
download "$CHECKSUMS_URL" "$TEMP_DIR/SHA256SUMS"

EXPECTED="$(awk -v name="$ASSET" '$2 == name { print $1; count++ } END { if (count != 1) exit 1 }' "$TEMP_DIR/SHA256SUMS")" || {
  echo "SHA256SUMS has no unique entry for $ASSET." >&2
  exit 1
}
if [[ ! "$EXPECTED" =~ ^[[:xdigit:]]{64}$ ]] || [[ "$(hash_file "$TEMP_DIR/$ASSET")" != "$EXPECTED" ]]; then
  echo "Release archive failed SHA-256 verification." >&2
  exit 1
fi

MEMBERS="$(tar -tzf "$TEMP_DIR/$ASSET")"
[[ "$MEMBERS" == tks ]] || { echo "Release archive must contain only the tks executable." >&2; exit 1; }
tar -xzf "$TEMP_DIR/$ASSET" -C "$TEMP_DIR"
[[ ! -L "$TEMP_DIR/tks" && -f "$TEMP_DIR/tks" && -x "$TEMP_DIR/tks" ]] || {
  echo "Extracted tks file is not an executable regular file." >&2
  exit 1
}

if ! actual_version="$("$TEMP_DIR/tks" --version)" || [[ "$actual_version" != "tks $VERSION" ]]; then
  echo "Downloaded tks binary failed startup version verification (got: ${actual_version:-none})." >&2
  exit 1
fi

if ((ELEVATE)); then
  sudo -v
fi
privileged mkdir -p "$INSTALL_DIR"
STAGED_INSTALL="$(privileged mktemp "$INSTALL_DIR/.tks.new.XXXXXX")"
privileged install -m 0755 "$TEMP_DIR/tks" "$STAGED_INSTALL"
privileged mv -f "$STAGED_INSTALL" "$INSTALL_DIR/tks"
STAGED_INSTALL=""

echo "Installed tks v${VERSION} to ${INSTALL_DIR}/tks."
if ((DEFAULT_INSTALL)); then
  echo "Ready. Run: tks login"
else
  printf 'Run: %q login\n' "$INSTALL_DIR/tks"
fi

#!/usr/bin/env bash
set -euo pipefail

VERSION=""
TARGET=""
BINARY=""
OUTPUT_DIR=""
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: package-release.sh --version VERSION --target TARGET --binary PATH --output-dir DIR [--dry-run]

Packages one native tks executable as a deterministic versioned tar.gz and
appends its SHA-256 entry to SHA256SUMS.
EOF
}

while (($#)); do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --target) TARGET="$2"; shift 2 ;;
    --binary) BINARY="$2"; shift 2 ;;
    --output-dir) OUTPUT_DIR="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

VERSION="${VERSION#v}"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]] || { echo "Invalid version." >&2; exit 2; }
case "$TARGET" in
  x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|x86_64-apple-darwin|aarch64-apple-darwin|aarch64-linux-android|x86_64-linux-android) ;;
  *) echo "Unsupported target: $TARGET" >&2; exit 2 ;;
esac
[[ -n "$BINARY" && -n "$OUTPUT_DIR" ]] || { echo "--binary and --output-dir are required." >&2; exit 2; }

ASSET="tks-v${VERSION}-${TARGET}.tar.gz"
if ((DRY_RUN)); then
  printf 'Version: v%s\nTarget: %s\nArchive: %s/%s\n' "$VERSION" "$TARGET" "$OUTPUT_DIR" "$ASSET"
  exit 0
fi

[[ -f "$BINARY" && -x "$BINARY" ]] || { echo "--binary must name an executable file." >&2; exit 1; }
mkdir -p "$OUTPUT_DIR"
STAGE="$(mktemp -d "$OUTPUT_DIR/.tks-pkg.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

cp "$BINARY" "$STAGE/tks"
chmod 0755 "$STAGE/tks"
if tar --version 2>/dev/null | grep -q "GNU tar"; then
  tar --numeric-owner --owner=0 --group=0 -czf "$STAGE/$ASSET" -C "$STAGE" tks
else
  tar --uid 0 --gid 0 --numeric-owner -czf "$STAGE/$ASSET" -C "$STAGE" tks
fi

if command -v sha256sum >/dev/null 2>&1; then
  DIGEST="$(sha256sum "$STAGE/$ASSET" | awk '{print $1}')"
else
  DIGEST="$(shasum -a 256 "$STAGE/$ASSET" | awk '{print $1}')"
fi

mv -f "$STAGE/$ASSET" "$OUTPUT_DIR/$ASSET"
touch "$OUTPUT_DIR/SHA256SUMS"
grep -v "  ${ASSET}\$" "$OUTPUT_DIR/SHA256SUMS" > "$STAGE/SHA256SUMS.tmp" || true
printf '%s  %s\n' "$DIGEST" "$ASSET" >> "$STAGE/SHA256SUMS.tmp"
mv -f "$STAGE/SHA256SUMS.tmp" "$OUTPUT_DIR/SHA256SUMS"
echo "Packaged $ASSET ($DIGEST)"

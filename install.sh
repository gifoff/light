#!/bin/sh
# light installer (POSIX sh; Git Bash / Linux / macOS).
# Signature verification contract (fail-closed, no unsigned fallback):
#   ssh-keygen -Y verify -f <allowed_signers> -I light-release -n light-release -s SHA256SUMS.sig < SHA256SUMS
# Overrides via environment: LIGHT_REPO_URL, LIGHT_VERSION, LIGHT_INSTALL_DIR,
# LIGHT_TARGET, LIGHT_ALLOWED_SIGNERS.
set -eu

fail() {
    echo "Install failed: $1. $2. Action: $3" >&2
    exit 1
}

REPO_URL="${LIGHT_REPO_URL:-https://github.com/gifoff/light}"
VERSION="${LIGHT_VERSION:-latest}"
TARGET="${LIGHT_TARGET:-}"
INSTALL_DIR="${LIGHT_INSTALL_DIR:-$HOME/.local/bin}"
ALLOWED_SIGNERS="${LIGHT_ALLOWED_SIGNERS:-}"

case "$REPO_URL" in */) REPO_URL=${REPO_URL%/};; esac

detect_target() {
    os=$(uname -s 2>/dev/null || echo "")
    arch=$(uname -m 2>/dev/null || echo "")
    case "$os" in
        Linux)
            case "$arch" in
                x86_64) echo "x86_64-unknown-linux-gnu" ;;
                aarch64|arm64) echo "aarch64-unknown-linux-gnu" ;;
                *) fail "Unknown Linux architecture '$arch'" "Target detection failed" "Set LIGHT_TARGET to a supported target" ;;
            esac ;;
        Darwin)
            case "$arch" in
                x86_64) echo "x86_64-apple-darwin" ;;
                arm64|aarch64) echo "aarch64-apple-darwin" ;;
                *) fail "Unknown macOS architecture '$arch'" "Target detection failed" "Set LIGHT_TARGET to a supported target" ;;
            esac ;;
        *) fail "Unknown OS '$os'" "Target detection failed" "Set LIGHT_TARGET to a supported target" ;;
    esac
}

if [ -z "$TARGET" ]; then TARGET=$(detect_target); fi
case "$TARGET" in
    x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|x86_64-unknown-linux-musl|aarch64-unknown-linux-musl|x86_64-pc-windows-msvc|aarch64-pc-windows-msvc|x86_64-apple-darwin|aarch64-apple-darwin) ;;
    *) fail "Unknown target '$TARGET'" "Not a supported target" "Use one of: x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu, x86_64-unknown-linux-musl, aarch64-unknown-linux-musl, x86_64-pc-windows-msvc, aarch64-pc-windows-msvc, x86_64-apple-darwin, aarch64-apple-darwin" ;;
esac
if [ "$VERSION" != "latest" ]; then
    if ! printf '%s' "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'; then
        fail "Invalid version '$VERSION'" "Expected x.y.z, x.y.z-<prerelease> or latest" "Set LIGHT_VERSION to x.y.z, x.y.z-<prerelease> or latest"
    fi
fi
command -v ssh-keygen >/dev/null 2>&1 || fail "ssh-keygen not found" "Signature verification requires ssh-keygen" "Install OpenSSH and retry (no unsigned fallback)"
if command -v python3 >/dev/null 2>&1; then PY=python3; elif command -v python >/dev/null 2>&1; then PY=python; else fail "python3/python not found" "Manifest parsing and zip extraction need python" "Install python and retry"; fi

if [ "$VERSION" = "latest" ]; then
    BASE="$REPO_URL/releases/latest/download"
else
    BASE="$REPO_URL/releases/download/v$VERSION"
fi

TMP_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/light-install.XXXXXX") || fail "Temp dir creation failed" "mktemp failed" "Check TMPDIR"
cleanup() { rm -rf "$TMP_ROOT"; }
trap cleanup EXIT INT TERM HUP

download() {
    url=$1; dest=$2
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL -o "$dest" "$url" || fail "Download failed: $url" "curl failed" "Check RepoUrl, version and network, then retry"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$dest" "$url" || fail "Download failed: $url" "wget failed" "Check RepoUrl, version and network, then retry"
    else
        fail "No downloader" "curl and wget are both missing" "Install curl or wget"
    fi
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
    else fail "No sha256 tool" "sha256sum and shasum are both missing" "Install sha256sum or shasum"; fi
}

for name in light-release.json SHA256SUMS SHA256SUMS.sig; do
    download "$BASE/$name" "$TMP_ROOT/$name"
done

if [ -n "$ALLOWED_SIGNERS" ]; then
    [ -f "$ALLOWED_SIGNERS" ] || fail "Allowed signers file not found: $ALLOWED_SIGNERS" "Signature verification requires it" "Check LIGHT_ALLOWED_SIGNERS"
    ALLOWED_PATH=$ALLOWED_SIGNERS
else
    ALLOWED_PATH="$TMP_ROOT/allowed_signers"
    printf '%s\n' 'light-release ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMaMwYB1CNbv6++vTMrsKz3hM88XSWq08S/KJJCiUr/b' > "$ALLOWED_PATH"
fi

if ! ssh-keygen -Y verify -f "$ALLOWED_PATH" -I light-release -n light-release -s "$TMP_ROOT/SHA256SUMS.sig" < "$TMP_ROOT/SHA256SUMS"; then
    fail "Signature verification failed" "ssh-keygen verify failed" "Do not trust this release; check the signature/allowed signers"
fi

# Parse SHA256SUMS into pairs.
MANIFEST_HASH=$(sha256_of "$TMP_ROOT/light-release.json")
FOUND=""
while IFS= read -r line; do
    [ -n "$line" ] || continue
    h=$(printf '%s' "$line" | awk '{print $1}')
    f=$(printf '%s' "$line" | awk '{print $2}')
    if [ "$f" = "light-release.json" ]; then FOUND=$h; fi
done < "$TMP_ROOT/SHA256SUMS"
[ "$FOUND" = "$MANIFEST_HASH" ] || fail "Manifest checksum mismatch" "light-release.json hash does not match SHA256SUMS" "Re-download the release"

# Parse manifest with python3: prints version/archive/format/sha256/size (one per line).
MANIFEST_OUT=$("$PY" - "$TMP_ROOT/light-release.json" "$TARGET" "$VERSION" <<'PY'
import json, sys
with open(sys.argv[1]) as fh:
    m = json.load(fh)
if sys.argv[3] != "latest" and m.get("version") != sys.argv[3]:
    sys.exit(3)
for t in m.get("targets", []):
    if t.get("target") == sys.argv[2]:
        print(m.get("version", "")); print(t["archive"]); print(t["format"])
        print(t["sha256"].lower()); print(t["size"]); break
else:
    sys.exit(2)
PY
) || fail "Manifest parse failed" "Target '$TARGET' not in manifest or version mismatch" "Check the release manifest"
M_VERSION=$(printf '%s\n' "$MANIFEST_OUT" | sed -n '1p')
ARCHIVE=$(printf '%s\n' "$MANIFEST_OUT" | sed -n '2p')
FORMAT=$(printf '%s\n' "$MANIFEST_OUT" | sed -n '3p')
EXPECTED_SHA=$(printf '%s\n' "$MANIFEST_OUT" | sed -n '4p')
EXPECTED_SIZE=$(printf '%s\n' "$MANIFEST_OUT" | sed -n '5p')

# Verify manifest entry against SHA256SUMS.
SUM_SHA=$(awk -v f="$ARCHIVE" '$2 == f {print $1}' "$TMP_ROOT/SHA256SUMS")
[ "$SUM_SHA" = "$EXPECTED_SHA" ] || fail "Archive checksum entry mismatch" "Manifest sha256 for $ARCHIVE does not match SHA256SUMS" "Re-download the release"

download "$BASE/$ARCHIVE" "$TMP_ROOT/$ARCHIVE"
ACTUAL_SHA=$(sha256_of "$TMP_ROOT/$ARCHIVE")
[ "$ACTUAL_SHA" = "$EXPECTED_SHA" ] || fail "Archive checksum mismatch" "Expected $EXPECTED_SHA, got $ACTUAL_SHA" "Re-download the archive"
ACTUAL_SIZE=$(wc -c < "$TMP_ROOT/$ARCHIVE" | tr -d ' ')
[ "$ACTUAL_SIZE" = "$EXPECTED_SIZE" ] || fail "Archive size mismatch" "Expected $EXPECTED_SIZE bytes" "Re-download the archive"

EXTRACT_DIR="$TMP_ROOT/extract"
mkdir -p "$EXTRACT_DIR"
case "$FORMAT" in
    tar.gz)
        tar -xzf "$TMP_ROOT/$ARCHIVE" -C "$EXTRACT_DIR" || fail "Archive extraction failed" "tar failed" "Re-download the archive" ;;
    zip)
        if command -v unzip >/dev/null 2>&1; then
            unzip -q -o "$TMP_ROOT/$ARCHIVE" -d "$EXTRACT_DIR" || fail "Archive extraction failed" "unzip failed" "Re-download the archive"
        else
            "$PY" -m zipfile -e "$TMP_ROOT/$ARCHIVE" "$EXTRACT_DIR" || fail "Archive extraction failed" "python zipfile failed" "Re-download the archive"
        fi ;;
    *) fail "Unknown archive format '$FORMAT'" "Only zip and tar.gz are supported" "Re-download the release" ;;
esac

case "$TARGET" in *windows*) BINARY_NAME=light.exe ;; *) BINARY_NAME=light ;; esac
SRC="$EXTRACT_DIR/$BINARY_NAME"
[ -f "$SRC" ] || fail "Binary '$BINARY_NAME' not in archive" "Archive layout is unexpected" "Re-download the archive"
SRC_HASH=$(sha256_of "$SRC")
mkdir -p "$INSTALL_DIR"
DEST="$INSTALL_DIR/$BINARY_NAME"
if [ -f "$DEST" ]; then
    EXISTING_HASH=$(sha256_of "$DEST")
    if [ "$EXISTING_HASH" = "$SRC_HASH" ]; then
        echo "Already up-to-date: $DEST ($M_VERSION)"
        exit 0
    fi
fi
TMP_DEST="$INSTALL_DIR/.light.tmp-$$"
cp "$SRC" "$TMP_DEST" || fail "Install copy failed" "cp failed" "Check InstallDir permissions"
mv -f "$TMP_DEST" "$DEST" || fail "Atomic move failed" "mv failed" "Check InstallDir permissions"
echo "Installed light $M_VERSION to $DEST"

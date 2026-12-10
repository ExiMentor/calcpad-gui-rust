#!/usr/bin/env bash
# Reproducible local release build of the Linux x86_64 AppImage:
#
#   scripts/build-appimage.sh            -> dist/CalcpadEng-<version>-linux-x86_64.AppImage
#
# The AppImage contains the GUI, the self-contained CalcpadCE engine (no .NET
# runtime needed), the SkiaSharp native library, report templates and all
# licences/notices. It does not contain Georgia Pro fonts, example collections
# or wkhtmltopdf.
#
# Reproducibility: engine from the pinned submodule with the SDK pinned in its
# global.json; GUI built with `--locked` in a container pinned by digest
# (Ubuntu 22.04, glibc 2.35) with the Rust version from rust-toolchain.toml;
# AppImage tools pinned by version and SHA-256; timestamps from the commit date.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APPIMAGETOOL_VERSION=1.9.1
APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_VERSION=20251108
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
CARGO_ABOUT_VERSION=0.9.3

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
RUST_VERSION="$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)"
RID=linux-x64
ARCH=x86_64
OUT_NAME="CalcpadEng-$VERSION-linux-$ARCH.AppImage"
TOOLS="${XDG_CACHE_HOME:-$HOME/.cache}/calcpad-gui/tools"
BUILD="$ROOT/build"
APPDIR="$BUILD/AppDir"
DIST="$ROOT/dist"
IMAGE="calcpadce-gui-build:jammy-$RUST_VERSION"

export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
export LC_ALL=C TZ=UTC

if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "warning: working tree has uncommitted changes - this build is not reproducible from a commit" >&2
fi

fetch() { # url sha256 destination
    if [ ! -f "$3" ] || ! echo "$2  $3" | sha256sum -c --quiet - 2>/dev/null; then
        mkdir -p "$(dirname "$3")"
        curl -fsSL "$1" -o "$3.partial"
        echo "$2  $3.partial" | sha256sum -c --quiet - || { echo "error: checksum mismatch for $1" >&2; exit 1; }
        mv "$3.partial" "$3"
    fi
    chmod +x "$3"
}

echo "==> CalcpadEng $VERSION ($ARCH), SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH"

echo "==> Engine"
scripts/build-engine.sh "$RID"
ENGINE="$BUILD/engine/$RID"

echo "==> GUI (container $IMAGE)"
docker build -q -t "$IMAGE" --build-arg RUST_VERSION="$RUST_VERSION" packaging/linux >/dev/null
mkdir -p "$HOME/.cargo/registry" "$BUILD/target-jammy"
docker run --rm \
    -u "$(id -u):$(id -g)" \
    -e HOME=/tmp -e CARGO_TARGET_DIR=/src/build/target-jammy -e SOURCE_DATE_EPOCH \
    -v "$ROOT:/src" -v "$HOME/.cargo/registry:/opt/cargo/registry" \
    -w /src "$IMAGE" \
    cargo build --release --locked --bin calcpad-gui
GUI_BIN="$BUILD/target-jammy/release/calcpad-gui"

echo "==> Licence notices"
CARGO_ABOUT="$TOOLS/cargo-about-$CARGO_ABOUT_VERSION/bin/cargo-about"
if [ ! -x "$CARGO_ABOUT" ]; then
    cargo install cargo-about --locked --features cli --version "$CARGO_ABOUT_VERSION" --root "$TOOLS/cargo-about-$CARGO_ABOUT_VERSION"
fi
mkdir -p "$BUILD/licenses"
"$CARGO_ABOUT" generate --locked -c packaging/about.toml packaging/about.hbs -o "$BUILD/licenses/THIRD-PARTY-NOTICES-GUI.txt"

echo "==> AppDir"
rm -rf "$APPDIR"
LIB="$APPDIR/usr/lib/calcpadeng"
mkdir -p "$LIB/licenses" "$LIB/symbolic" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons"
install -m 755 "$GUI_BIN" "$LIB/calcpad-eng"
cp -a "$ENGINE" "$LIB/engine"
install -m 644 symbolic/calcpad_symbolic.py "$LIB/symbolic/calcpad_symbolic.py"
install -m 644 LICENSE "$LIB/licenses/LICENSE-CalcpadEng.txt"
install -m 644 "$BUILD/licenses/THIRD-PARTY-NOTICES-GUI.txt" "$LIB/licenses/THIRD-PARTY-NOTICES-GUI.txt"
install -m 644 "$ENGINE/LICENSE" "$LIB/licenses/LICENSE-CalcpadCE-engine.txt"
install -m 644 packaging/linux/LICENSES-README.txt "$LIB/licenses/README.txt"
install -m 755 packaging/linux/AppRun "$APPDIR/AppRun"
install -m 644 packaging/calcpadeng.desktop "$APPDIR/calcpad-eng.desktop"
install -m 644 packaging/calcpadeng.desktop "$APPDIR/usr/share/applications/calcpad-eng.desktop"
install -m 644 assets/calcpadeng-logo.png "$APPDIR/calcpad-eng.png"
cp -r assets/icons/hicolor "$APPDIR/usr/share/icons/hicolor"
ln -s calcpad-eng.png "$APPDIR/.DirIcon"

# Forbidden content must never end up in a release.
if find "$APPDIR" -iname '*georgia*' -o -iname 'wkhtmltopdf*' -o -iname 'Examples' | grep -q .; then
    echo "error: forbidden files in AppDir" >&2
    exit 1
fi

# Deterministic metadata: fixed timestamps and permissions.
find "$APPDIR" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
chmod -R u+rwX,go+rX,go-w "$APPDIR"

echo "==> AppImage"
APPIMAGETOOL="$TOOLS/appimagetool-$APPIMAGETOOL_VERSION-x86_64.AppImage"
RUNTIME="$TOOLS/type2-runtime-$RUNTIME_VERSION-x86_64"
fetch "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-x86_64.AppImage" "$APPIMAGETOOL_SHA256" "$APPIMAGETOOL"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$RUNTIME_VERSION/runtime-x86_64" "$RUNTIME_SHA256" "$RUNTIME"

mkdir -p "$DIST"
rm -f "$DIST/$OUT_NAME" "$DIST/$OUT_NAME.sha256"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" VERSION="$VERSION" "$APPIMAGETOOL" \
    --no-appstream --runtime-file "$RUNTIME" --comp zstd \
    "$APPDIR" "$DIST/$OUT_NAME" >"$BUILD/appimagetool.log" 2>&1 || { cat "$BUILD/appimagetool.log" >&2; exit 1; }
chmod 755 "$DIST/$OUT_NAME"
(cd "$DIST" && sha256sum "$OUT_NAME" > "$OUT_NAME.sha256")

echo "==> Done"
ls -l "$DIST/$OUT_NAME"
cat "$DIST/$OUT_NAME.sha256"

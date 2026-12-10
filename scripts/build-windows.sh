#!/usr/bin/env bash
# Windows x64 release, cross-built on Linux:
#
#   scripts/build-windows.sh   -> dist/CalcpadEng-<version>-windows-x64-portable.zip
#
# The CalcpadCE engine is published self-contained for win-x64 (scripts/build-engine.sh),
# CalcpadEng is compiled for x86_64-pc-windows-gnu with MinGW-w64 in a pinned container.
# The same files are built on a Windows runner by .github/workflows/release.yml.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
fail() { echo "error: $*" >&2; exit 1; }

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
RUST_VERSION="$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)"
BUILD="$ROOT/build"
DIST="$ROOT/dist"
TARGET=x86_64-pc-windows-gnu
IMAGE="calcpadeng-win-build:jammy-$RUST_VERSION"
CARGO_ABOUT_VERSION=0.9.3
TOOLS="${XDG_CACHE_HOME:-$HOME/.cache}/calcpad-gui/tools"
NAME="CalcpadEng-$VERSION-windows-x64-portable"

echo "==> CalcpadEng $VERSION (Windows x64)"
echo "==> Engine (win-x64)"
scripts/build-engine.sh win-x64
ENGINE="$BUILD/engine/win-x64"
[ -f "$ENGINE/Cli.exe" ] || fail "engine was not built"

echo "==> GUI (release, $TARGET, container $IMAGE)"
docker build -q -t "$IMAGE" --build-arg RUST_VERSION="$RUST_VERSION" -f packaging/windows/Dockerfile packaging/windows >/dev/null
mkdir -p "$HOME/.cargo/registry" "$BUILD/target-win"
docker run --rm \
    -u "$(id -u):$(id -g)" \
    -e HOME=/tmp -e CARGO_TARGET_DIR=/src/build/target-win \
    -e CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
    -e RUSTFLAGS="-C target-feature=+crt-static" \
    -v "$ROOT:/src" -v "$HOME/.cargo/registry:/opt/cargo/registry" \
    -w /src "$IMAGE" \
    cargo build --release --locked --target "$TARGET" --bin calcpad-gui
GUI_BIN="$BUILD/target-win/$TARGET/release/calcpad-gui.exe"
[ -f "$GUI_BIN" ] || fail "GUI was not built"
file -b "$GUI_BIN" | grep -q "PE32+ executable (GUI) x86-64" || fail "not a Windows x64 GUI program: $(file -b "$GUI_BIN")"

echo "==> Third-party notices"
CARGO_ABOUT="$TOOLS/cargo-about-$CARGO_ABOUT_VERSION/bin/cargo-about"
[ -x "$CARGO_ABOUT" ] || cargo install cargo-about --locked --features cli --version "$CARGO_ABOUT_VERSION" --root "$TOOLS/cargo-about-$CARGO_ABOUT_VERSION"
mkdir -p "$BUILD/licenses-win"
"$CARGO_ABOUT" generate --locked -c packaging/windows/about.toml packaging/about.hbs -o "$BUILD/licenses-win/THIRD-PARTY-NOTICES-GUI.txt"

echo "==> Portable folder"
D="$BUILD/windows/CalcpadEng"
rm -rf "$BUILD/windows"
mkdir -p "$D/licenses" "$D/symbolic" "$D/data"
cp "$GUI_BIN" "$D/calcpad-eng.exe"
cp -r "$ENGINE" "$D/engine"
cp symbolic/calcpad_symbolic.py "$D/symbolic/"
cp LICENSE "$D/licenses/LICENSE-CalcpadEng.txt"
cp "$BUILD/licenses-win/THIRD-PARTY-NOTICES-GUI.txt" "$D/licenses/"
cp "$ENGINE/LICENSE" "$D/licenses/LICENSE-CalcpadCE-engine.txt"
cp packaging/linux/LICENSES-README.txt "$D/licenses/README.txt"
sed 's/$/\r/' packaging/windows/README-portable.txt > "$D/README.txt"
cp README.md "$D/README.md"
printf 'Portable mode: settings and own formulas are stored here.\r\n' > "$D/data/README.txt"

echo "==> ZIP"
mkdir -p "$DIST"
rm -f "$DIST/$NAME.zip"
(cd "$BUILD/windows" && zip -qr9X "$DIST/$NAME.zip" CalcpadEng)
(cd "$DIST" && sha256sum "$NAME.zip" > "$NAME.zip.sha256")
ls -l "$DIST/$NAME.zip"
cat "$DIST/$NAME.zip.sha256"

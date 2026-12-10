#!/usr/bin/env bash
# Debian package for Linux x86_64 (Ubuntu 22.04+, Debian 12+, Linux Mint 21+):
#
#   scripts/build-deb.sh                 -> dist/calcpad-eng_<version>_amd64.deb
#
# CalcpadEng (5.5+, formerly "CalcpadCE GUI", package calcpad-gui). The package
# replaces the earlier calcpad-gui packages, so it installs as an upgrade over them:
#   package name   calcpad-eng (Replaces/Breaks/Provides calcpad-gui)
#   command        /usr/bin/calcpad-eng (and /usr/bin/calcpad-gui for old launchers and scripts)
#   launcher       /usr/share/applications/org.community.calcpadeng.linuxgui.desktop
#   icon           /usr/share/icons/hicolor/<size>/apps/calcpad-eng.png (+ scalable SVG)
#   settings       ~/.config/calcpad-gui/settings.json (kept: same place, never touched by the package)
#
# Contents: the release GUI binary (built exactly like the AppImage's, in the
# pinned Ubuntu 22.04 container with --locked), the self-contained CalcpadCE
# engine from scripts/build-engine.sh (no .NET runtime needed), and all licences.
#
#   /usr/bin/calcpad-eng                       GUI
#   /usr/lib/calcpadeng/engine/                engine (found by the GUI as <prefix>/lib/calcpadeng/engine)
#   /usr/lib/calcpadeng/symbolic/              symbolic algebra service (Python, SymPy)
#   /usr/lib/calcpadeng/licenses/              GUI licence, Rust notices, engine licence
#   /usr/share/doc/calcpad-eng/                copyright, README, changelog
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CARGO_ABOUT_VERSION=0.9.3
PACKAGE=calcpad-eng
DESKTOP_ID=org.community.calcpadeng.linuxgui.desktop
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
RUST_VERSION="$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)"
RID=linux-x64
DEB_ARCH=amd64
TOOLS="${XDG_CACHE_HOME:-$HOME/.cache}/calcpad-gui/tools"
BUILD="$ROOT/build"
PKG="$BUILD/deb/${PACKAGE}_${VERSION}_${DEB_ARCH}"
DIST="$ROOT/dist"
DEB="$DIST/${PACKAGE}_${VERSION}_${DEB_ARCH}.deb"
IMAGE="calcpadce-gui-build:jammy-$RUST_VERSION"

fail() { echo "error: $*" >&2; exit 1; }

[ -n "$VERSION" ] || fail "no version in Cargo.toml"
for tool in docker dpkg-deb git python3 file; do
    command -v "$tool" >/dev/null 2>&1 || fail "required command not found: $tool"
done

export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
export LC_ALL=C TZ=UTC
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "warning: working tree has uncommitted changes - this build is not reproducible from a commit" >&2
fi

echo "==> CalcpadEng $VERSION ($DEB_ARCH .deb), SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH"

echo "==> Engine"
scripts/build-engine.sh "$RID"
ENGINE="$BUILD/engine/$RID"
[ -x "$ENGINE/Cli" ] || fail "engine was not built: $ENGINE/Cli"

echo "==> GUI (release, container $IMAGE)"
docker build -q -t "$IMAGE" --build-arg RUST_VERSION="$RUST_VERSION" packaging/linux >/dev/null
mkdir -p "$HOME/.cargo/registry" "$BUILD/target-jammy"
docker run --rm \
    -u "$(id -u):$(id -g)" \
    -e HOME=/tmp -e CARGO_TARGET_DIR=/src/build/target-jammy -e SOURCE_DATE_EPOCH \
    -v "$ROOT:/src" -v "$HOME/.cargo/registry:/opt/cargo/registry" \
    -w /src "$IMAGE" \
    cargo build --release --locked --bin calcpad-gui
GUI_BIN="$BUILD/target-jammy/release/calcpad-gui"
[ -x "$GUI_BIN" ] || fail "GUI binary was not built"

echo "==> Licence notices"
CARGO_ABOUT="$TOOLS/cargo-about-$CARGO_ABOUT_VERSION/bin/cargo-about"
if [ ! -x "$CARGO_ABOUT" ]; then
    cargo install cargo-about --locked --features cli --version "$CARGO_ABOUT_VERSION" --root "$TOOLS/cargo-about-$CARGO_ABOUT_VERSION"
fi
mkdir -p "$BUILD/licenses"
"$CARGO_ABOUT" generate --locked -c packaging/about.toml packaging/about.hbs -o "$BUILD/licenses/THIRD-PARTY-NOTICES-GUI.txt"

echo "==> Package tree"
rm -rf "$PKG"
LIB="$PKG/usr/lib/calcpadeng"
DOC="$PKG/usr/share/doc/$PACKAGE"
install -d "$PKG/DEBIAN" "$PKG/usr/bin" "$LIB/licenses" "$DOC" \
    "$PKG/usr/share/applications" "$PKG/usr/share/icons"
install -m 755 "$GUI_BIN" "$PKG/usr/bin/calcpad-eng"
ln -s calcpad-eng "$PKG/usr/bin/calcpad-gui"
cp -a "$ENGINE" "$LIB/engine"
install -d "$LIB/symbolic"
install -m 644 symbolic/calcpad_symbolic.py "$LIB/symbolic/calcpad_symbolic.py"
install -m 644 LICENSE "$LIB/licenses/LICENSE-CalcpadEng.txt"
install -m 644 "$BUILD/licenses/THIRD-PARTY-NOTICES-GUI.txt" "$LIB/licenses/THIRD-PARTY-NOTICES-GUI.txt"
install -m 644 "$ENGINE/LICENSE" "$LIB/licenses/LICENSE-CalcpadCE-engine.txt"
install -m 644 packaging/linux/LICENSES-README.txt "$LIB/licenses/README.txt"
install -m 644 packaging/calcpadeng.desktop "$PKG/usr/share/applications/$DESKTOP_ID"
cp -r assets/icons/hicolor "$PKG/usr/share/icons/hicolor"
install -m 644 LICENSE "$DOC/copyright"
install -m 644 README.md "$DOC/README.md"
gzip -9n -c packaging/deb/changelog > "$DOC/changelog.gz"

# Forbidden content must never end up in a release.
if find "$PKG" -iname '*georgia*' -o -iname 'wkhtmltopdf*' -o -iname 'Examples' | grep -q .; then
    fail "forbidden files in the package tree"
fi
find "$PKG" -name '*.pdb' -delete

INSTALLED_SIZE="$(du -sk --apparent-size "$PKG/usr" | awk '{print $1}')"

# Run-time libraries: the GUI links only libc/libgcc/libm and opens the window
# system libraries (OpenGL/EGL, X11 or Wayland, xkbcommon) at start-up; the
# engine needs libstdc++ and, for plots, fontconfig/freetype.
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: $PACKAGE
Version: $VERSION
Section: science
Priority: optional
Architecture: $DEB_ARCH
Installed-Size: $INSTALLED_SIZE
Maintainer: ExiMentor <steffen.scholle@eximentor.com>
Replaces: calcpad-gui (<< 5.5)
Breaks: calcpad-gui (<< 5.5)
Provides: calcpad-gui
Depends: libc6 (>= 2.35), libgcc-s1, libstdc++6, libfontconfig1, libgl1, libegl1, libxkbcommon0, libx11-6, libxcursor1, libxi6, libxrandr2, python3, python3-sympy
Recommends: libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libwayland-cursor0, xdg-desktop-portal
Suggests: chromium | google-chrome-stable | microsoft-edge-stable | brave-browser | libreoffice-writer
Homepage: https://github.com/ExiMentor/calcpad-gui-rust
Description: CalcpadEng - engineering calculations with the CalcpadCE engine
 CalcpadEng (formerly CalcpadCE GUI) is a fast native (Rust) desktop application for editing,
 calculating and exporting Calcpad worksheets, with syntax highlighting,
 a live calculation report, input forms, a symbol keyboard,
 global variables with BOM import, symbolic algebra (#solve, #algebra
 blocks, via SymPy), an electrical engineering formula library and
 PDF/HTML/Word export. PDF export uses an installed Chromium-based browser
 or LibreOffice.
 .
 The package includes the CalcpadCE calculation engine as a self-contained
 program; no .NET runtime is needed. It replaces the earlier GTK/Python
 version of calcpad-gui and the calcpad-gui package, keeps its settings
 and opens the same .cpd worksheets.
CONTROL

cat > "$PKG/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
fi

exit 0
POSTINST

cat > "$PKG/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
fi

exit 0
POSTRM

chmod 0755 "$PKG/DEBIAN/postinst" "$PKG/DEBIAN/postrm"

# Deterministic metadata: fixed timestamps and permissions.
chmod -R u+rwX,go+rX,go-w "$PKG"
find "$PKG" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +

echo "==> .deb"
mkdir -p "$DIST"
rm -f "$DEB" "$DEB.sha256"
dpkg-deb --root-owner-group -Zxz --build "$PKG" "$DEB" >/dev/null
(cd "$DIST" && sha256sum "$(basename "$DEB")" > "$(basename "$DEB").sha256")

echo "==> Checks"
CHECK="$BUILD/deb/check"
rm -rf "$CHECK"
mkdir -p "$CHECK"
dpkg-deb -x "$DEB" "$CHECK"
[ "$(dpkg-deb -f "$DEB" Package)" = "$PACKAGE" ] || fail "wrong package name"
[ "$(dpkg-deb -f "$DEB" Version)" = "$VERSION" ] || fail "wrong version"
[ "$(dpkg-deb -f "$DEB" Architecture)" = "$DEB_ARCH" ] || fail "wrong architecture"
[ -x "$CHECK/usr/bin/calcpad-eng" ] || fail "GUI missing"
[ -L "$CHECK/usr/bin/calcpad-gui" ] || fail "compatibility command calcpad-gui missing"
file -b "$CHECK/usr/bin/calcpad-eng" | grep -q "x86-64" || fail "GUI is not an x86-64 program"
if file -b "$CHECK/usr/bin/calcpad-eng" | grep -q -e "with debug_info" -e "not stripped"; then fail "GUI is not a stripped release build"; fi
"$CHECK/usr/bin/calcpad-eng" --version | grep -q "CalcpadEng $VERSION" || fail "GUI does not report CalcpadEng $VERSION"
[ -x "$CHECK/usr/lib/calcpadeng/engine/Cli" ] || fail "engine missing"
[ -f "$CHECK/usr/lib/calcpadeng/symbolic/calcpad_symbolic.py" ] || fail "symbolic service missing"
[ -f "$CHECK/usr/share/applications/$DESKTOP_ID" ] || fail "launcher missing"
for s in 16 24 32 48 64 128 256 512; do
    [ -f "$CHECK/usr/share/icons/hicolor/${s}x${s}/apps/calcpad-eng.png" ] || fail "icon ${s}px missing"
done
[ -f "$CHECK/usr/share/icons/hicolor/scalable/apps/calcpad-eng.svg" ] || fail "scalable icon missing"

echo "==> Done"
dpkg-deb -f "$DEB" Package Version Architecture
ls -l "$DEB"
cat "$DEB.sha256"

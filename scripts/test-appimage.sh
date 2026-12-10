#!/usr/bin/env bash
# Smoke tests for the released AppImage itself (not the individual binaries).
#
#   scripts/test-appimage.sh [path/to/CalcpadEng-*-linux-x86_64.AppImage]
#
# Every check runs the AppImage inside a bubblewrap sandbox in which
#   - no .NET runtime/SDK is visible (system and user installations hidden),
#   - no external CalcpadCE engine is visible (~/.local/share/CalcpadCE etc.),
#   - HOME is an empty temporary folder (no user settings), CALCPAD_CLI is unset.
# FUSE mounts are not possible inside the sandbox, so the AppImage is started with
# --appimage-extract-and-run there; one extra check runs it normally (FUSE).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
APPIMAGE="$(readlink -f "${1:-$ROOT/dist/CalcpadEng-$VERSION-linux-x86_64.AppImage}")"
[ -x "$APPIMAGE" ] || { echo "error: $APPIMAGE not found" >&2; exit 1; }
command -v bwrap >/dev/null || { echo "error: bubblewrap (bwrap) is required" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/home" "$WORK/empty"
PASS=0
FAIL=0
ok()   { PASS=$((PASS + 1)); echo "  PASS  $1"; }
bad()  { FAIL=$((FAIL + 1)); echo "  FAIL  $1"; [ -n "${2:-}" ] && sed 's/^/        /' "$2" | head -n 30; return 0; }

# Hide every place a .NET runtime or a CalcpadCE engine could come from.
HIDE=()
for d in /usr/lib/dotnet /usr/share/dotnet /usr/local/share/dotnet /opt/dotnet /usr/share/CalcpadCE \
         /usr/lib/calcpadce /opt/CalcpadCE "$HOME/.dotnet" "$HOME/.local/share/CalcpadCE" "$HOME/CalcpadCE" \
         "$HOME/.cache/calcpad-gui" "$HOME/.nuget"; do
    [ -e "$d" ] && HIDE+=(--tmpfs "$d")
done
# Regular files are covered by an empty file; links into hidden folders dangle.
: > "$WORK/empty-file"
for f in /usr/bin/dotnet /usr/local/bin/dotnet; do
    if [ -f "$f" ] && [ ! -L "$f" ]; then HIDE+=(--ro-bind "$WORK/empty-file" "$f"); fi
done
[ -d /etc/dotnet ] && HIDE+=(--tmpfs /etc/dotnet)

sandbox() {
    bwrap --dev-bind / / "${HIDE[@]}" \
        --bind "$WORK" "$WORK" \
        --setenv HOME "$WORK/home" \
        --setenv XDG_CONFIG_HOME "$WORK/home/.config" \
        --setenv XDG_DATA_HOME "$WORK/home/.local/share" \
        --setenv XDG_CACHE_HOME "$WORK/home/.cache" \
        --setenv TMPDIR "$WORK" \
        --setenv APPIMAGE_EXTRACT_AND_RUN 1 \
        --setenv PATH /usr/local/bin:/usr/bin:/bin \
        --unsetenv CALCPAD_CLI --unsetenv DOTNET_ROOT --unsetenv DOTNET_HOST_PATH \
        --chdir "$WORK" \
        "$@"
}

echo "AppImage: $APPIMAGE ($(du -h "$APPIMAGE" | cut -f1))"
echo "Checks:"

# 1. The sandbox really has no .NET and no external engine.
if sandbox sh -c '! dotnet --info >/dev/null 2>&1 && [ ! -e /usr/lib/dotnet/dotnet ] && [ ! -e /usr/share/dotnet/dotnet ] && [ -z "$(ls -A "$HOME")" ] && [ -z "${CALCPAD_CLI:-}" ]' ; then
    ok "sandbox has no .NET runtime, no external CalcpadCE and no CALCPAD_CLI"
else
    bad "sandbox still exposes .NET or an external engine"
fi

# 2. Version output.
if sandbox "$APPIMAGE" --version >"$WORK/version.txt" 2>&1 && grep -q "CalcpadEng $VERSION" "$WORK/version.txt"; then
    ok "--version prints CalcpadEng $VERSION"
else
    bad "--version" "$WORK/version.txt"
fi

# 3. Doctor: bundled engine detected, its version reported, simple/units/plot calculations work.
if sandbox "$APPIMAGE" --doctor >"$WORK/doctor.txt" 2>&1; then
    ok "--doctor exits successfully"
else
    bad "--doctor exit status" "$WORK/doctor.txt"
fi
grep -q "^Engine source: *Bundled" "$WORK/doctor.txt" && ok "bundled engine is detected" || bad "bundled engine is detected" "$WORK/doctor.txt"
grep -q "^Engine reports: *CalcpadCE CLI [0-9]" "$WORK/doctor.txt" && ok "doctor reports the engine version ($(sed -n 's/^Engine reports: *//p' "$WORK/doctor.txt"))" || bad "doctor reports the engine version" "$WORK/doctor.txt"
grep -q "^Engine build: .*commit [0-9a-f]\{40\}" "$WORK/doctor.txt" && ok "doctor reports the engine commit" || bad "doctor reports the engine commit" "$WORK/doctor.txt"
grep -q "^Simple calculation: *OK" "$WORK/doctor.txt" && ok "simple calculation works" || bad "simple calculation" "$WORK/doctor.txt"
grep -q "^Units: *OK" "$WORK/doctor.txt" && ok "calculation with units works" || bad "calculation with units" "$WORK/doctor.txt"
grep -q "^Plot: *OK" "$WORK/doctor.txt" && ok "plot calculation works" || bad "plot calculation" "$WORK/doctor.txt"

# 4. A stale external-engine path in the settings must not override the bundled engine.
mkdir -p "$WORK/home/.config/calcpad-gui"
printf '{"cli_path": "/nonexistent/Cli.dll", "engine_external": false}\n' > "$WORK/home/.config/calcpad-gui/settings.json"
if sandbox "$APPIMAGE" --doctor >"$WORK/doctor2.txt" 2>&1 && grep -q "^Engine source: *Bundled" "$WORK/doctor2.txt"; then
    ok "bundled engine is preferred over a stored external path"
else
    bad "bundled engine preferred over stored external path" "$WORK/doctor2.txt"
fi
rm -rf "$WORK/home/.config"

# 5. The application starts, draws its window and calculates with the bundled engine.
if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    cat > "$WORK/start.cpd" <<'EOF'
"Smoke test
U = 230 V
R = 47 Ω
I = U / R
$Plot{sin(x) @ x = 0 : 6}
EOF
    if sandbox timeout 120 "$APPIMAGE" --screenshot "$WORK/start.png" "$WORK/start.cpd" >"$WORK/start.txt" 2>&1 \
        && [ -s "$WORK/start.png" ] && grep -q "Engine: Bundled" "$WORK/start.txt" && grep -q "Status: OK" "$WORK/start.txt"; then
        ok "application starts, draws and calculates ($(grep -o 'Engine: .*' "$WORK/start.txt"))"
        [ -n "${KEEP_SCREENSHOT:-}" ] && cp "$WORK/start.png" "$KEEP_SCREENSHOT"
    else
        bad "application start" "$WORK/start.txt"
    fi
else
    echo "  SKIP  application start (no display)"
fi

# 6. Normal start through FUSE (outside the sandbox, as a user would start it).
if env -u APPIMAGE_EXTRACT_AND_RUN CALCPAD_CLI= "$APPIMAGE" --doctor >"$WORK/fuse.txt" 2>&1 && grep -q "^Engine source: *Bundled" "$WORK/fuse.txt"; then
    ok "starts normally via FUSE with the bundled engine"
else
    bad "normal FUSE start" "$WORK/fuse.txt"
fi

# 7. Contents: required parts present, forbidden parts absent.
(cd "$WORK" && "$APPIMAGE" --appimage-extract >/dev/null 2>&1)
LIB="$WORK/squashfs-root/usr/lib/calcpadeng"
missing=""
for f in calcpad-eng symbolic/calcpad_symbolic.py engine/Cli engine/libSkiaSharp.so engine/Settings.xml engine/doc/template.html \
         engine/VERSION engine/LICENSE engine/doc/THIRD-PARTY-NOTICES.txt \
         engine/dotnet-runtime/LICENSE.TXT engine/dotnet-runtime/THIRD-PARTY-NOTICES.TXT \
         licenses/LICENSE-CalcpadEng.txt licenses/THIRD-PARTY-NOTICES-GUI.txt \
         licenses/LICENSE-CalcpadCE-engine.txt licenses/README.txt; do
    [ -e "$LIB/$f" ] || missing="$missing $f"
done
[ -z "$missing" ] && ok "contains GUI, engine, SkiaSharp, templates, licences and notices" || bad "missing files:$missing"
forbidden="$(find "$WORK/squashfs-root" -iname '*georgia*' -o -iname 'wkhtmltopdf*' -o -iname 'Examples' -o -name '*.pdb' -o -name 'Cli.dll' | sed "s|$WORK/squashfs-root/||")"
[ -z "$forbidden" ] && ok "no Georgia Pro fonts, examples, wkhtmltopdf, debug symbols or framework-dependent engine" || bad "forbidden files: $forbidden"
if ldd "$LIB/engine/Cli" | grep -qi "icu\|hostfxr"; then bad "engine links ICU or a system .NET host"; else ok "engine needs no ICU and no system .NET host"; fi

echo
echo "Result: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]

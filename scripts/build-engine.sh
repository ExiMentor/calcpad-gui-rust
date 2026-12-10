#!/usr/bin/env bash
# Build the bundled CalcpadCE engine (Calcpad.Cli) from the pinned submodule as a
# self-contained, uncompressed single-file app: no .NET runtime and no ICU are
# needed on the user's machine.
#
#   scripts/build-engine.sh [RID]        (default RID: linux-x64)
#
# Output: build/engine/<RID>/
#   Cli, libSkiaSharp.so, Settings.xml, doc/ (report templates, help, licences),
#   LICENSE (third-party notices in doc/), dotnet-runtime/ (runtime licence + notices),
#   VERSION
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RID="${1:-linux-x64}"
ENGINE_SRC="$ROOT/engine/CalcpadCE"
OUT="$ROOT/build/engine/$RID"

[ -f "$ENGINE_SRC/Calcpad.Cli/Calcpad.Cli.csproj" ] || {
    echo "error: engine submodule missing - run: git submodule update --init" >&2
    exit 1
}

DOTNET="$("$ROOT/scripts/ensure-dotnet-sdk.sh")"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_SKIP_FIRST_TIME_EXPERIENCE=1
export DOTNET_CLI_UI_LANGUAGE=en

ENGINE_COMMIT="$(git -C "$ENGINE_SRC" rev-parse HEAD)"
ENGINE_VERSION="$(sed -n 's:.*<Version>\(.*\)</Version>.*:\1:p' "$ENGINE_SRC/Directory.Build.props" | head -n1)"
SDK_VERSION="$("$DOTNET" --version)"
DIRTY=""
if [ -n "$(git -C "$ENGINE_SRC" status --porcelain --untracked-files=no)" ]; then
    DIRTY="-dirty"
    echo "warning: engine submodule has uncommitted changes" >&2
fi

EMPTY="$ROOT/build/empty"
mkdir -p "$EMPTY"
rm -rf "$OUT"

# Windows: a normal folder (no single-file bundle), which also runs under Wine.
SINGLE_FILE=true
case "$RID" in win-*) SINGLE_FILE=false ;; esac

echo "Building CalcpadCE $ENGINE_VERSION ($ENGINE_COMMIT$DIRTY) for $RID with .NET SDK $SDK_VERSION ..."
# Examples and fonts are not shipped with the GUI: point their item globs at an
# empty folder so nothing is copied (no Georgia Pro, no example collection).
"$DOTNET" publish "$ENGINE_SRC/Calcpad.Cli/Calcpad.Cli.csproj" \
    -c Release -r "$RID" --self-contained true \
    -p:PublishSingleFile="$SINGLE_FILE" \
    -p:EnableCompressionInSingleFile=false \
    -p:InvariantGlobalization=true \
    -p:PredefinedCulturesOnly=false \
    -p:DebugType=none -p:DebugSymbols=false \
    -p:ContinuousIntegrationBuild=true -p:Deterministic=true \
    -p:SourceRevisionId="$ENGINE_COMMIT$DIRTY" \
    -p:IncludeSourceRevisionInInformationalVersion=true \
    -p:ExamplesContentDir="$EMPTY" \
    -p:FontsDir="$EMPTY/" \
    -o "$OUT" -nologo -v quiet

# Keep only what the GUI needs at run time.
rm -rf "$OUT/Examples" "$OUT/Fonts" "$OUT/Syntax" "$OUT/start.sh"
find "$OUT" -name '*.pdb' -delete

cp "$ENGINE_SRC/LICENSE" "$OUT/LICENSE"
[ -f "$OUT/doc/THIRD-PARTY-NOTICES.txt" ] || cp "$ENGINE_SRC/THIRD-PARTY-NOTICES.txt" "$OUT/doc/THIRD-PARTY-NOTICES.txt"

# Licence and third-party notices of the bundled .NET runtime. The runtime pack
# version actually used is read from the restore output.
RUNTIME_VERSION="$(python3 -c '
import json, sys
fw = json.load(open(sys.argv[1]))["project"]["frameworks"]
name = "microsoft.netcore.app.runtime." + sys.argv[2].lower()
for f in fw.values():
    for dep in f.get("downloadDependencies", []):
        if dep["name"].lower() == name:
            print(dep["version"].strip("[]").split(",")[0].strip())
            sys.exit(0)
' "$ENGINE_SRC/Calcpad.Cli/obj/project.assets.json" "$RID")"
PACK_DIR="${NUGET_PACKAGES:-$HOME/.nuget/packages}/microsoft.netcore.app.runtime.$RID/$RUNTIME_VERSION"
if [ -z "$RUNTIME_VERSION" ] || [ ! -d "$PACK_DIR" ]; then
    echo "error: .NET runtime pack not found" >&2
    exit 1
fi
mkdir -p "$OUT/dotnet-runtime"
cp "$PACK_DIR/LICENSE.TXT" "$PACK_DIR/THIRD-PARTY-NOTICES.TXT" "$OUT/dotnet-runtime/"

cat > "$OUT/VERSION" <<EOF
name=CalcpadCE CLI
version=$ENGINE_VERSION
commit=$ENGINE_COMMIT$DIRTY
rid=$RID
dotnet_sdk=$SDK_VERSION
dotnet_runtime=$RUNTIME_VERSION
EOF

# Sanity checks: nothing that must not be shipped, everything that must be.
EXE=""
case "$RID" in win-*) EXE=".exe" ;; esac
[ -f "$OUT/Cli$EXE" ] || { echo "error: Cli$EXE missing" >&2; exit 1; }
ls "$OUT"/libSkiaSharp.* >/dev/null 2>&1 || { echo "error: SkiaSharp native library missing" >&2; exit 1; }
[ -f "$OUT/doc/template.html" ] || { echo "error: report template missing" >&2; exit 1; }
if find "$OUT" -iname '*georgia*' -o -iname 'wkhtmltopdf*' | grep -q .; then
    echo "error: forbidden files in engine output" >&2
    exit 1
fi

if [ -z "$EXE" ]; then "$OUT/Cli" --version; fi
du -sh "$OUT"

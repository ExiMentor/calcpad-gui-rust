#!/usr/bin/env bash
# Engine tests for the bundled CalcpadCE build.
#
#   scripts/test-engine.sh [--quick]
#
# 1. Runs the engine's own unit test suite (Calcpad.Tests) with the pinned SDK
#    (skipped with --quick).
# 2. Golden comparison: every example worksheet of the engine repository is
#    calculated with the bundled engine (self-contained, no ICU) and with a
#    standard framework-dependent build of the same source (with ICU); the report
#    output (-b, as used by the GUI) must be byte-identical.
# 3. The CLI must never wait for a key press when run non-interactively.
#
# Requires scripts/build-engine.sh to have run (build/engine/linux-x64).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENGINE_SRC="$ROOT/engine/CalcpadCE"
BUNDLED="$ROOT/build/engine/linux-x64/Cli"
REF_DIR="$ROOT/build/engine-reference"
QUICK="${1:-}"

[ -x "$BUNDLED" ] || { echo "error: run scripts/build-engine.sh first" >&2; exit 1; }
DOTNET="$("$ROOT/scripts/ensure-dotnet-sdk.sh")"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_CLI_UI_LANGUAGE=en
export DOTNET_ROOT="$(dirname "$DOTNET")"

FAIL=0

if [ "$QUICK" != "--quick" ]; then
    echo "==> Engine unit tests (Calcpad.Tests)"
    if "$DOTNET" test "$ENGINE_SRC/Calcpad.Tests/Calcpad.Tests.csproj" -c Release --nologo -v quiet 2>&1 | tail -n 3; then
        echo "  PASS  engine unit tests"
    else
        echo "  FAIL  engine unit tests"
        FAIL=1
    fi
fi

echo "==> Golden comparison against a standard build"
rm -rf "$REF_DIR"
"$DOTNET" build "$ENGINE_SRC/Calcpad.Cli/Calcpad.Cli.csproj" -c Release -nologo -v quiet -o "$REF_DIR" >/dev/null
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
total=0
diffs=0
random=0
while IFS= read -r -d '' f; do
    total=$((total + 1))
    dir="$(dirname "$f")"
    (cd "$dir" && timeout 120 "$BUNDLED" "$f" "$TMP/a.html" -s -b </dev/null >/dev/null 2>&1) || true
    (cd "$dir" && timeout 120 "$REF_DIR/Cli" "$f" "$TMP/b.html" -s -b </dev/null >/dev/null 2>&1) || true
    if ! cmp -s "$TMP/a.html" "$TMP/b.html"; then
        # Worksheets using random numbers differ between any two runs:
        # recognise them by running the reference a second time.
        (cd "$dir" && timeout 120 "$REF_DIR/Cli" "$f" "$TMP/c.html" -s -b </dev/null >/dev/null 2>&1) || true
        if ! cmp -s "$TMP/b.html" "$TMP/c.html"; then
            random=$((random + 1))
            echo "  skipped (random results): ${f#"$ENGINE_SRC/"}"
        else
            diffs=$((diffs + 1))
            echo "  differs: ${f#"$ENGINE_SRC/"}"
        fi
    fi
    rm -f "$TMP/a.html" "$TMP/b.html" "$TMP/c.html"
done < <(find "$ENGINE_SRC/Examples" -name '*.cpd' -print0 | sort -z)
if [ "$total" -gt 0 ] && [ "$diffs" -eq 0 ]; then
    echo "  PASS  $((total - random)) example worksheets give identical output ($random with random numbers skipped)"
else
    echo "  FAIL  $diffs of $total example worksheets differ"
    FAIL=1
fi

echo "==> Non-interactive behaviour"
printf 'a = 2\nb = a*\n' > "$TMP/err.cpd"
if command -v script >/dev/null; then
    # A pseudo-terminal makes the CLI think it is interactive; -s must still not wait.
    if timeout 20 script -qc "'$BUNDLED' '$TMP/err.cpd' '$TMP/err.html' -s; '$BUNDLED' '$TMP/missing.cpd' '$TMP/x.html' -s" /dev/null >/dev/null 2>&1; then
        echo "  PASS  never waits for a key press with -s on a terminal"
    else
        echo "  FAIL  CLI waited for input"
        FAIL=1
    fi
fi
if "$BUNDLED" --version | grep -q "^CalcpadCE CLI [0-9]"; then
    echo "  PASS  --version: $("$BUNDLED" --version | head -n1)"
else
    echo "  FAIL  --version"
    FAIL=1
fi

[ "$FAIL" -eq 0 ] && echo "Result: all engine tests passed" || echo "Result: ENGINE TESTS FAILED"
exit "$FAIL"

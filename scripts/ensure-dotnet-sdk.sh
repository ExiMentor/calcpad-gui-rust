#!/usr/bin/env bash
# Print the path of a `dotnet` executable whose SDK matches the version pinned in
# engine/CalcpadCE/global.json. A matching system SDK is used when present;
# otherwise the exact SDK is downloaded once into the user cache and verified
# against the SHA-512 published in Microsoft's official release metadata.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GLOBAL_JSON="$ROOT/engine/CalcpadCE/global.json"
[ -f "$GLOBAL_JSON" ] || { echo "error: $GLOBAL_JSON missing (run: git submodule update --init)" >&2; exit 1; }

SDK_VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["sdk"]["version"])' "$GLOBAL_JSON")"

if command -v dotnet >/dev/null 2>&1 && dotnet --list-sdks 2>/dev/null | grep -q "^$SDK_VERSION "; then
    command -v dotnet
    exit 0
fi

CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/calcpad-gui/dotnet-sdk-$SDK_VERSION"
if [ -x "$CACHE/dotnet" ] && "$CACHE/dotnet" --list-sdks 2>/dev/null | grep -q "^$SDK_VERSION "; then
    echo "$CACHE/dotnet"
    exit 0
fi

case "$(uname -m)" in
    x86_64) RID=linux-x64 ;;
    aarch64) RID=linux-arm64 ;;
    *) echo "error: unsupported build machine $(uname -m)" >&2; exit 1 ;;
esac
MAJOR_MINOR="${SDK_VERSION%.*}"
META_URL="https://builds.dotnet.microsoft.com/dotnet/release-metadata/$MAJOR_MINOR/releases.json"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Downloading .NET SDK $SDK_VERSION ($RID) into $CACHE ..." >&2
curl -fsSL "$META_URL" -o "$TMP/releases.json"
read -r URL HASH < <(python3 - "$TMP/releases.json" "$SDK_VERSION" "$RID" <<'EOF'
import json, sys
data = json.load(open(sys.argv[1]))
for rel in data["releases"]:
    for sdk in rel.get("sdks", []) or [rel.get("sdk")]:
        if sdk and sdk.get("version") == sys.argv[2]:
            for f in sdk["files"]:
                if f.get("rid") == sys.argv[3] and f["name"].endswith(".tar.gz"):
                    print(f["url"], f["hash"])
                    sys.exit(0)
sys.exit("SDK not found in release metadata")
EOF
)
curl -fsSL "$URL" -o "$TMP/sdk.tar.gz"
echo "$HASH  $TMP/sdk.tar.gz" | sha512sum -c --quiet - || { echo "error: SDK checksum mismatch" >&2; exit 1; }
rm -rf "$CACHE.partial"
mkdir -p "$CACHE.partial"
tar -xzf "$TMP/sdk.tar.gz" -C "$CACHE.partial"
rm -rf "$CACHE"
mv "$CACHE.partial" "$CACHE"
echo "$CACHE/dotnet"

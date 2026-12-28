#!/usr/bin/env bash
# Builds what goes on the release page:  installer/build.sh <output folder>
#   DocOpen-Setup.exe      the installer
#   update.json, .sig      tells installed copies about it; signed with the private key, whose file is
#                          ~/.docopen-signing/update-key.pem unless UPDATE_KEY names another
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p "${1:?output folder}"
out=$(cd "$1" && pwd)

cargo build --profile dist --bin docopen
target=$(cargo metadata --no-deps --format-version 1 | sed 's/.*"target_directory":"\([^"]*\)".*/\1/; s/\\\\/\//g')
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

for iscc in "$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe" "/c/Program Files (x86)/Inno Setup 6/ISCC.exe"; do
  [ -x "$iscc" ] && break
done
MSYS_NO_PATHCONV=1 "$iscc" /Qp "/DExe=$(cygpath -w "$target/dist/docopen.exe")" "/O$(cygpath -w "$out")" 'installer\docopen.iss'

if [ -s assets/update-key.bin ]; then
  key=${UPDATE_KEY:-$HOME/.docopen-signing/update-key.pem}
  [ -s "$key" ] || { echo "The installer is ready, but without $key it can't be released."; exit 1; }
  # A release signed with another key than the one inside the program would never be accepted.
  openssl rsa -in "$key" -noout -modulus | sed 's/^Modulus=//' | xxd -r -p | cmp - assets/update-key.bin
  sum=$(sha256sum "$out/DocOpen-Setup.exe" | cut -d' ' -f1)
  printf '{"version":"%s","sha256":"%s"}\n' "$version" "$sum" > "$out/update.json"
  openssl dgst -sha256 -sign "$key" -out "$out/update.json.sig" "$out/update.json"
fi
echo "DocOpen $version is in $out"

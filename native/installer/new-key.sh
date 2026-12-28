#!/usr/bin/env bash
# Makes the key pair that updates are signed with:  installer/new-key.sh <file for the private key>
# Once only. Copies in use accept nothing signed with another key, so losing the private key
# means everyone has to install the next version by hand; leaking it means others can sign updates.
# Keep the file outside this repository. The public half goes into the program.
set -euo pipefail
file=${1:?file for the private key}
cd "$(dirname "$0")/.."
[ ! -s assets/update-key.bin ] || { echo "There is a key already."; exit 1; }
[ ! -e "$file" ] || { echo "$file exists."; exit 1; }
openssl genrsa -out "$file" 3072
openssl rsa -in "$file" -noout -modulus | sed 's/^Modulus=//' | xxd -r -p > assets/update-key.bin

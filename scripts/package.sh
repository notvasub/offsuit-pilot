#!/bin/sh
# Puts the built program and all licence texts into one archive: sh scripts/package.sh <target> <name>
set -eu
cd "$(dirname "$0")/.."
target=$1 name=$2
out=target/package
rm -rf $out
mkdir -p $out/offsuit-pilot/licenses/OpenTUI
cp "target/$target/release/offsuit-pilot" LICENSE NOTICE README.md $out/offsuit-pilot/
cp vendor/opentui-native/*-* vendor/opentui-native/LICENSE $out/offsuit-pilot/licenses/OpenTUI/

# Every Rust library that is part of the program.
cargo metadata --locked --format-version 1 --filter-platform "$target" |
    jq -r '.packages[] | select(.source != null) | [.name + "-" + .version, .license // "see the source", .manifest_path] | @tsv' |
    while IFS="$(printf '\t')" read -r library license manifest; do
        echo "$library: $license" >> $out/offsuit-pilot/licenses/LIBRARIES
        from=$(dirname "$manifest")
        for folder in "$from" "$from/.." "$from/../.."; do
            texts=$(find "$folder" -maxdepth 1 -type f \( -iname 'licen[sc]e*' -o -iname 'copying*' -o -iname 'notice*' \))
            [ -z "$texts" ] && continue
            mkdir -p "$out/offsuit-pilot/licenses/$library"
            echo "$texts" | while read -r text; do cp "$text" "$out/offsuit-pilot/licenses/$library/"; done
            break
        done
        # These come from one repository, and leave its licence out of what they publish.
        case "$library" in idevice-* | ns-keyed-archive-* | plist-macro-*)
            mkdir -p "$out/offsuit-pilot/licenses/$library"
            cp scripts/licenses/idevice.txt "$out/offsuit-pilot/licenses/$library/LICENSE.txt" ;;
        esac
    done

cd $out
tar -czf "$name.tar.gz" offsuit-pilot
if command -v sha256sum >/dev/null; then sha256sum "$name.tar.gz"; else shasum -a 256 "$name.tar.gz"; fi > "$name.tar.gz.sha256"

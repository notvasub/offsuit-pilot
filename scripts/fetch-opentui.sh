#!/bin/sh
# Downloads OpenTUI's native library, which the interface is linked with, into vendor/opentui-native.
set -eu
cd "$(dirname "$0")/.."

version=0.9.19
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) name=darwin-arm64 sum=101f670350c17bce1d6c286feb1ea6cc3ca537527bb0673b08755f272bebdf7b ;;
    Darwin-x86_64) name=darwin-x64 sum=5fccf3c7533cab4bf767ec4e581bac7a16d69668a495115737998c6212fc92eb ;;
    Linux-x86_64) name=linux-x64 sum=0605fc5730ecfbd6a115ae339e1a149c03f6f65df0e3b47304d502f3110d90f3 ;;
    Linux-aarch64) name=linux-arm64 sum=947a01c6e9766e9754fffa0b200dac11f1f0646919c6c03aa0dd65d329c238d4 ;;
    *) echo "OpenTUI has no library for this computer." >&2; exit 1 ;;
esac

to=vendor/opentui-native
[ "$(cat $to/version 2>/dev/null)" = "$version $name" ] && exit 0
echo "Downloading OpenTUI $version for $name"
new=$(mktemp -d)
trap 'rm -rf "$new"' EXIT
curl -fsSL --retry 3 -o "$new/native.zip" \
    "https://github.com/anomalyco/opentui/releases/download/v$version/opentui-native-v$version-$name.zip"
got=$( (sha256sum "$new/native.zip" 2>/dev/null || shasum -a 256 "$new/native.zip") | cut -d' ' -f1)
[ "$got" = "$sum" ] || { echo "The download is damaged." >&2; exit 1; }
unzip -q "$new/native.zip" -d "$new/files"
rm -rf $to
mkdir -p vendor
mv "$new/files" $to
echo "$version $name" > $to/version

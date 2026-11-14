#!/bin/sh
# Downloads EasyList and EasyPrivacy and turns them into assets/blocker/
# (rules.zip for WebKit, hosts.txt for Windows). Run from anywhere.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
lists=$(mktemp -d)
trap 'rm -rf "$lists"' EXIT
curl -fsSL -o "$lists/easylist.txt" https://easylist.to/easylist/easylist.txt
curl -fsSL -o "$lists/easyprivacy.txt" https://easylist.to/easylist/easyprivacy.txt
cd "$here"
cargo run --release -q -- "$lists/easylist.txt" "$lists/easyprivacy.txt" "$here/../../assets/blocker"

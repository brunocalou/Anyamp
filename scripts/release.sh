#!/usr/bin/env bash
# Build Anyamp for macOS, Windows and Linux on this Mac, sign the update manifest and publish the
# release to the R2 bucket the app checks for updates (nsh.json "updater").
#
#   scripts/release.sh             # build, sign and publish nsh.json's version
#   scripts/release.sh --dry-run   # build and sign; publish nothing (see .nsh/release/<version>)
#
# Before a release: raise "version" (semver) and "build" in nsh.json (and Cargo.toml's version),
# and write release-notes/<version>.md (what the update window shows), and, for the app's other
# languages, release-notes/<version>.<tag>.md (es, pt-BR, zh): the window shows the user's. Write
# them as plain text under 600 characters: apps up to 0.2.2 show them in an alert (checked below).
#
# Needs: nsh; the cf CLI signed in to the Cloudflare account that owns the bucket (`cf auth login`);
# the release key, ANYAMP_UPDATE_KEY or ~/.config/anyamp/update.secret (`nsh keygen`; nsh.json's
# "publicKey" is its .pub). The bucket is public to read through its r2.dev domain and writable
# only with the account's credentials, so only its owner can publish.
#
# macOS is built here (Apple silicon). Windows is cross-built by nsh (cargo-xwin): its executable
# keeps the default Explorer icon and no installer is made, which need packaging on Windows. Linux
# is built in a Linux x86_64 container (Docker: scripts/linux/), since nsh builds a Linux runner
# for the machine it runs on; the first build takes a while, later ones reuse its caches (volumes:
# the work folder and Cargo's registry).
# ANYAMP_TARGETS="macos windows" limits the platforms. ANYAMP_SIGN names the macOS code signing
# identity (default: "-", ad hoc).
#
# Layout in the bucket:
#   latest.json, latest.json.sig        what apps read (uploaded last, so they never point at
#                                       files that are not there yet)
#   releases/<version>/...              the archives, patches from the previous version, the
#                                       notes in other languages, the macOS disk image and a
#                                       copy of the manifest
#   downloads/Anyamp-<platform>...      the newest release under names that do not change, which
#                                       the website (anyamp.brunocalou.com) links to
#
# Last, the website (Cloudflare Pages project ANYAMP_SITE_PROJECT, anyamp-site) builds again, so
# it shows the new version.
set -euo pipefail

BUCKET="${ANYAMP_BUCKET:-anyamp-releases}"
SITE_PROJECT="${ANYAMP_SITE_PROJECT:-anyamp-site}"
KEY="${ANYAMP_UPDATE_KEY:-$HOME/.config/anyamp/update.secret}"
TARGETS="${ANYAMP_TARGETS:-macos windows linux}"
DRY=0
[[ "${1:-}" == "--dry-run" ]] && DRY=1

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# The app's name, version and manifest URL, from nsh.json.
read -r NAME VERSION MANIFEST_URL < <(python3 -c '
import json; d = json.load(open("nsh.json"))
print(d["name"], d["version"], d["updater"]["url"])')
BASE="${MANIFEST_URL%/latest.json}"
NOTES="release-notes/$VERSION.md"
OUT="$ROOT/.nsh/release/$VERSION"

fail() { echo "error: $*" >&2; exit 1; }
# The bucket read as apps read it, resolved over DNS-over-HTTPS: a name the Mac looked up before
# it existed stays "not found" in its cache for a while.
fetch() { curl -fsS --doh-url https://1.1.1.1/dns-query -A "Anyamp release" "$@"; }

[[ -f "$KEY" ]] || fail "no release key at $KEY (set ANYAMP_UPDATE_KEY)"
[[ -f "$NOTES" ]] || fail "write the release notes first: $NOTES"
# Apps up to 0.2.2 ask in the system's alert, not NSH's update window: it shows the notes as plain
# text and cuts them after 600 characters. Until no one is on those, every note reads well there:
# no Markdown markup, short enough to show whole.
for f in "$NOTES" release-notes/"$VERSION".*.md; do
  [[ -f "$f" ]] || continue
  python3 - "$f" <<'PY' || fail "$f: keep the notes plain text and under 600 characters (apps up to 0.2.2 show them in an alert)"
import re, sys
text = open(sys.argv[1], encoding="utf-8").read().strip()
markup = re.search(r"\*\*|__|`|^#|\[[^\]]*\]\(", text, re.M)
sys.exit(1 if markup or len(text) > 600 else 0)
PY
done
if [[ " $TARGETS " == *" linux "* ]]; then
  docker info >/dev/null 2>&1 || fail "start Docker: the Linux build runs in a container"
fi
if [[ $DRY == 0 ]]; then
  cf auth whoami 2>/dev/null | grep -q '"authenticated": true' || fail "sign in to Cloudflare: cf auth login"
fi

# What apps have now: the new version must be newer (apps never take an older one).
PUBLISHED_JSON="$(fetch "$MANIFEST_URL" 2>/dev/null || true)"
PUBLISHED="$(python3 -c 'import json,sys
try: print(json.loads(sys.argv[1])["version"])
except Exception: print("")' "$PUBLISHED_JSON")"
if [[ -n "$PUBLISHED" ]]; then
  python3 - "$PUBLISHED" "$VERSION" <<'PY' || fail "nsh.json's version $VERSION is not newer than the published $PUBLISHED"
import sys
def key(v):
    core, _, pre = v.partition("-")
    return tuple(int(x) for x in core.split(".")), pre == "", pre
sys.exit(0 if key(sys.argv[2]) > key(sys.argv[1]) else 1)
PY
  echo "==> Published: $PUBLISHED; releasing $VERSION"
else
  echo "==> Nothing published yet; releasing $VERSION"
fi

rm -rf "$OUT"
mkdir -p "$OUT/build" "$OUT/publish" "$OUT/previous"

# NSH: the release of the crates the app builds with (Cargo.lock; README, "Run").
NSH_VERSION=$(grep -A1 '^name = "nsh-core"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
[[ -n "$NSH_VERSION" ]] || fail "Cargo.lock has no nsh-core"
# `nsh 0.12.0 (<commit>)`; a nightly says so in the parentheses.
[[ "$(nsh --version)" == "nsh $NSH_VERSION ("* && "$(nsh --version)" != *nightly* ]] \
  || fail "$(nsh --version) is not Cargo.lock's NSH, $NSH_VERSION: install that release, or move NSH's crates to the CLI's version"

# Build every platform. nsh names the update archives <name>-<version>-<os>-<arch>.<ext>.
for target in $TARGETS; do
  echo "==> Building $target"
  mkdir -p "$OUT/build/$target"
  if [[ "$target" == linux ]]; then
    docker build --quiet --platform linux/amd64 --build-arg NSH_VERSION="$NSH_VERSION" -t anyamp-linux-build scripts/linux >/dev/null
    docker run --rm --platform linux/amd64 \
      -v "$ROOT":/src:ro -v anyamp-linux-work:/work \
      -v anyamp-linux-cargo:/opt/cargo/registry \
      -v "$OUT/build/linux":/out anyamp-linux-build
  elif [[ "$target" == macos ]]; then
    # Signed ad hoc: nsh makes the update archive only of an app it signs.
    nsh package --target macos --sign "${ANYAMP_SIGN:--}" -o "$OUT/build/macos"
  else
    nsh package --target "$target" -o "$OUT/build/$target"
  fi
  if [[ "$target" == macos ]]; then
    # What people download on a Mac: a disk image with the app and a link to Applications.
    stage="$OUT/build/dmg"
    mkdir -p "$stage"
    cp -R "$OUT/build/macos/$NAME.app" "$stage/"
    ln -s /Applications "$stage/Applications"
    hdiutil create -quiet -volname "$NAME" -srcfolder "$stage" -ov -format UDZO "$OUT/build/$NAME-$VERSION-macos.dmg"
    rm -rf "$stage"
  fi
done
ARCHIVES=()
while IFS= read -r f; do ARCHIVES+=("$f"); done < <(
  find "$OUT/build" -maxdepth 2 -type f \( -name "$NAME-$VERSION-*.tar.gz" -o -name "$NAME-$VERSION-*.zip" \) | sort)
[[ ${#ARCHIVES[@]} -gt 0 ]] || fail "no update archives were made (is \"updater\" set in nsh.json?)"
printf '    %s\n' "${ARCHIVES[@]##*/}"

# The previous release's archives, so apps on it download a patch instead of the whole app.
PREVIOUS=()
if [[ -n "$PUBLISHED_JSON" ]]; then
  while IFS= read -r url; do
    [[ -n "$url" ]] || continue
    file="$OUT/previous/${url##*/}"
    if fetch -o "$file" "$url"; then PREVIOUS+=(--previous "$file"); fi
  done < <(python3 -c 'import json,sys,urllib.parse
d = json.loads(sys.argv[1]); base = sys.argv[2] + "/"
for a in (d.get("platforms") or {}).values():
    u = a.get("url") if isinstance(a, dict) else None
    if u: print(urllib.parse.urljoin(base, u))' "$PUBLISHED_JSON" "$BASE")
fi

# The notes in the app's other languages, when written.
NOTE_ARGS=(--notes "$NOTES")
for f in release-notes/"$VERSION".*.md; do
  [[ -f "$f" ]] || continue
  tag="${f#release-notes/$VERSION.}"
  NOTE_ARGS+=(--notes "${tag%.md}=$f")
done

echo "==> Signing the manifest"
nsh update-manifest "${ARCHIVES[@]}" \
  "${NOTE_ARGS[@]}" \
  --key "$KEY" \
  --base-url "$BASE/releases/$VERSION" \
  ${PREVIOUS[@]+"${PREVIOUS[@]}"} \
  -o "$OUT/publish"

if [[ $DRY == 1 ]]; then
  echo "==> Dry run: nothing published. Files in $OUT/publish and $OUT/build"
  exit 0
fi

type_of() {
  case "$1" in
    *.json) echo application/json ;;
    *.md) echo "text/markdown; charset=utf-8" ;;
    *.tar.gz) echo application/gzip ;;
    *.zip) echo application/zip ;;
    *.dmg) echo application/x-apple-diskimage ;;
    *) echo application/octet-stream ;;
  esac
}
put() { # <key> <file>
  echo "    $1"
  cf r2 objects put "$1" --bucket-name "$BUCKET" --content-type "$(type_of "$2")" --body "@$2" >/dev/null
}

echo "==> Uploading to $BUCKET"
for f in "${ARCHIVES[@]}"; do put "releases/$VERSION/${f##*/}" "$f"; done
# What update-manifest wrote beside the manifest (patches, notes in other languages): the
# manifest names them under --base-url, next to the archives.
for f in "$OUT/publish"/*; do
  name="${f##*/}"
  [[ "$name" == latest.json || "$name" == latest.json.sig ]] && continue
  put "releases/$VERSION/$name" "$f"
done
# The website's downloads: this release under names that do not change.
publish_as() { # <archive pattern> <download name>
  local f
  f="$(find "$OUT/build" -maxdepth 2 -type f -name "$1" | head -1)"
  [[ -n "$f" ]] && put "downloads/$2" "$f"
}
if [[ -f "$OUT/build/$NAME-$VERSION-macos.dmg" ]]; then
  put "releases/$VERSION/$NAME-$VERSION-macos.dmg" "$OUT/build/$NAME-$VERSION-macos.dmg"
  put "downloads/$NAME-macos.dmg" "$OUT/build/$NAME-$VERSION-macos.dmg"
fi
publish_as "$NAME-$VERSION-windows-x86_64.zip" "$NAME-windows-x86_64.zip" || true
publish_as "$NAME-$VERSION-linux-x86_64.tar.gz" "$NAME-linux-x86_64.tar.gz" || true
# A copy of this release's manifest, then the live one, last.
put "releases/$VERSION/latest.json" "$OUT/publish/latest.json"
put "releases/$VERSION/latest.json.sig" "$OUT/publish/latest.json.sig"
put latest.json.sig "$OUT/publish/latest.json.sig"
put latest.json "$OUT/publish/latest.json"

# The custom domain's edge cache keeps the old files under the names that do not change: forget them.
HOST="${BASE#https://}"
ZONE="${HOST#*.}"
python3 - "$BASE" "$NAME" > "$OUT/purge.json" <<'PY'
import json, sys
base, name = sys.argv[1], sys.argv[2]
files = [f"{base}/latest.json", f"{base}/latest.json.sig"] + [
    f"{base}/downloads/{name}-{p}" for p in ("macos.dmg", "windows-x86_64.zip", "linux-x86_64.tar.gz")
]
print(json.dumps({"files": files}))
PY
cf cache purge --zone "$ZONE" --force --body "$(cat "$OUT/purge.json")" >/dev/null && echo "    purged the cached downloads" \
  || echo "    could not purge the cache of $HOST: purge it from the Cloudflare dashboard"

# Check what apps will read.
LIVE="$(fetch "$MANIFEST_URL" | python3 -c 'import json,sys; print(json.load(sys.stdin)["version"])')"
[[ "$LIVE" == "$VERSION" ]] || fail "the bucket serves $LIVE, not $VERSION"
echo "==> Released $NAME $VERSION: $MANIFEST_URL"

echo "==> Building the website again (it shows the version)"
cf pages deployments create "$SITE_PROJECT" --branch main >/dev/null && echo "    started" || echo "    could not start it: run it from the Cloudflare dashboard"

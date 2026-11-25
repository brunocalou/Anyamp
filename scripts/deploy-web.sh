#!/usr/bin/env bash
# Build the web version of Anyamp and publish it to Cloudflare Pages.
#
#   scripts/deploy-web.sh            # production deploy (https://anyamp.pages.dev)
#   scripts/deploy-web.sh preview    # preview deploy on the "preview" branch alias
#
# Needs: nsh, llvm (Homebrew), the cf CLI (signed in: `cf auth login`) and Node (for `npx wrangler`,
# signed in: `npx wrangler login`). cf creates the Pages project; wrangler uploads the files, since
# cf has no Pages upload. Override the project with PAGES_PROJECT=<name>.
set -euo pipefail

PROJECT="${PAGES_PROJECT:-anyamp}"
BRANCH="main"
[[ "${1:-}" == "preview" ]] && BRANCH="preview"
WRANGLER="wrangler@4"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUILD="$ROOT/.nsh/web"
DIST="$ROOT/.nsh/pages"
cd "$ROOT"

# nsh's web target needs llvm-ar.
export PATH="/opt/homebrew/opt/llvm/bin:$PATH"

echo "==> Building the web version"
rm -rf "$BUILD"
nsh package --target web -o "$BUILD"

# Pages compresses on its own, so leave out nsh's precompressed .br/.gz copies.
echo "==> Staging $DIST"
rm -rf "$DIST"
mkdir -p "$DIST"
rsync -a --exclude '*.br' --exclude '*.gz' "$BUILD/Anyamp/" "$DIST/"

# Everything but index.html and the manifest is named by its content: cache it for good.
cat > "$DIST/_headers" <<'HEADERS'
/nsh.*
  Cache-Control: public, max-age=31536000, immutable
/nsh-*
  Cache-Control: public, max-age=31536000, immutable
/browser.*
  Cache-Control: public, max-age=31536000, immutable
HEADERS

if ! cf pages get "$PROJECT" >/dev/null 2>&1; then
  echo "==> Creating the Pages project $PROJECT"
  cf pages create --name "$PROJECT" --production-branch main
fi

echo "==> Deploying to $PROJECT ($BRANCH)"
npx --yes "$WRANGLER" pages deploy "$DIST" \
  --project-name "$PROJECT" \
  --branch "$BRANCH" \
  --commit-hash "$(git rev-parse HEAD)" \
  --commit-message "$(git log -1 --format=%s)" \
  --commit-dirty="$([[ -n "$(git status --porcelain)" ]] && echo true || echo false)"

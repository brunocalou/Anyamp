#!/usr/bin/env bash
# In the Linux build container: copies the app (mounted read-only at /src) to the work volume, where
# the build's caches stay between runs, and packages it into /out.
set -euo pipefail
mkdir -p /work/app
rsync -a --delete --exclude .nsh --exclude target --exclude .git --exclude .DS_Store /src/ /work/app/
cd /work/app
nsh package --target linux -o /out "$@"

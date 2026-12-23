#!/bin/sh
: "${BUILD_HOST:?set BUILD_HOST to the ssh name of the machine that builds}"
# Mac -> the build host: copy core/ (read only) and apps/android/ to ~/${BUILD_DIR:-stillmoves-build}/. Build products stay there.
# Usage: scripts/remote-sync.sh        then:  ssh $BUILD_HOST 'cd ~/${BUILD_DIR:-stillmoves-build}/apps/android && ./gradlew ...'
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
root=$(cd "$here/../.." && pwd)
# -c without -t: a file that differs arrives with the time of its arrival. cargo goes by times, and with preserved times
# an older copy of the core (CORE_DIR) would silently not be rebuilt.
core=${CORE_DIR:-$root/core}     # CORE_DIR: build against another copy of the core, e.g. a clean export of a commit
dest=${BUILD_DIR:-stillmoves-build}
ssh -o BatchMode=yes $BUILD_HOST "mkdir -p ~/$dest/apps/android ~/$dest/core"
rsync -rlpc --delete --exclude target --exclude .git "$core/" "$BUILD_HOST:$dest/core/"
rsync -rlpc --delete \
  --exclude build --exclude .gradle --exclude .kotlin --exclude local.properties \
  --exclude jni/target --exclude evidence \
  --exclude "*.jks" --exclude "*.keystore" --exclude signing.properties \
  "$here/" "$BUILD_HOST:$dest/apps/android/"

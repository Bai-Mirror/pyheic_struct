#!/bin/sh
: "${BUILD_HOST:?set BUILD_HOST to the ssh name of the machine that builds}"
# Mac: sync to the build host and run Gradle there (niced, 6 workers). Log: apps/android/last-gradle.log on the build host. Usage: scripts/remote-gradle.sh :app:assembleDebug
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/remote-sync.sh" </dev/null
ssh -o BatchMode=yes $BUILD_HOST "cd ~/${BUILD_DIR:-stillmoves-build}/apps/android && nice -n 10 ./gradlew --no-daemon -Dorg.gradle.workers.max=6 $* > last-gradle.log 2>&1; echo exit \$? >> last-gradle.log; tail -n 40 last-gradle.log" </dev/null

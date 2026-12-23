#!/bin/sh
: "${BUILD_HOST:?set BUILD_HOST to the ssh name of the machine that builds}"
# Mac: sync, then run instrumented tests on the the build host emulator (start it first: an x86_64 API 36 emulator on port 5584).
# Usage: scripts/remote-test.sh [TestClass]   Results: app/build/outputs/androidTest-results on the build host.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/remote-sync.sh" </dev/null
cls=${1:+-Pandroid.testInstrumentationRunnerArguments.class=com.dmwf994.stillmoves.$1}
ssh -o BatchMode=yes $BUILD_HOST "cd ~/${BUILD_DIR:-stillmoves-build}/apps/android && export ANDROID_SERIAL=emulator-5584 && nice -n 10 ./gradlew --no-daemon -Dorg.gradle.workers.max=6 :app:connectedDebugAndroidTest -Pandroid.injected.androidTest.leaveApksInstalledAfterRun=true $cls > last-test.log 2>&1; echo exit \$? >> last-test.log
python3 - <<'PY'
import glob
import xml.etree.ElementTree as ET
for f in glob.glob('app/build/outputs/androidTest-results/connected/debug/**/*.xml', recursive=True):
    for tc in ET.parse(f).getroot().iter('testcase'):
        fl = tc.find('failure')
        print(('FAIL ' if fl is not None else 'ok   ') + tc.get('classname').split('.')[-1] + '.' + tc.get('name'), (fl.text.split('\n')[0][:400] if fl is not None else ''))
PY" </dev/null

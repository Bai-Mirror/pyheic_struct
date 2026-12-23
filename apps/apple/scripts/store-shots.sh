#!/bin/sh
# 摆出商店截图的六屏并截图（调试版才有，照片都是程序画的，不碰相册）。
# 用法：[ONLY="2 3"] store-shots.sh 模拟器编号 输出目录     先用 Debug 编译到 .build/dd。iPhone 17 Pro 出的正好是 1206 x 2622
set -eu
sim=$1; out=$2; here=$(cd "$(dirname "$0")/.." && pwd); id=com.dmwf994.stillmoves
mkdir -p "$out"
xcrun simctl install "$sim" "$here/.build/dd/Build/Products/Debug-iphonesimulator/StillMoves.app"
xcrun simctl status_bar "$sim" override --time 9:41 --batteryState charged --batteryLevel 100 --wifiBars 3 --cellularMode active --cellularBars 4 --operatorName ''
for lang in zh-Hans en; do
  case $lang in en) region=en_US;; *) region=zh_CN;; esac
  for n in ${ONLY:-1 2 3 4 5 6}; do
    SIMCTL_CHILD_SM_STATE=store-$n SIMCTL_CHILD_SM_LOOK=day xcrun simctl launch --terminate-running-process "$sim" $id -AppleLanguages "($lang)" -AppleLocale $region >/dev/null
    # 等画面真的出来（机器忙的时候启动要十几秒），再等它停稳
    python3 - "$sim" "$out/$lang-$n.png" <<'PY'
import subprocess, sys, time
from PIL import Image
sim, path = sys.argv[1:]
def shot():
    subprocess.run(['xcrun', 'simctl', 'io', sim, 'screenshot', path], check=True, capture_output=True)
    return Image.open(path).convert('RGB')      # 商店不收带透明通道的图
end = time.monotonic() + 240      # 不算电脑睡着的时间
while (im := shot()).getpixel((im.width // 2, im.height - 40))[0] < 200:      # 日间的底色很亮，没出来时是黑的
    if time.monotonic() > end: sys.exit('nothing on screen: ' + path)
    time.sleep(1)
time.sleep(3)
# 灵动岛偶尔会画成一块黑的：等它收起来，十二张才一致
while (im := shot()).getpixel((im.width // 2, 100))[0] < 60:
    if time.monotonic() > end: sys.exit('Dynamic Island stays: ' + path)
    time.sleep(1)
im.save(path)
PY
  done
done
xcrun simctl status_bar "$sim" clear; xcrun simctl terminate "$sim" $id || true

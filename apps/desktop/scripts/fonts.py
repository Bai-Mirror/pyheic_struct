#!/usr/bin/env python3
"""把三套字体裁成 woff2，写进 ui/fonts/。界面改了字以后重跑一遍。

用法：python3 scripts/fonts.py <放着原字体的文件夹>    需要 fonttools 和 brotli

原字体（SIL Open Font License 1.1，许可文本在 ui/fonts/）：
  NotoSansSC[wght].ttf, NotoSerifSC[wght].ttf, JetBrainsMono[wght].ttf   https://github.com/google/fonts/tree/main/ofl

标题的宋体只留界面用到的字。正文的黑体另加 GB2312 一级的 3755 个常用字，因为文件名和文件夹名什么字都可能有；
再少见的字退到系统字体。
"""
import io, os, sys
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ui = os.path.join(here, 'ui')
if len(sys.argv) < 2:
    sys.exit(__doc__)
text = ''.join(open(os.path.join(ui, f), encoding='utf8').read() for f in ('index.html', 'js/app.js', 'js/text.js'))
ascii_ = ''.join(map(chr, range(0x20, 0x7F)))
used = set(text + ascii_ + '，。、；：？！“”‘’（）《》〈〉【】—–…·×→←↑↓＋－％°©⌘⇧⌃⌥↩') - {'\n'}
common = {bytes([h, l]).decode('gb2312') for h in range(0xB0, 0xD8) for l in range(0xA1, 0xFF) if not (h == 0xD7 and l > 0xF9)}
latin = set(map(chr, range(0xA0, 0x180)))


def make(src, out, chars, pin=None, limit=None):
    f = TTFont(os.path.join(sys.argv[1], src))
    f = instancer.instantiateVariableFont(f, {'wght': pin or limit})
    buf = io.BytesIO()
    f.save(buf)
    f = TTFont(io.BytesIO(buf.getvalue()), lazy=False)
    o = subset.Options()
    o.flavor = 'woff2'
    o.layout_features = ['kern', 'liga', 'calt', 'locl', 'ccmp', 'mark', 'mkmk']
    o.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    o.notdef_outline = True
    o.hinting = False
    o.glyph_names = False
    s = subset.Subsetter(o)
    s.populate(unicodes=[ord(c) for c in chars])
    s.subset(f)
    p = os.path.join(ui, 'fonts', out)
    f.flavor = 'woff2'
    f.save(p)
    print('%-28s %7.1f KB  %d' % (out, os.path.getsize(p) / 1024, len(chars)))


make('NotoSansSC[wght].ttf', 'noto-sans-sc.woff2', used | common | latin, limit=(400, 700))
make('NotoSerifSC[wght].ttf', 'noto-serif-sc-600.woff2', used, pin=600)
make('JetBrainsMono[wght].ttf', 'jetbrains-mono-500.woff2', set(ascii_) | latin, pin=500)

#!/usr/bin/env python3
"""scripts/strings.tsv (Chinese key, English; "one|other" for plurals) -> App/*.xcstrings.
With a folder of .stringsdata files as argument, also check that the table and the code agree."""
import glob, json, os, re, sys
here = os.path.dirname(os.path.abspath(__file__)); app = os.path.join(here, '../App')
rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(here, 'strings.tsv')) if l.strip()]
unit = lambda v: {'stringUnit': {'state': 'translated', 'value': v}}
def number(k):  # positions, so that both languages can order the arguments freely
    n = [0]
    def f(m): n[0] += 1; return f'%{n[0]}${m[1]}'
    return re.sub(r'%(@|lld)', f, k) if len(re.findall(r'%(@|lld)', k)) > 1 else k
out = {}
for k, en in rows:
    e = unit(en) if '|' not in en else {'variations': {'plural': dict(zip(('one', 'other'), map(unit, en.split('|'))))}}
    out[k] = {'extractionState': 'manual', 'localizations': {'zh-Hans': unit(number(k)), 'en': e}}
    for part in en.split('|'):
        if '|' not in en: assert len(re.findall(r'%', part)) == len(re.findall(r'%', k)), k
assert len(out) == len(rows), 'duplicate'
write = lambda f, s: json.dump({'sourceLanguage': 'en', 'strings': s, 'version': '1.0'}, open(os.path.join(app, f), 'w'), ensure_ascii=False, indent=1)
write('Localizable.xcstrings', out)
why = 'Used to find Samsung motion photos, save them as Live Photos, and remove originals when you ask. Photos never leave this device.'
both = lambda zh, en: {'extractionState': 'manual', 'localizations': {'zh-Hans': unit(zh), 'en': unit(en)}}
write('InfoPlist.xcstrings', {'CFBundleDisplayName': both('照样', 'Still Moves'), 'CFBundleName': both('照样', 'Still Moves'),
      'NSPhotoLibraryUsageDescription': both('用来找出三星动态照片、转成实况照片，并在你同意后清理原片。照片不会离开这台手机。', why)})
if len(sys.argv) > 1:
    used = {e['key'] for f in glob.glob(sys.argv[1] + '/*.stringsdata') for t in json.load(open(f)).get('tables', {}).values() for e in t}
    print('strings', len(out), 'missing', sorted(used - set(out)), 'unused', sorted(set(out) - used))

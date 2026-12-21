#!/usr/bin/env python3
"""Write ui/licences.txt: name, version and licence text of everything that ends up in the program.

usage: python3 scripts/licences.py            (after `cargo fetch`; run again when dependencies change)
       python3 scripts/licences.py --check    writes nothing; fails if ui/licences.txt is not up to date

Fails if any package comes without its licence text. Texts that packages forgot to ship were taken from their
repositories and are in scripts/licences/.
"""
import glob, json, os, subprocess, sys

here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
used = {}
for target in ('aarch64-apple-darwin', 'x86_64-apple-darwin', 'x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc'):
    m = json.loads(subprocess.check_output(['cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', target], cwd=here))
    nodes = {n['id']: n for n in m['resolve']['nodes']}
    packages = {p['id']: p for p in m['packages']}
    todo = [p['id'] for p in m['packages'] if p['name'] == 'stillmoves-desktop']
    seen = set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        # tools that only run while building are not part of the program
        todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
    used.update({i: packages[i] for i in seen if packages[i]['source']})

# repository -> text, for packages that name a licence but ship no text
supplied = {
    'https://github.com/madsmtm/objc2': 'objc2',
    'https://github.com/wravery/webview2-rs': 'webview2-rs',
    'https://github.com/dropbox/rust-alloc-no-stdlib': 'rust-alloc-no-stdlib',
    'https://github.com/DoumanAsh/clipboard-win': 'clipboard-win',
}
texts, missing = {}, []
for p in sorted(used.values(), key=lambda p: (p['name'], p['version'])):
    folder = os.path.dirname(p['manifest_path'])
    found = sorted(f for f in glob.glob(folder + '/*') + glob.glob(folder + '/LICENSES/*') if os.path.isfile(f) and any(w in os.path.basename(f).upper() for w in ('LICENSE', 'LICENCE', 'COPYING', 'UNLICENSE', 'NOTICE', 'COPYRIGHT')))
    # where the choice is ours, the shortest one is taken
    mit = [f for f in found if 'MIT' in os.path.basename(f).upper()]
    if mit and ' OR ' in (p['license'] or '').replace('/', ' OR '):
        found = mit
    body = '\n\n'.join(open(f, encoding='utf8', errors='replace').read().strip() for f in found)
    line = '%s %s (%s)' % (p['name'], p['version'], p['license'] or 'see text')
    if 'MPL' in (p['license'] or '') and ' OR ' not in p['license']:
        # this licence also asks to say where the source is; it is used unchanged
        line += '\n  source: %s, https://crates.io/crates/%s/%s' % (p['repository'], p['name'], p['version'])
    if not body:
        repository = (p['repository'] or '').rstrip('/').removesuffix('.git')
        name = 'mpl-2.0' if p['license'] == 'MPL-2.0' else supplied.get(repository)
        if name:
            body = open('%s/scripts/licences/%s.txt' % (here, name), encoding='utf8').read().strip()
    if not body:
        missing.append(line)
    texts.setdefault(' '.join(body.split()), [body, []])[1].append(line)

fonts = [('Noto Sans SC', 'notosanssc'), ('Noto Serif SC', 'notoserifsc'), ('JetBrains Mono', 'jetbrainsmono')]
rule = '\n\n' + '-' * 40 + '\n\n'
parts = []
for name, f in fonts:
    parts.append(name + ' (SIL Open Font License 1.1)\n\n' + open(here + '/ui/fonts/OFL-%s.txt' % f, encoding='utf8').read().strip())
parts += ['\n'.join(names) + '\n\n' + body for body, names in texts.values() if body]
if missing:
    sys.exit('no licence text for:\n  ' + '\n  '.join(missing))
out = here + '/ui/licences.txt'
text = rule.join(parts) + '\n'
# every package has to be in there by name and version, whatever happened above
lost = [p['name'] for p in used.values() if '\n%s %s (' % (p['name'], p['version']) not in '\n' + text]
if lost:
    sys.exit('left out: ' + ', '.join(lost))
if '--check' in sys.argv:
    if open(out, encoding='utf8').read() != text:
        sys.exit('ui/licences.txt is out of date: run python3 scripts/licences.py')
else:
    open(out, 'w', encoding='utf8', newline='\n').write(text)
print(len(used), 'packages, all with their text,', len(text.encode()) // 1024, 'KB')

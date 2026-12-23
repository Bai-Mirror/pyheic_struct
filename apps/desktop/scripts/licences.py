#!/usr/bin/env python3
"""Write ui/licences.txt: name, version and licence text of everything that ends up in the program.

usage: python3 scripts/licences.py            (after `cargo fetch`; run again when dependencies change)
       python3 scripts/licences.py --check    writes nothing; fails if ui/licences.txt is not up to date

Starts with the licence of this program itself, from the top of the repository. Fails if any package comes without
its licence text. Texts that packages forgot to ship were taken from their repositories and are in scripts/licences/,
together with those for two things that are no packages: Rust's standard library (from the notices that come with
the toolchain and from the crates it is built of) and Microsoft's WebView2 loader (from its NuGet package).
"""
import glob, json, os, re, subprocess, sys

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
read = lambda f: open(f, encoding='utf8').read().strip()
own = json.load(open(here + '/src-tauri/tauri.conf.json', encoding='utf8'))
parts = ['%s %s (MIT)\n\n%s' % (own['productName'], own['version'], read(here + '/../../LICENSE'))]

# The crates the standard library is linked from, as the toolchain has them. A new one needs its text added.
std = read(here + '/scripts/licences/rust-std.txt')
root = subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip()
linked = {re.match(r'(?:lib)?(.+)-[0-9a-f]+\.rlib$', os.path.basename(f))[1] for f in glob.glob(root + '/lib/rustlib/*/lib/*.rlib')}
# Rust's own (first entry of the file), and what only its test harness and coverage tool use
linked -= {'std', 'core', 'alloc', 'panic_abort', 'panic_unwind', 'proc_macro', 'test', 'unwind', 'std_detect', 'sysroot', 'rustc_std_workspace_core',
           'rustc_std_workspace_alloc', 'rustc_std_workspace_std', 'rustc_literal_escaper', 'getopts', 'profiler_builtins'}
noted = set(re.findall(r'(?m)^([a-z0-9_-]+) (?:[0-9., ]+ )?\(', std.replace('-', '_')))
# on Windows this one is also a package of its own and listed there
noted |= {n.replace('-', '_') for n in (p['name'] for p in used.values()) if n.startswith('windows-')}
if not linked or linked - noted:
    sys.exit('the standard library has parts without a licence in scripts/licences/rust-std.txt: %s' % (sorted(linked - noted) or 'no toolchain found'))
parts.append(std)
for p in used.values():
    if p['name'] != 'webview2-com-sys':
        continue
    loader = glob.glob(os.path.dirname(p['manifest_path']) + '/x64/WebView2Loader.dll')
    if not loader or '1.0.3800.47'.encode('utf-16le') not in open(loader[0], 'rb').read():
        sys.exit('another version of the WebView2 loader: look at its licence on NuGet and correct the number here')
    parts.append('Microsoft WebView2 Loader 1.0.3800.47 (BSD-3-Clause), part of the Windows version\n\n' + read(here + '/scripts/licences/webview2-loader.txt'))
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
if not text.startswith(own['productName']) or 'Copyright (c) 2025-2026 Nymiro Yi' not in parts[0]:
    sys.exit('the licence of this program itself is missing')
if '--check' in sys.argv:
    if open(out, encoding='utf8').read() != text:
        sys.exit('ui/licences.txt is out of date: run python3 scripts/licences.py')
else:
    open(out, 'w', encoding='utf8', newline='\n').write(text)
print(len(used), 'packages, all with their text,', len(text.encode()) // 1024, 'KB')

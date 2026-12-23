#!/usr/bin/env python3
"""Write App/Licenses.json: every open source component that ends up in the app, with its licence text.
Our own notice is the repository's LICENSE. The crates inside Rust's standard library are the ones shipped for the iPhone
target, with the texts from the toolchain's own notice file. Fails, and writes nothing, if a text is missing.
Run it again after changing dependencies or the Rust version."""
import glob, html, json, os, re, subprocess, sys
here = os.path.dirname(os.path.abspath(__file__)); repo = os.path.join(here, '../../..'); core = os.path.join(repo, 'core')
run = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
ours = open(os.path.join(repo, 'LICENSE')).read().strip()
meta = json.loads(run('cargo', 'metadata', '--locked', '--format-version', '1', '--filter-platform', 'aarch64-apple-ios', '--manifest-path', core + '/Cargo.toml'))
nodes = {n['id']: n for n in meta['resolve']['nodes']}; pk = {p['id']: p for p in meta['packages']}
todo = [i for i in pk if pk[i]['name'] == 'motion-ffi']; seen = set()
while todo:
    i = todo.pop()
    if i in seen: continue
    seen.add(i); todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
out = [dict(name='Still Moves / pyheic-struct', version='', license='MIT', text=ours)]
for p in sorted((pk[i] for i in seen if pk[i]['source']), key=lambda p: p['name']):   # our own crates have no source
    d = os.path.dirname(p['manifest_path']); mit = [f for f in os.listdir(d) if re.match(r'LICEN[CS]E', f, re.I) and 'Permission is hereby granted' in open(os.path.join(d, f), errors='replace').read()]
    if 'MIT' not in p['license'] or not mit: sys.exit(f"no MIT text for {p['name']} {p['version']} ({p['license']}): look at it by hand")
    out.append(dict(name=p['name'], version=p['version'], license=p['license'], text=open(os.path.join(d, sorted(mit)[0]), errors='replace').read().strip()))
root = run('rustc', '--print', 'sysroot').strip(); docs = root + '/share/doc/rust/'
notices = open(docs + 'COPYRIGHT-library.html').read(); found = {}
for name, ver, body in re.findall(r'<h3>📦 (\S+?)-(\d[^<]*)</h3>(.*?)(?=<h3>|\Z)', notices, re.S):
    lic = re.search(r'<b>License:</b>\s*(.*?)</p>', body, re.S); found.setdefault(name.replace('-', '_'), []).append((name, ver, html.unescape(lic[1].strip()) if lic else '', [(f, html.unescape(t).strip()) for f, t in re.findall(r'<summary><code>(.*?)</code></summary>\s*<pre>(.*?)</pre>', body, re.S)]))
shipped = {re.match(r'lib(.+)-[0-9a-f]+\.rlib', os.path.basename(f))[1] for f in glob.glob(root + '/lib/rustlib/aarch64-apple-ios/lib/*.rlib')}
intree = {'std', 'core', 'alloc', 'panic_abort', 'panic_unwind', 'proc_macro', 'test', 'unwind', 'std_detect', 'sysroot', 'compiler_builtins', 'rustc_std_workspace_core', 'rustc_std_workspace_alloc', 'rustc_std_workspace_std', 'rustc_literal_escaper'}
tools = {'getopts', 'profiler_builtins'}   # test harness and coverage, not linked
# not in the toolchain's notice file; texts taken from the published crates
extra = {'addr2line': 'Apache-2.0 OR MIT', 'adler2': '0BSD OR MIT OR Apache-2.0', 'miniz_oxide': 'MIT OR Zlib OR Apache-2.0', 'object': 'Apache-2.0 OR MIT'}
unknown = shipped - intree - tools - set(found) - set(extra)
if unknown: sys.exit(f'no notice for {sorted(unknown)} of the standard library')
mit = open(docs + 'licenses/MIT.txt').read(); llvm = open(docs + 'licenses/LLVM-exception.txt').read(); apache = open(docs + 'licenses/Apache-2.0.txt').read()
body = mit[mit.index('Permission is hereby granted'):].strip()
out.append(dict(name='rust-std', version=run('rustc', '--version').split()[1], license='MIT OR Apache-2.0', text='Copyright (c) The Rust Project contributors\n\n' + body))
out.append(dict(name='compiler-builtins', version='', license='MIT AND Apache-2.0 WITH LLVM-exception', text='Copyright (c) The Rust Project contributors; parts from the LLVM project\n\n' + body + '\n\n' + apache.strip() + '\n\n' + llvm.strip()))
for key in sorted(shipped & set(found) - tools - intree):
    for name, ver, lic, texts in found[key]:
        if any(o['name'] == name and o['version'] == ver for o in out): continue
        pick = [t for f, t in texts if 'Permission is hereby granted' in t][:1] or [t for f, t in texts]
        if not pick: sys.exit(f'no text for {name} {ver}')
        same = next((o for o in out if o['name'] == name and o['text'] == pick[0]), None)
        if same: same['version'] += ', ' + ver; continue
        out.append(dict(name=name, version=ver, license=lic, text='\n\n'.join(pick)))
for name in sorted(shipped & set(extra)): out.append(dict(name=name, version='', license=extra[name], text=open(os.path.join(here, 'licenses', name + '.txt')).read().strip()))
json.dump(out, open(os.path.join(here, '../App/Licenses.json'), 'w'), ensure_ascii=False, indent=1)
for o in out: print(o['name'], o['version'], '|', o['license'], '|', next((l for l in o['text'].split('\n') if 'opyright' in l), '-')[:80])

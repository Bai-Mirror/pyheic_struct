#!/usr/bin/env python3
"""Convert a big synthetic folder once in peace and once while being killed again and again; compare.

usage: stress.py DRIVE WORKDIR [FILES] [KILLS]
DRIVE is the built example: cargo build --release -p stillmoves-batch --example drive
"""
import hashlib, json, os, random, shutil, signal, subprocess, sys, time

drive, work = sys.argv[1], sys.argv[2]
files = int(sys.argv[3]) if len(sys.argv) > 3 else 20000
kills = int(sys.argv[4]) if len(sys.argv) > 4 else 20
os.makedirs(work, exist_ok=True)
at = lambda *p: os.path.join(work, *p)


def digest(root):
    """One line per file: path, size, date, content. The marker names the source, which is the same here."""
    out = {}
    for d, _, names in os.walk(root):
        for n in names:
            p = os.path.join(d, n)
            s = os.stat(p)
            out[os.path.relpath(p, root)] = (s.st_size, s.st_mtime_ns, hashlib.sha256(open(p, 'rb').read()).hexdigest())
    return out


subprocess.run([drive, 'make', at('src'), str(files)], check=True)
before = digest(at('src'))
print('files', len(before), 'MB', sum(v[0] for v in before.values()) // 10**6)

r = subprocess.run(['/usr/bin/time', '-l', drive, 'run', at('src'), at('state1'), at('new1')], capture_output=True, text=True, check=True)
whole = json.loads(r.stdout)
print(r.stderr.splitlines()[0])
print(json.dumps(whole))
print([l.strip() for l in r.stderr.splitlines() if 'maximum resident' in l or 'peak memory' in l])
c, t = whole['counts'], whole['tally']
parts = {k: c[k] for k in ('plain', 'videos', 'others')}
used = sum(parts.values()) + 2 * c['live'] + t['to_iphone'] + 2 * t['to_samsung'] + t['before'] + c['twin_files']
print('accounted for', used, 'of', c['files'])
assert used == c['files'] == len(before)

random.seed(7)
n = 0
while True:
    p = subprocess.Popen([drive, 'run', at('src'), at('state2'), at('new2')], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    if n < kills:
        # the first few during the scan, the rest anywhere in the work
        time.sleep(random.uniform(0.02, 0.6) if n < 3 else whole['seconds'] / kills * random.uniform(0.3, 1.1))
        if p.poll() is None:
            p.send_signal(signal.SIGKILL)
            p.wait()
            n += 1
            continue
        print('finished before kill', n + 1)
    out = p.communicate()[0]
    end = json.loads(out)
    break
print('killed', n, 'times')
a, b = digest(at('new1')), digest(at('new2'))
# the book of results is written in the order the workers finish, so its lines are compared as a set
lines = lambda n: set(open(at(n, '.stillmoves-results'), encoding='utf8').read().split('\n')) - {''}
book = lines('new1') == lines('new2')
a.pop('.stillmoves-results'), b.pop('.stillmoves-results')
skip = '.stillmoves-folder'
da, db = a.pop(skip), b.pop(skip)
print('results', len(a), len(b), 'identical:', a == b, 'marker:', da[2] == db[2], 'book:', book)
print('left over', [p for p in b if p.endswith('.part')])
same = {k: v for k, v in end['tally'].items()} == t
print('same bill:', same)
if not same:
    # what the program would tell the user after an interruption, and what it should
    for k in sorted(t.keys() | end['tally'].keys()):
        if t.get(k) != end['tally'].get(k):
            print('  %s: in one go %s, interrupted %s' % (k, t.get(k), end['tally'].get(k)))
after = digest(at('src'))
print('originals untouched:', after == before)
ok = a == b and book and same and after == before and n == kills
for d in ('src', 'state1', 'state2', 'new1', 'new2'):
    shutil.rmtree(at(d))
sys.exit(0 if ok else 1)

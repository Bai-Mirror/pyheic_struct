#!/usr/bin/env python3
"""Convert a big synthetic folder once in peace and once while being killed again and again; compare.
If it is finished before it was killed KILLS times, it starts again from the beginning, so that the speed of the
computer does not matter.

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
a = digest(at('new1'))
lines = lambda n: set(open(at(n, '.stillmoves-results'), encoding='utf8').read().split('\n')) - {''}
BOOK, MARK = '.stillmoves-results', '.stillmoves-folder'
mark = a.pop(MARK)
a.pop(BOOK)


def attempt(after):
    """Start or go on, and kill it after so many seconds. What it says if it was finished first, or None."""
    p = subprocess.Popen([drive, 'run', at('src'), at('state2'), at('new2')], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    try:
        out = p.communicate(timeout=after)[0]
    except subprocess.TimeoutExpired:
        p.send_signal(signal.SIGKILL)
        out = p.communicate()[0]
    # it may have been finished just before the signal came: only a real kill counts
    if p.returncode == -signal.SIGKILL:
        return None
    assert p.returncode == 0, p.returncode
    return json.loads(out)


def same_as_in_one_go(end):
    b = digest(at('new2'))
    b.pop(BOOK)
    other = b.pop(MARK)
    # the book of results is written in the order the workers finish, so its lines are compared as a set
    book = lines('new1') == lines('new2')
    print('  results', len(a), len(b), 'identical:', a == b, 'marker:', mark[2] == other[2], 'book:', book)
    print('  left over', [p for p in b if p.endswith('.part')])
    same = {k: v for k, v in end['tally'].items()} == t
    print('  same bill:', same)
    if not same:
        # what the program would tell the user after an interruption, and what it should
        for k in sorted(t.keys() | end['tally'].keys()):
            if t.get(k) != end['tally'].get(k):
                print('    %s: in one go %s, interrupted %s' % (k, t.get(k), end['tally'].get(k)))
    untouched = digest(at('src')) == before
    print('  originals untouched:', untouched)
    return a == b and book and same and untouched


# How fast this computer is does not matter: if a batch is finished before it was killed often enough, the same
# originals are converted once more from the beginning, until all kills have happened. Each batch is compared.
n, batches, pace, ok = 0, 0, 1.0, True
while ok and (n < kills or not batches):
    batches += 1
    if batches > 10 + kills:
        print('it cannot be killed often enough')
        ok = False
        break
    first = n
    while True:
        # the first few during the scan, the rest anywhere in the work; once there were enough, in peace
        left = kills - n
        wait = None if not left else random.uniform(0.02, 0.6) * pace if n < 3 else whole['seconds'] / max(left, 4) * random.uniform(0.3, 1.1) * pace
        end = attempt(wait)
        if end is not None:
            break
        n += 1
    print('batch %d: killed %d times, %d of %d in all' % (batches, n - first, n, kills))
    ok = same_as_in_one_go(end)
    if n - first < 2:
        pace /= 2
    for d in ('state2', 'new2'):
        shutil.rmtree(at(d))
print('killed', n, 'times in', batches, 'batches')
for d in ('src', 'state1', 'new1'):
    shutil.rmtree(at(d))
sys.exit(0 if ok and n == kills else 1)

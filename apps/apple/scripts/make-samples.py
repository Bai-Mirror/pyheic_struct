#!/usr/bin/env python3
"""Draw synthetic photos for tests: Samsung motion photos (HEIC, JPG, with sound shot and depth data), ordinary
and damaged ones. No camera, no person, no real place.
Usage: make-samples.py OUTDIR [COUNT]   COUNT: also make a library of that many photos in OUTDIR/many
Needs macOS (sips), ffmpeg, exiftool, Pillow and ../../core/target/release/stillmoves."""
import math, os, random, struct, subprocess, sys
from datetime import datetime, timedelta, timezone
from PIL import Image, ImageDraw
OUT = sys.argv[1]; COUNT = int(sys.argv[2]) if len(sys.argv) > 2 else 0
CLI = os.environ.get('STILLMOVES') or os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../../core/target/release/stillmoves')
WHEN = datetime(2026, 1, 2, 3, 4, 5)
PAL = [('#58c3ff', '#d9f4ff', '#ffd84a', '#63d29a', '#1f9f72', '#ff5d73'), ('#ff8f6b', '#ffe3a6', '#fff6cf', '#c47bd0', '#6b3fb0', '#ffffff'),
       ('#4f83ff', '#bfd9ff', '#ffffff', '#3fc4cf', '#167f9c', '#ffb703'), ('#ff9ecb', '#fff1c7', '#ff6f9f', '#7fd3ae', '#2f9c86', '#3f5bf0'),
       ('#7fe3bb', '#edfff5', '#ffe45c', '#5fa8f0', '#3566d6', '#ff6464'), ('#7d9bff', '#ffd0e6', '#ffffff', '#ff9d7a', '#e3563f', '#2a2f7a')]
def rgb(h): return tuple(int(h[i:i+2], 16) for i in (1, 3, 5))
def scene(n, w, h, t):
    """sky, sun, two hills and a kite that drifts; t in 0..1"""
    p = [rgb(c) for c in PAL[n % 6]]; im = Image.new('RGB', (w, h)); d = ImageDraw.Draw(im)
    for y in range(h): k = y / h; d.line([(0, y), (w, y)], fill=tuple(int(a + (b - a) * k) for a, b in zip(p[0], p[1])))
    d.ellipse([w * .72, h * .12, w * .72 + h * .18, h * .30], fill=p[2])
    for c, base, amp, f in ((p[3], .62, .06, 5), (p[4], .78, .05, 4)):
        d.polygon([(0, h)] + [(x, h * (base + amp * math.sin(x / w * f + n))) for x in range(0, w + 1, max(1, w // 100))] + [(w, h)], fill=c)
    x, y, r = w * (.18 + .3 * t), h * (.34 - .1 * math.sin(math.pi * t)), h * .07
    d.polygon([(x, y - r * 1.4), (x + r, y), (x, y + r * 1.8), (x - r, y)], fill=p[5])
    return im
def sh(*a, **k): return subprocess.run(a, check=True, capture_output=True, **k)
def clip(n, path, sound):
    p = subprocess.Popen(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', '960x720', '-r', '30', '-i', '-']
        + (['-f', 'lavfi', '-t', '2', '-i', f'sine=f={300 + 40 * n}:r=48000', '-c:a', 'aac', '-ac', '2', '-shortest'] if sound else [])
        + ['-c:v', 'hevc_videotoolbox', '-tag:v', 'hvc1', '-b:v', '2M', '-pix_fmt', 'yuv420p', path], stdin=subprocess.PIPE)
    for i in range(60): p.stdin.write(scene(n, 960, 720, i / 59).tobytes())
    p.stdin.close(); assert p.wait() == 0
def block(code, name, body): return struct.pack('<HHI', 0, code, len(name)) + name + body
def trailer(blocks):
    total = sum(map(len, (b for _, b in blocks))); d = b'SEFH' + struct.pack('<II', 107, len(blocks)); at = 0
    for code, b in blocks: d += struct.pack('<HHII', 0, code, total - at, len(b)); at += len(b)
    return b''.join(b for _, b in blocks) + d + struct.pack('<I', len(d)) + b'SEFT'
MS = str(int(WHEN.replace(tzinfo=timezone.utc).timestamp() * 1000)).encode()
UTC = (0x0a01, block(0x0a01, b'Image_UTC_Data', MS))
EXTRA = [(0x0100, block(0x0100, b'SoundShot_000', b'\x00\x01' * 600)), (0x0ab0, block(0x0ab0, b'DualShot_DepthMap_1', b'\x7f' * 3000))]
def samsung_jpg(jpg, mov, extra=()):
    return jpg + trailer([UTC, *extra, (0x0a30, block(0x0a30, b'MotionPhoto_Data', mov))])
def with_extra(heic, extra):
    """put more records in front of those in the 'sefd' box of a Samsung HEIC"""
    m, s = heic.rfind(b'mpvd') - 4, heic.rfind(b'sefd') - 4; body = heic[s + 8:]
    at = body.index(b'SEFH'); mark = body.index(b'mpv2')
    new = trailer([UTC, *extra, (0x0a30, block(0x0a30, b'MotionPhoto_Data', body[mark:at]))])
    box = struct.pack('>I', len(new) + 8) + b'sefd' + new; grown = len(box) - (len(heic) - s)
    return heic[:m] + struct.pack('>I', struct.unpack('>I', heic[m:m + 4])[0] + grown) + heic[m + 4:s] + box
def dated(data, when):
    ms = str(int(when.replace(tzinfo=timezone.utc).timestamp() * 1000)).encode()
    return data.replace(WHEN.strftime('%Y:%m:%d %H:%M:%S').encode(), when.strftime('%Y:%m:%d %H:%M:%S').encode()).replace(MS, ms)
def save(folder, name, data): open(os.path.join(folder, name), 'wb').write(data)

tmp = os.path.join(OUT, 'base'); few = os.path.join(OUT, 'few'); os.makedirs(tmp, exist_ok=True); os.makedirs(few, exist_ok=True)
base = []
for n in range(6):
    j, h, v = (os.path.join(tmp, f'{n}{e}') for e in ('.jpg', '.HEIC', '.MOV'))
    size = (4032, 3024) if n % 2 == 0 else (3024, 4032)
    scene(n, *size, .5).save(j, quality=90)
    t = WHEN.strftime('%Y:%m:%d %H:%M:%S')
    sh('exiftool', '-q', '-overwrite_original', '-Make=samsung', '-Model=SM-S918B', '-Software=drawn by make-samples.py', f'-DateTimeOriginal={t}', f'-CreateDate={t}',
       '-OffsetTimeOriginal=+00:00', *(['-GPSLatitude=0.5', '-GPSLatitudeRef=N', f'-GPSLongitude={n + 1}.25', '-GPSLongitudeRef=W'] if n != 5 else []), j)
    sh('sips', '-s', 'format', 'heic', j, '--out', h); clip(n, v, sound=n != 4)
    out = os.path.join(tmp, f'{n}_s.heic'); os.path.exists(out) and os.remove(out)
    sh(CLI, 'to-samsung', h, v, '-o', out, '--allow-mismatch')
    base.append((open(j, 'rb').read(), open(h, 'rb').read(), open(v, 'rb').read(), open(out, 'rb').read()))
J, H, V, S = zip(*base); day = datetime(2023, 8, 31, 17, 47, 15)
save(few, '20230831_174715.heic', dated(S[0], day))
save(few, '20230901_080102.heic', dated(S[1], datetime(2023, 9, 1, 8, 1, 2)))
save(few, '20190812_091455(0)_副本_从旧手机导入_最终版_v2.jpg', dated(samsung_jpg(J[2], V[2]), datetime(2019, 8, 12, 9, 14, 55)))
save(few, '20210503_184522.jpg', dated(samsung_jpg(J[3], V[3]), datetime(2021, 5, 3, 18, 45, 22)))
save(few, '20220214_120000.heic', dated(S[4], datetime(2022, 2, 14, 12)))                      # clip without sound
save(few, '20230505_101010.heic', dated(with_extra(S[5], EXTRA), datetime(2023, 5, 5, 10, 10, 10)))  # sound shot and depth
save(few, '20230506_101010.jpg', dated(samsung_jpg(J[0], V[0], EXTRA), datetime(2023, 5, 6, 10, 10, 10)))
save(few, '20230115_220810.jpg', dated(J[1], datetime(2023, 1, 15, 22, 8, 10)))                # ordinary, Samsung name
save(few, 'IMG_0001.HEIC', dated(H[2], datetime(2023, 1, 16, 8)))                              # ordinary
bad = bytearray(dated(samsung_jpg(J[4], V[4]), datetime(2022, 3, 3, 3, 3, 3))); at = bad.rfind(b'moov'); bad[at - 4:at + 400] = b'\x55' * 404
save(few, '20220303_030303.jpg', bytes(bad))                                                    # clip damaged
save(few, '20220304_030303.heic', dated(S[3], datetime(2022, 3, 4, 3, 3, 3))[:-60000])           # cut short
if COUNT:
    many = os.path.join(OUT, 'many'); os.makedirs(many, exist_ok=True); rnd = random.Random(1); t = datetime(2018, 1, 1)
    small = [(j, h, v, s) for j, h, v, s in base]
    for i in range(COUNT):
        t += timedelta(seconds=rnd.randrange(3000, 90000)); j, h, v, s = small[i % 6]; name = t.strftime('%Y%m%d_%H%M%S'); k = i % 20
        if k < 4: save(many, name + '.heic', dated(s, t))
        elif k < 6: save(many, name + '.jpg', dated(samsung_jpg(j, v), t))
        elif k < 15: save(many, name + '.heic', dated(h, t))
        else: save(many, f'IMG_{i:05}.HEIC', dated(h, t))
print('done', OUT)

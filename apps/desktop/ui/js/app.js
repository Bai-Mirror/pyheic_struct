/* 界面。程序在哪一步、每个数是多少，全由 Rust 那边说（state 事件），这里只管画出来，把点击送回去。
   所有文件名和路径都经过 esc()，页面里没有一处直接拼进去的外来文字。 */
(function () {
  'use strict';
  var root = document.documentElement, call = window.__TAURI__.core.invoke, listen = window.__TAURI__.event.listen;
  var $ = function (s, p) { return (p || document).querySelector(s); }, $$ = function (s, p) { return [].slice.call((p || document).querySelectorAll(s)); };
  var main = $('#main'), W = names();

  /* ---------- 图标（1.5px 线，24 网格） ---------- */
  var I = {
    ok: '<circle cx="12" cy="12" r="9"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
    warn: '<path d="M12 4 3 19h18L12 4Z"/><path d="M12 10v4M12 16.5v.5"/>',
    bad: '<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6m0-6-6 6"/>',
    info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.5v.5"/>',
    folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z"/>',
    image: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="1.5"/><path d="m21 16-5-5-8 8"/>',
    right: '<path d="M5 12h14m-6-6 6 6-6 6"/>',
    left: '<path d="M19 12H5m6-6-6 6 6 6"/>',
    chevron: '<path d="m9 6 6 6-6 6"/>',
    copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V6a2 2 0 0 1 2-2h8"/>',
    pause: '<path d="M9 5v14M15 5v14"/>',
    play: '<path d="M7 5v14l12-7L7 5Z"/>',
    sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5"/>',
    moon: '<path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z"/>',
    search: '<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>',
    drop: '<path d="M12 4v11m-5-5 5 5 5-5M5 20h14"/>',
    lock: '<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
    disk: '<path d="M4 14 6.5 6h11L20 14v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4Z"/><path d="M4 14h16M8 16.5h.01"/>',
    shield: '<path d="M12 3 5 6v6c0 4.5 3 7.5 7 9 4-1.5 7-4.5 7-9V6l-7-3Z"/>',
    offline: '<path d="M3 3l18 18M8.5 16.5a5 5 0 0 1 7 0M5 13a10 10 0 0 1 4-2.5M19 13a10 10 0 0 0-5-2.8M12 20h.01"/>',
    retry: '<path d="M4 12a8 8 0 1 0 2.5-5.8M4 4v4.5h4.5"/>',
    phone: '<rect x="7" y="3" width="10" height="18" rx="2"/><path d="M11 18h2"/>',
    reveal: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z"/><path d="m10 14 2 2 3-4"/>',
    skip: '<circle cx="12" cy="12" r="9"/><path d="M8 12h8"/>',
    clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    split: '<path d="M4 12h6l4-5h6M10 12l4 5h6"/>',
    merge: '<path d="M20 12h-6l-4-5H4M14 12l-4 5H4"/>',
    swap: '<path d="M5 9h14m-4-4 4 4M19 15H5m4 4-4-4"/>'
  };
  /* 小标志，和网站页头同一个（design/icon/final/网站/mark.svg），颜色跟着文字 */
  var MARK = '<svg class="zy-mark" viewBox="0 0 28 28" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><g transform="rotate(-10 14 14)"><rect x="7.75" y="7.75" width="12.5" height="12.5" rx="2.6"/><path d="M7.75 15.95C9.83 13.71 12.05 14.29 14 16.68C15.67 18.69 18.17 16.24 20.25 15.46"/><circle fill="currentColor" stroke="none" cx="11.32" cy="11.45" r="1.6"/></g><path d="M15.14 3.35A9.5 9.5 0 0 1 23.62 9.28M11.54 24.51A9.5 9.5 0 0 1 4.96 19.91"/></svg>';
  function ic(n, cls) { return '<svg class="rn-icon' + (cls ? ' ' + cls : '') + '" viewBox="0 0 24 24" aria-hidden="true">' + I[n] + '</svg>'; }

  /* ---------- 小零件 ---------- */
  /* 会一直变的字：不重画整页，只换这一处，焦点和选中的字就不会丢 */
  function live(id, text) { return '<span data-live="' + id + '">' + text + '</span>'; }
  function btn(kind, text, attrs, icon) { return '<button type="button" class="rn-btn' + (kind ? ' rn-btn--' + kind : '') + '" ' + (attrs || '') + '>' + (icon ? ic(icon) : '') + text + '</button>'; }
  function act(name) { return 'data-act="' + name + '"'; }
  function row(o, any) {
    var tag = o.act ? 'button type="button" data-act="' + o.act + '"' : 'div';
    return '<li><' + tag + ' class="rn-row">' + ic(o.icon, o.tone ? 'zy-row-icon--' + o.tone : '') +
      '<span class="rn-row__main"><span class="rn-row__title">' + o.title + '</span>' + (o.meta ? '<span class="rn-row__meta">' + o.meta + '</span>' : '') + (o.extra || '') + '</span>' +
      '<span class="rn-row__trail">' + (o.count != null ? '<span class="zy-count">' + (o.live ? live(o.live, o.count) : o.count) + (o.unit ? '<small>' + o.unit + '</small>' : '') + '</span>' : '') + (o.act ? ic('chevron') : (any ? '<span class="zy-nochev" aria-hidden="true"></span>' : '')) + '</span>' +
      '</' + (o.act ? 'button' : 'div') + '></li>';
  }
  function list(rows) { rows = rows.filter(Boolean); var any = rows.some(function (r) { return r.act; }); return '<ul class="rn-list">' + rows.map(function (r) { return row(r, any); }).join('') + '</ul>'; }
  function tag(tone, text) { var i = { success: 'ok', warning: 'warn', danger: 'bad' }[tone]; return '<span class="rn-tag rn-tag--' + (tone || 'outline') + '">' + (i ? ic(i) : '') + text + '</span>'; }
  function flowTo(iphone) {
    var one = t('一个文件', 'one file'), ph = t('照片', 'photo');
    return '<span class="zy-flow">' + (iphone
      ? '<span class="rn-tag">' + one + '</span>' + ic('right') + '<span class="rn-tag rn-tag--accent">' + ph + '</span><span class="rn-tag rn-tag--accent">MOV</span>'
      : '<span class="rn-tag">' + ph + '</span><span class="rn-tag">MOV</span>' + ic('right') + '<span class="rn-tag rn-tag--accent">' + one + '</span>') + '</span>';
  }
  function banner(tone, title, text, role) { return '<div class="rn-banner rn-banner--' + tone + '" role="' + (role || 'status') + '">' + ic({ success: 'ok', warning: 'warn', danger: 'bad', secondary: 'info' }[tone]) + '<div class="rn-banner__body">' + (title ? '<strong class="rn-banner__title">' + title + '</strong>' : '') + text + '</div></div>'; }
  function path(p) { return '<p class="rn-numeric zy-path">' + esc(p) + '</p>'; }
  function well(label, p, id) { return '<div class="rn-well"><span class="rn-caption">' + label + '</span><p class="rn-numeric zy-path">' + (id ? live(id, esc(p)) : esc(p)) + '</p></div>'; }
  function h1(x) { return '<h1 class="rn-title" tabindex="-1">' + x + '</h1>'; }
  function h2(x) { return '<h2 class="rn-heading">' + x + '</h2>'; }
  function kicker(x) { return '<p class="rn-caption zy-kicker">' + x + '</p>'; }
  function actions() { return '<div class="zy-actions">' + [].join.call(arguments, '') + '</div>'; }
  function kbd(x) { return '<span class="zy-kbd">' + x + '</span>'; }
  function cap(x) { return '<span class="rn-caption">' + x + '</span>'; }
  function stage(hero, detail) { return '<div class="zy-stage zy-stage--split"><section class="zy-hero">' + hero + '</section><section class="zy-detail">' + detail + '</section></div>'; }
  function last(p) { return p.split(/[\\/]/).filter(Boolean).pop() || p; }
  function join(a) { a = a.filter(Boolean); return zh ? a.join('，') : a.join(', '); }

  /* ---------- 现在的样子 ---------- */
  var S = null, view = 'main', dlg = null, drag = null, dest = null, licences = '', acting = false;
  var P = { kinds: [], text: '', page: null, more: 0 };

  function sum(o) { return Object.keys(o || {}).reduce(function (a, k) { return a + o[k]; }, 0); }
  function kindsText(o) { return join(Object.keys(o).map(function (k) { return problem(k)[0] + ' ' + photos(o[k]); })); }
  function lossText(o) { return join(Object.keys(o).map(function (k) { return loss(k)[0] + ' ' + photos(o[k]); })); }
  /* 换个地方就有救的那几种 */
  var MOVE = ['dest_refused', 'too_long'];
  function movable() { return S.stage === 'finished' && MOVE.some(function (k) { return S.tally.failed_by[k]; }); }
  function pct() { return S.live.total ? Math.floor((S.live.done + S.live.failed) * 100 / S.live.total) : 0; }
  function tallyPct() { return S.tally.total ? Math.floor((S.tally.done + S.tally.failed) * 100 / S.tally.total) : 0; }

  function promises() {
    return list([
      { icon: 'shield', tone: 'accent', title: t('原片不动', 'Originals stay as they are'), meta: t('不删、不移动、不覆盖。新文件另放一个文件夹。', 'Never deleted, moved or replaced. New files go into a folder of their own.') },
      { icon: 'offline', tone: 'accent', title: t('不联网', 'Offline'), meta: t('不上传，不收集数据。', 'Nothing is uploaded, nothing is collected.') },
      { icon: 'image', tone: 'accent', title: t('画面原样', 'Same picture'), meta: t('照片和那一小段视频，画面都和原来一样。', 'Photo and clip keep exactly the picture they had.') },
      { icon: 'swap', tone: 'accent', title: t('三星和 iPhone 互转', 'Samsung and iPhone, both ways'), meta: t('小米、华为即将支持。', 'Xiaomi and Huawei are coming.') }
    ]);
  }
  function lossRow(done) {
    var T = S.tally; if (!T.keep) { return null; }
    var what = lossText(T.keep_by);
    return done
      ? { icon: 'warn', tone: 'warning', title: t(photos(T.keep) + '丢了一点东西', photos(T.keep) + ' lost something'), meta: what + t('。原片里都还在，建议留着原片。', '. It is all still in the originals, so keep them.'), act: 'losses' }
      : { icon: 'warn', tone: 'warning', title: t('其中 ' + photos(T.keep) + '会丢一点东西', photos(T.keep) + ' will lose something'), meta: what + t('，新文件里放不下。画面不受影响，建议留着原片。', ': the new files have no place for it. The picture is not affected. Keep the originals.'), count: num(T.keep), unit: t('张', ''), act: 'losses' };
  }
  /* 提示不是丢失，和上面分开说。安卓相册可能认不出的单独一行，其余的合在一起 */
  var ODD = 'android_mark_unusual';
  function hintRows(done) {
    var by = S.tally.hint_by, n = by[ODD], rest = Object.keys(by).filter(function (k) { return k !== ODD; });
    return [
      n && { icon: 'info', tone: 'accent', title: t((done ? '' : '其中 ') + photos(n) + '可能被安卓相册当成普通照片', photos(n) + ' may be listed as ordinary on Android'), meta: t('照片自带的说明信息写法少见，转好以后可能认不出是会动的。照片和视频都在，不算丢失。', 'Their own description has an unusual form, so Android’s media library may not see that they move. Picture and video are both there; this is not a loss.'), count: num(n), unit: t('张', ''), act: 'hints:' + ODD },
      rest.length && { icon: 'info', title: t('另外说一声', 'Good to know'), meta: join(rest.map(function (k) { return hint(k)[0] + ' ' + photos(by[k]); })) + t('。这些不算丢失。', '. These are not losses.'), act: 'hints' }
    ];
  }
  function skippedRow() {
    var c = S.counts, n = c.plain + 2 * c.live + c.videos + c.others;
    var meta = [c.plain && t('普通照片 ' + photos(c.plain), num(c.plain) + ' ordinary'), c.live && t('以前从三星转好的实况照片 ' + pairs(c.live), pairs(c.live) + ' converted from Samsung earlier'), c.videos && t('视频 ' + num(c.videos) + ' 个', many(c.videos, 'movie')), c.others && t('不是照片的文件 ' + num(c.others) + ' 个', many(c.others, 'other file'))];
    var left = [c.ours && t('以前转好的文件夹 ' + num(c.ours) + ' 个', many(c.ours, 'folder') + ' of earlier results'), c.links && t('链接 ' + num(c.links) + ' 个', many(c.links, 'link')), c.hidden && t('隐藏文件夹 ' + num(c.hidden) + ' 个', many(c.hidden, 'hidden folder'))].filter(Boolean);
    if (!n && !left.length) { return null; }
    return { icon: 'skip', title: t('不用转', 'Nothing to do'), meta: join(meta) + (n ? t('。', '. ') : '') + (left.length ? t('没进去看：', 'Not looked into: ') + join(left) + t('。', '.') : ''), count: num(n), unit: t('个', '') };
  }
  /* 内容一样的几份只转一份，按内容认，不看文件名 */
  function twinRow() {
    var n = S.counts.twins; if (!n) { return null; }
    return { icon: 'copy', title: t('内容一样的，只转一份', 'Same content, converted once'), meta: t('还有 ' + photos(n) + '和别的一模一样，不重复转。', 'Exact copies of others in here. They are not converted again.'), count: num(n), unit: t('张', '') };
  }
  function knownRow() {
    var n = S.tally.known; if (!n) { return null; }
    return { icon: 'ok', tone: 'success', title: t('其中 ' + photos(n) + '以前转过', photos(n) + ' were converted before'), meta: t('按内容认出来的，用的是原来那份，没有重复存。', 'Recognised by their content. The earlier files are used, nothing was stored twice.'), count: num(n), unit: t('张', '') };
  }
  function spoiledRow() {
    var n = S.tally.spoiled; if (!n) { return null; }
    return { icon: 'warn', tone: 'warning', title: t('有 ' + photos(n) + '以前那份坏了', photos(n) + ' had a damaged earlier file'), meta: t('已经另存了一份好的，坏的没动。点开看是哪几个文件。', 'A good one was made. The damaged ones were left alone; open this to see which.'), count: num(n), unit: t('张', ''), act: 'losses:earlier_spoiled' };
  }
  function beforeRows() {
    var b = S.tally.before_by;
    return Object.keys(b).map(function (k) {
      var x = problem(k); return { icon: { danger: 'bad', warning: 'warn' }[x[1]] || 'info', tone: x[1], title: x[0], meta: k === 'half' ? t('只有照片没有 MOV，或者反过来。先不转。', 'Photo without MOV, or the other way round. Left out for now.') : k === 'broken' ? t('可能没拷完。先不转。', 'Probably not copied completely. Left out for now.') : x[2], count: num(b[k]), unit: t('个', ''), act: 'problems:' + k };
    });
  }
  function soFar(T) {
    var left = T.total - T.done - T.failed;
    return list([
      { icon: 'ok', tone: 'success', title: t('转好', 'Converted'), meta: t('已经在新文件夹里，可以先用。', 'In the new folder already, ready to use.'), count: num(T.done), live: 'done', unit: t('张', '') },
      T.failed && { icon: 'bad', tone: 'danger', title: t('没转成', 'Not converted'), meta: t('原片没动。转完可以只重试这些。', 'The originals are untouched. You can try just these again afterwards.'), count: num(T.failed), live: 'failed', unit: t('张', ''), act: 'problems' },
      { icon: 'clock', title: t('还没轮到', 'Still to do'), count: num(left), live: 'left', unit: t('张', '') }
    ]);
  }
  function progress(T, p, tone, text) {
    return '<div class="zy-big"><span class="rn-figure">' + live('sum', num(T.done + T.failed)) + '</span><span class="rn-body">/ ' + photos(T.total) + '</span></div>' +
      '<div class="zy-progress"><span class="rn-progress' + (tone ? ' rn-progress--' + tone : '') + '" role="progressbar" aria-label="' + t('转了多少', 'Progress') + '" aria-valuemin="0" aria-valuemax="100" data-bar><span></span></span><p class="rn-caption">' + live('note', text) + '</p></div>';
  }

  /* ---------- 每一步 ---------- */
  function emptyView() {
    return stage(
      '<div class="rn-satin rn-satin--grand rn-has-hem"><div class="zy-satin-text"><h1 class="rn-display-compact" tabindex="-1">' + t('把照片或文件夹拖进来', 'Drop photos or folders here') + '</h1><p class="rn-body">' + t('三星动态照片和 iPhone 实况照片互相转。往哪边转，程序自己认，混在一起也行。', 'Turns Samsung motion photos into iPhone Live Photos and back. It sees by itself which way each one goes, even in a mix.') + '</p></div><span class="rn-hem" aria-hidden="true"></span></div>' +
      actions(MAC ? btn('primary', t('选照片或文件夹…', 'Choose Photos or Folders…'), act('pick:both'), 'folder') : btn('primary', t('选文件夹…', 'Choose Folders…'), act('pick:folder'), 'folder') + btn('outline', t('选照片…', 'Choose Photos…'), act('pick:files'), 'image'), kbd(W.open)),
      h2(t('放心拖', 'Safe to drop')) + promises());
  }
  function dragView() {
    var a = [drag[0] && (zh ? num(drag[0]) + ' 个文件夹' : num(drag[0]) + (drag[0] === 1 ? ' folder' : ' folders')), drag[1] && files(drag[1])];
    var busy = S.stage === 'working' || S.stage === 'scanning' || S.import.running;
    return '<div class="zy-stage zy-stage--fill"><div class="rn-card rn-stitch zy-drop">' + ic(busy ? 'clock' : 'drop') + '<h1 class="rn-title" tabindex="-1">' + (busy ? t('这一批还没忙完', 'Still busy with the last ones') : t('松手，开始查', 'Let go to start looking')) + '</h1><p class="rn-body">' + (busy ? t('等它停下来，再拖新的进来。', 'Wait until it is done, then drop new ones.') : t('拖进来 ', '') + a.filter(Boolean).join(t('、', ' and ')) + t('。原片不动。', '. The originals stay as they are.')) + '</p></div></div>';
  }
  function scanningView() {
    var c = S.scan;
    return stage(kicker(t('只是看，不改任何文件。查完会停在这里等你。', 'Only looking, nothing is changed. It will wait for you afterwards.')) + h1(t('正在查有哪些照片', 'Looking for photos')) +
      '<div class="zy-big"><span class="rn-figure">' + live('files', num(c.files)) + '</span><span class="rn-body">' + t('个文件查过了', 'files looked at') + '</span></div>' +
      '<div class="rn-loading"><span class="rn-spinner" aria-hidden="true"></span>' + t('还在查，总数要查完才知道', 'Still looking. The total is known at the end.') + '</div>' + well(t('正在查', 'Looking in'), c.folder, 'folder') + actions(btn('outline', t('不查了', 'Stop Looking'), act('cancel'))),
      h2(t('已经找到', 'Found so far')) + list([
        { icon: 'split', tone: 'accent', title: t('三星动态照片，能转成实况照片', 'Samsung motion photos'), count: num(c.to_iphone), live: 'a', unit: t('张', '') },
        { icon: 'merge', tone: 'accent', title: t('实况照片，能转成三星动态照片', 'iPhone Live Photos'), count: num(c.to_samsung), live: 'b', unit: t('对', '') },
        { icon: 'skip', title: t('普通照片，不用转', 'Ordinary photos, nothing to do'), count: num(c.plain), live: 'c', unit: t('张', '') },
        { icon: 'warn', tone: 'warning', title: t('有点问题', 'Something is wrong'), meta: t('文件不完整、不支持、没权限。查完可以细看。', 'Incomplete, not supported or no permission. Details afterwards.'), count: num(c.trouble), live: 'd', unit: t('个', '') }
      ]));
  }
  function destBlock() {
    var d = S.dest, lab = '<span class="rn-label">' + t('新文件放在', 'New files go to') + '</span>';
    if (!d || d.problem) {
      return '<div class="zy-dest">' + lab + '<div class="rn-well"><p class="rn-caption">' + (d ? t('原文件夹旁边不能新建文件夹。选一个能放的地方。', 'No folder can be made next to the originals. Choose a place.') : t('还没选。', 'Not chosen yet.')) + '</p></div></div>';
    }
    var tight = d.free != null && d.free < d.need;
    return '<div class="zy-dest">' + lab + '<div class="rn-well">' + path(d.path) + '</div><div class="zy-dest__row"><p class="rn-caption">' +
      (d.parent ? t('在你选的地方新建的文件夹', 'A new folder in the place you chose') : t('另外新建的文件夹', 'A new folder')) + t('，子文件夹照原样排。大约要 ', ', with the same subfolders. Needs about ') + bytes(d.need) + (d.free != null ? t('，这块盘还剩 ', '; free on this disk: ') + bytes(d.free) : '') + t('。', '.') + '</p>' + btn('outline', t('换个地方…', 'Change…'), act('dest')) + '</div>' +
      (tight ? banner('warning', t('这块盘可能不够放', 'This disk may be too small'), t('可以换个地方，也可以先开始：满了会自己停下，转好的都在。以前转过的不占新地方。', 'Choose another place, or start anyway: it stops when the disk is full and keeps what is done.')) : '') + '</div>';
  }
  function reviewView() {
    var T = S.tally, c = S.counts, looked = t('查了 ' + files(c.files) + '，用了 ' + span(S.scan_ms), 'Looked at ' + files(c.files) + ' in ' + span(S.scan_ms));
    if (!T.total) {
      var bad = beforeRows();
      return '<div class="zy-stage zy-stage--one"><div class="rn-card rn-stitch"><div class="rn-empty">' + ic('image') + '<h1 class="rn-empty__title rn-title-compact" tabindex="-1">' + t('这里面没有能转的', 'Nothing to convert here') + '</h1><p class="rn-empty__text">' + looked + t('。', '. ') + (bad.length ? t('有问题的在下面，处理好再查一遍。', 'Those with a problem are below.') : t('都不用动。', 'Nothing needs to be done.')) + '</p>' + btn('soft', t('换一批', 'Choose Others'), act('reset')) + '</div></div>' + list([skippedRow()].concat(bad)) + (bad.length ? actions(btn('outline', t('再查一遍', 'Look Again'), act('rescan'), 'retry')) : '') + '</div>';
    }
    var ready = S.dest && !S.dest.problem;
    var go = ready ? btn('primary', t('开始转 ' + photos(T.total), 'Convert ' + photos(T.total)), act('start')) + kbd(W.start) : btn('primary', t('选放哪…', 'Choose a Place…'), act('dest'), 'folder');
    var hero = kicker(looked) + h1(t('找到 ' + photos(T.total) + '能转的', photos(T.total) + ' to convert')) + destBlock() + actions(go, btn('', t('换一批', 'Choose Others'), act('reset')), cap(t('原片不删、不移动、不覆盖。中途可以暂停。', 'Originals are never deleted, moved or replaced. You can pause any time.')));
    var rows = S.first.length ? S.first.map(function (f) { return { icon: 'image', tone: 'accent', title: '<span class="rn-numeric">' + esc(f[0]) + '</span>', extra: flowTo(f[2] === 'iphone'), count: bytes(f[1]) }; }) : [
      T.to_iphone && { icon: 'split', tone: 'accent', title: t('三星动态照片，转成实况照片', 'Samsung motion photos become Live Photos'), extra: flowTo(true), count: num(T.to_iphone), unit: t('张', '') },
      T.to_samsung && { icon: 'merge', tone: 'accent', title: t('实况照片，转成三星动态照片', 'Live Photos become Samsung motion photos'), meta: t('照片和 MOV 按编号配对，不看文件名。', 'Photo and MOV are paired by their number, not by name.'), extra: flowTo(false), count: num(T.to_samsung), unit: t('对', '') }
    ];
    return stage(hero, h2(S.first.length ? t('这 ' + photos(T.total), 'These ' + photos(T.total)) : t('里面有什么', 'What is in there')) + list(rows.concat([lossRow(false)], hintRows(false), [twinRow(), skippedRow()], beforeRows())));
  }
  function workingView() {
    var l = S.live, left = l.total - l.done - l.failed, note = pct() + '%';
    if (S.closing) { note = t('等手上这几张收尾，马上就关。', 'Finishing the current files, then closing.'); }
    else if (acting) { note = t('等手上这几张转完就停。', 'Stopping after the current files.'); }
    else if (l.ms > 3000 && l.bytes > 0 && left > 0) { note += t('，', ', ') + rough(l.bytes_left * l.ms / l.bytes) + t('。', '.'); }
    return stage(kicker(t('可以直接关窗口，下次打开接着转。', 'You can just close the window. Next time it goes on from here.')) + h1(t('正在转', 'Converting')) + progress(l, pct(), '', note) + well(t('正在转', 'Working on'), l.current, 'current') + actions(btn('soft', t('暂停', 'Pause'), act('pause') + (acting || S.closing ? ' disabled' : ''), 'pause'), kbd(W.pause)), h2(t('到现在', 'So far')) + soFar(l));
  }
  function stoppedView() {
    var T = S.tally, why = S.stop, at = tallyPct() + '%', left = T.total - T.done - T.failed;
    var text = t(at + '，还剩 ' + photos(left) + '。', at + ', ' + photos(left) + ' left.'), here = btn('', t('到此为止', 'Stop Here'), act('here')), go = t('接着转', 'Go On');
    var side = h2(t('到现在', 'So far')) + soFar(T), dst = S.dests[S.dests.length - 1] || '';
    var stop = t('转到 ' + at + ' 停下了。', 'Stopped at ' + at + '.');
    if (why === 'dest_denied' || why === 'dest_gone' || why === 'disk_full') {
      var x = {
        dest_denied: [t('新文件夹写不进去', 'The new folder cannot be written to'), t('新文件夹写不进去：没权限', 'No permission to write there'), t('原片没动，也没有留下半截的新文件。换个地方放，再接着转。', 'The originals are untouched and no half-written files are left. Choose another place and go on.'), t('换个地方再试', 'Choose Another Place…'), t('再试一次', 'Try Again')],
        dest_gone: [t('放新文件的地方不见了', 'The new folder is gone'), t('可能是盘拔掉了，或者文件夹被移走了', 'The disk may be unplugged, or the folder was moved'), t('原片没动。把盘接回来接着转，或者换个地方放剩下的。', 'The originals are untouched. Connect the disk again, or put the rest somewhere else.'), t('换个地方接着转', 'Put the Rest Elsewhere…'), t('接好了，接着转', 'It Is Back, Go On')],
        disk_full: [t('磁盘满了，先停一下', 'The disk is full'), t('新文件夹所在的盘没地方了', 'No space left where the new files go'), t('转好的 ' + photos(T.done) + '都在，原片没动，没有留下半截的新文件。腾出大约 ' + bytes(T.bytes_left) + '，或者换个地方放，再接着转。', photos(T.done) + ' are safe, the originals are untouched, and no half-written files are left. Free about ' + bytes(T.bytes_left) + ', or put the rest elsewhere.'), t('换个地方接着转', 'Put the Rest Elsewhere…'), t('腾好了，接着转', 'Made Space, Go On')]
      }[why];
      return stage(kicker(T.done ? stop : t(photos(T.total) + '，一张都还没转。', 'None of the ' + photos(T.total) + ' yet.')) + h1(x[0]) + (T.done ? progress(T, tallyPct(), 'danger', text) : '') + banner('danger', x[1], x[2], 'alert') + well(t('放新文件的地方', 'Place for the new files'), dst) + actions(btn('primary', x[3], act('dest')), btn('outline', x[4], act('start')), here), side);
    }
    if (why === 'source_gone' || why === 'journal') {
      var y = why === 'journal' ? [t('记不了账，先停一下', 'Cannot keep notes'), t('这台电脑自己的盘可能满了', 'This computer’s own disk may be full'), t('照样要记下转到了哪一张。腾出一点地方，再接着转。原片没动，转好的都在。', 'Still Moves has to note how far it got. Free some space, then go on. The originals are untouched.'), t('腾好了，接着转', 'Made Space, Go On')]
        : [t('原片所在的地方不见了', 'The originals are gone'), t('可能是盘拔掉了，或者文件夹被移走了', 'The disk may be unplugged, or the folder was moved'), t('转好的 ' + photos(T.done) + '都在。把盘接回来，再接着转。', photos(T.done) + ' are safe. Connect the disk again, then go on.'), t('接好了，接着转', 'It Is Back, Go On')];
      return stage(kicker(stop) + h1(y[0]) + progress(T, tallyPct(), 'danger', text) + banner('danger', y[1], y[2], 'alert') + (why === 'journal' ? '' : well(t('原片在', 'Originals'), S.source)) + actions(btn('primary', y[3], act('start'), 'play'), here), side);
    }
    return stage(kicker(t('停在这里也没关系，转好的都能用。', 'It is fine to stop here. Everything converted so far can be used.')) + h1(t('已暂停', 'Paused')) + progress(T, tallyPct(), '', text) + actions(btn('primary', go, act('start'), 'play'), here, kbd(W.pause)), side);
  }
  function resumeView() {
    var T = S.tally, left = T.total - T.done - T.failed;
    return stage(kicker(t('上次关掉的时候，这一批还没转完。', 'The last batch was not finished.')) + h1(t('接着上次转', 'Go On From Last Time')) + progress(T, tallyPct(), '', t('还剩 ' + photos(left) + '。转过的会认出来，不重复转。原片没动。', photos(left) + ' left. Nothing is done twice. The originals are untouched.')) +
      '<div class="zy-dest"><span class="rn-label">' + t('新文件放在', 'New files go to') + '</span><div class="rn-well">' + path(S.dests[S.dests.length - 1] || '') + '</div></div>' +
      actions(btn('primary', t('接着转', 'Go On'), act('start'), 'play'), btn('', t('不转了，换一批', 'Choose Others'), act('reset'))), h2(t('上次到这里', 'Last time')) + soFar(T));
  }
  function importButton(primary) {
    var m = S.import, T = S.tally, left = T.done_iphone - T.imported;
    if (!MAC || !T.done_iphone) { return ''; }
    if (m.running) { return btn(primary ? 'primary' : 'outline', live('imp', t('正在导入 ', 'Importing ') + num(m.done) + ' / ' + num(m.total)), 'disabled'); }
    if (left <= T.unsure) { return btn('outline', T.unsure ? t('能导的都导入了', 'Everything else is in Photos') : t('都导入“照片”了', 'All in Photos'), 'disabled', 'ok'); }
    return btn(primary ? 'primary' : 'outline', T.imported ? t('接着导入“照片”', 'Import the Rest to Photos') : t('导入“照片”', 'Import to Photos'), act('import'));
  }
  /* 导入以后要说的话：和账本上记的一致 */
  function importNote() {
    var m = S.import, T = S.tally, drag = t('在访达里显示，把照片和 MOV 两个文件一起选中，拖进“照片”。', 'Show the files in Finder, select photo and MOV together, and drag them into Photos.');
    if (!MAC || m.running) { return ''; }
    var out = '';
    if (m.error === 'denied') { out += banner('warning', t('系统没让照样往“照片”里放', 'Photos did not let Still Moves in'), t('在“系统设置 → 隐私与安全性 → 照片”里打开照样，再点一次。也可以', 'Allow it in System Settings → Privacy & Security → Photos and try again. Or: ') + drag, 'alert'); }
    else if (m.error === 'notes') { out += banner('danger', t('记不了账，先停下了', 'Cannot keep notes, so it stopped'), t('导过哪几张要先记下来，免得存两遍。这台电脑的盘可能满了，腾出一点地方再点一次。', 'What was imported has to be noted first, so that nothing is stored twice. This computer’s disk may be full. Free some space and try again.'), 'alert'); }
    else if (m.refused) { out += banner('danger', t('“照片”没收下 ' + photos(m.refused), 'Photos did not take ' + photos(m.refused)), t('收下的都记着，不会再导一遍。可以再点一次，只导没收下的。也可以', 'What it took is noted and not added again. Try again for the others. Or: ') + drag + ' <span class="rn-caption">' + esc(m.error || '') + '</span>', 'alert'); }
    if (m.spoiled) { out += banner('danger', t('有 ' + photos(m.spoiled) + '的新文件坏了，没导入', photos(m.spoiled) + ' not imported: the new files are damaged'), t('转好以后内容又变了，可能是盘有问题。原片没动。把原来的文件夹再拖进来转一次，会另存一份好的。', 'Their content changed after they were made; the disk may be failing. The originals are untouched. Drop the original folder again and a good one will be made.'), 'alert'); }
    if (T.unsure) { out += banner('warning', t('有 ' + photos(T.unsure) + '说不准进没进“照片”', photos(T.unsure) + ' may or may not be in Photos'), t('导到一半程序断了。为了不存两遍，没有再导：', 'The program ended in the middle. To avoid storing it twice, it was not added again: ') + '<span class="rn-numeric">' + esc(T.unsure_name || '') + '</span>' + t('。到“照片”里看一眼，没有就自己拖进去。', '. Have a look in Photos, and drag it in if it is missing.')); }
    return out;
  }
  function nextRows() {
    var T = S.tally;
    return [
      T.done_iphone && { icon: 'phone', tone: 'accent', title: t('给 iPhone 的 ' + photos(T.done_iphone), photos(T.done_iphone) + ' for iPhone'), meta: MAC ? t('一键导入“照片”，导过的会记着，不会存两遍。自己拖也行：照片和 MOV 两个文件要一起拖进去。', 'Import to Photos with one click; what is in is noted and not stored twice. Or drag them in yourself: photo and MOV together.') : t('用 Mac 导入：把照片和 MOV 两个文件一起拖进“照片”。或者装 iPhone 版，直接在手机上转。', 'Import them on a Mac: drag photo and MOV into Photos together. Or use the iPhone app and convert on the phone.') },
      T.done_samsung && { icon: 'phone', tone: 'accent', title: t('给三星手机的 ' + photos(T.done_samsung), photos(T.done_samsung) + ' for Samsung'), meta: t('用数据线或网盘这类不压缩的办法发过去。', 'Send them by cable or a cloud drive, so that nothing compresses them.') },
      lossRow(true),
      T.minor && { icon: 'info', title: t(photos(T.minor) + '只少了手机的小记录', photos(T.minor) + ' lack only small notes'), meta: t('手机或相机自己用的记录，不影响画面、声音和拍摄时间。', 'Notes for the phone or camera itself. Picture, sound and date are all there.'), act: 'losses:minor' }
    ].concat(hintRows(true));
  }
  function finishedView() {
    var T = S.tally, dst = S.dests, used = span(S.ran_ms), open = T.left, places = '<div class="zy-paths">' + dst.map(path).join('') + '</div>';
    var imp = importNote();
    var rest = open ? btn('outline', t('接着转剩下的 ' + photos(open), 'Convert the other ' + num(open)), act('rest'), 'play') : '';
    var again = btn('', t('再转一批', 'Convert More'), act('reset')), show = function (p) { return btn(p ? 'primary' : 'outline', W.reveal, act('new')); };
    var bill = h2(t('这一批的账', 'The bill')) + list([
      { icon: 'ok', tone: 'success', title: t('转好', 'Converted'), count: num(T.done), unit: t('张', '') },
      T.failed && { icon: 'bad', tone: 'danger', title: t('没转成', 'Not converted'), meta: kindsText(T.failed_by) + t('。', '.'), count: num(T.failed), unit: t('张', ''), act: 'problems' },
      knownRow(), spoiledRow(), twinRow(),
      open && { icon: 'clock', title: t('还没转', 'Not tried yet'), meta: t('停下的时候还没轮到，照旧留着。', 'It was not their turn. They are still waiting.'), count: num(open), unit: t('张', '') },
      T.before && { icon: 'warn', tone: 'warning', title: t('查的时候就有问题，没去转', 'Left out from the start'), meta: join(Object.keys(T.before_by).map(function (k) { return problem(k)[0] + ' ' + num(T.before_by[k]) + t(' 个', ''); })) + t('。', '.'), count: num(T.before), unit: t('个', ''), act: 'problems' },
      skippedRow()
    ]);
    if (!T.done) {
      var one = Object.keys(T.failed_by).length === 1;
      return stage(kicker(one ? t(photos(T.failed) + '，都卡在同一个地方。', photos(T.failed) + ', all for the same reason.') : t('用了 ' + used + '。', 'Took ' + used + '.')) + h1(t('一张都没转成', 'None were converted')) + banner('danger', kindsText(T.failed_by), t('原片没动，也没有留下半截的新文件。', 'The originals are untouched and no half-written files are left.') + (one ? problem(Object.keys(T.failed_by)[0])[2] : ''), 'alert') + actions(movable() ? btn('primary', t('换个地方再试', 'Try Another Place…'), act('dest')) : '', btn(movable() ? 'outline' : 'primary', t('看问题清单', 'See the Problems'), act('problems')), rest, btn('', t('换一批', 'Choose Others'), act('reset'))), bill);
    }
    var first = h2(t('接下来', 'What next')) + list(nextRows());
    /* 都转好了，但查的时候就挑出来的那些不能只写在下面的账里 */
    var kept = T.before ? banner('warning', t('还有 ' + num(T.before) + ' 个没去转', num(T.before) + ' more were left out'), t('查的时候就有问题：', 'Something was wrong with them from the start: ') + join(Object.keys(T.before_by).map(function (k) { return problem(k)[0] + ' ' + num(T.before_by[k]) + t(' 个', ''); })) + t('。原片都还在。', '. The originals are all there.')) : '';
    if (!T.failed && !open) {
      return stage('<div class="rn-satin rn-has-hem"><div class="zy-satin-text"><h1 class="rn-display-compact" tabindex="-1">' + t(photos(T.done) + '都转好了', photos(T.done) + ' converted') + '</h1><p class="rn-body">' + t('用了 ' + used + '。原片没动，新文件在：', 'Took ' + used + '. The originals are untouched. New files:') + '</p>' + places + '</div><span class="rn-hem" aria-hidden="true"></span></div>' + kept + imp + actions(importButton(true), show(!MAC || !T.done_iphone), T.before ? btn('outline', t('看问题清单', 'See the Problems'), act('problems')) : '', again), first + bill);
    }
    var some = T.failed ? banner('warning', t('没转成的 ' + photos(T.failed) + '，原片都还在', photos(T.failed) + ' not converted; the originals are all there'), kindsText(T.failed_by) + t('。处理好以后可以只重试这些。', '. Once solved, you can try just these again.')) : '';
    return stage(kicker(t('用了 ' + used + '。新文件在“' + esc(last(dst[dst.length - 1])) + '”。', 'Took ' + used + '. New files are in “' + esc(last(dst[dst.length - 1])) + '”.')) +
      h1(T.failed ? t('转好 ' + photos(T.done) + '，' + photos(T.failed) + '没转成', photos(T.done) + ' converted, ' + num(T.failed) + ' not') : t('转好 ' + photos(T.done) + '，停在这里', photos(T.done) + ' converted, stopped here')) + some + imp +
      actions(T.failed ? btn('primary', t('看没转成的 ' + photos(T.failed), 'See the ' + photos(T.failed)), act('problems')) : '', rest, importButton(false), show(false), again), first + bill);
  }

  /* ---------- 两张清单：问题、丢了什么 ---------- */
  function mini(a, label, icon) { return '<button type="button" class="zy-mini" data-act="' + a + '" aria-label="' + label + '" title="' + label + '">' + ic(icon) + '</button>'; }
  function item(r) {
    var kind, todo, x;
    if (view === 'problems') {
      x = problem(r.code); kind = tag(x[1], x[0]);
      var more = r.code === 'half' ? (r.detail === 'no movie' ? t('缺 MOV。', 'The MOV is missing. ') : t('缺照片。', 'The photo is missing. ')) : '';
      todo = more + x[2] + (/^(unsupported|other)$/.test(r.code) && r.detail ? ' <span class="rn-caption">' + esc(r.detail) + '</span>' : '');
    } else if (view === 'hints') {
      kind = r.notes.map(function (n) { return tag('', hint(n.code)[0]); }).join('');
      todo = r.notes.map(function (n) { return hint(n.code)[1] || '<span class="rn-caption">' + esc(n.detail || n.code) + '</span>'; }).join(' ');
    } else {
      var big = r.notes.filter(function (n) { return n.important || !r.keep || n.code === 'earlier_spoiled'; }), seen = {};
      var kinds = big.map(function (n) { return n.code; }).filter(function (c) { return seen[c] ? false : (seen[c] = true); });
      kind = kinds.map(function (c) { return tag(r.keep || c === 'earlier_spoiled' ? 'warning' : '', loss(c)[0]); }).join('');
      todo = kinds.map(function (c) { return loss(c)[1]; }).join(' ') + ' <span class="rn-caption">' + esc(big.map(function (n) { return n.detail; }).join(zh ? '、' : ', ')) + '</span>';
    }
    return '<li data-row="' + r.i + '"><span class="rn-numeric zy-issue__name">' + esc(r.name) + '</span><span class="zy-issue__dir">' + esc(r.folder) + '</span><span class="zy-issue__kind">' + kind + '</span><span class="zy-issue__todo">' + todo + '</span><span class="zy-issue__acts">' + mini('copy:' + r.i, W.copy + t('路径', ' Path'), 'copy') + mini('reveal:' + r.i, W.reveal, 'reveal') + '</span></li>';
  }
  function chips() {
    var T = S.tally, n = {}, order = [];
    var put = function (k, v) { if (!n[k]) { n[k] = 0; order.push(k); } n[k] += v; };
    if (view === 'problems') { [T.failed_by, T.before_by].forEach(function (o) { Object.keys(o).forEach(function (k) { put(k, o[k]); }); }); }
    else if (view === 'hints') { Object.keys(T.hint_by).forEach(function (k) { put(k, T.hint_by[k]); }); }
    else { if (T.keep) { put('keep', T.keep); } if (T.minor) { put('minor', T.minor); } if (T.spoiled) { put('earlier_spoiled', T.spoiled); } Object.keys(T.keep_by).forEach(function (k) { put(k, T.keep_by[k]); }); }
    var name = function (k) { return view === 'problems' ? problem(k)[0] : view === 'hints' ? hint(k)[0] : k === 'keep' ? t('建议留原片', 'Keep the original') : k === 'minor' ? t('只少了小记录', 'Only small notes') : loss(k)[0]; };
    return order.map(function (k) { return '<li><button type="button" class="rn-chip" data-act="chip:' + esc(k) + '" aria-pressed="' + (P.kinds.indexOf(k) >= 0) + '">' + ic('ok') + name(k) + ' ' + num(n[k]) + '</button></li>'; }).join('');
  }
  function listView() {
    var bad = view === 'problems', tips = view === 'hints', done = S.stage !== 'review', busy = S.stage === 'working';
    var worn = !bad && P.kinds[0] === 'earlier_spoiled', title = tips ? t('提示', 'Good to know') : worn ? t('以前那份坏了的', 'Damaged earlier files') : bad ? t('问题清单', 'Problems') : S.tally.keep ? (done ? t(photos(S.tally.keep) + '丢了一点东西', photos(S.tally.keep) + ' lost something') : t(photos(S.tally.keep) + '会丢一点东西', photos(S.tally.keep) + ' will lose something')) : t('少了什么', 'What is missing');
    var head = bad ? [t('文件', 'File'), t('在哪个文件夹', 'Folder'), t('怎么回事', 'What happened'), t('怎么办', 'What to do')] : [t('原片', 'Original'), t('在哪个文件夹', 'Folder'), tips ? t('提示', 'Hint') : t('丢了什么', 'What is lost'), t('说明', 'Explanation')];
    var review = S.stage === 'review';
    return '<div class="zy-stage zy-stage--wide"><div class="zy-tools"><div class="zy-tools__head">' + btn('outline', review || busy ? t('回去', 'Back') : t('回到结果', 'Back to the Result'), act('back'), 'left') + '<h1 class="rn-title-compact" tabindex="-1">' + title + '</h1><span class="rn-caption" id="count" role="status"></span></div>' +
      '<div class="zy-tools__bulk">' + btn('outline', W.copy + t('这些路径', ' These Paths'), act('copyall'), 'copy') + (bad && movable() ? btn('outline', t('换个地方再试…', 'Try Another Place…'), act('dest'), 'folder') : '') + (bad ? review ? btn('primary', t('再查一遍', 'Look Again'), act('rescan'), 'retry') : btn('primary', '<span id="retry">' + t('只重试这些', 'Try These Again') + '</span>', act('retry') + ' id="retry-button"', 'retry') : '') + '</div></div>' +
      (bad || worn ? '' : tips ? banner('secondary', t('这些不算丢了东西', 'These are not losses'), t('只是说一声。有没有丢东西、要不要留原片，看“丢了什么”那张清单。', 'They are for your information. Whether something is lost and the original should be kept is in the list of what is lost.')) : banner('warning', t('画面和那段视频都原样', 'Picture and clip are unchanged'), t('新文件里放不下下面这几样东西。原片里都还在，写着“建议留原片”的，别删原片。', 'The new files have no place for the things below. They are all still in the originals, so keep those.'))) +
      '<div class="zy-tools"><span class="rn-input-wrap rn-input-wrap--lead zy-tools__search">' + ic('search') + '<input class="rn-input" type="search" id="q" spellcheck="false" autocomplete="off" aria-label="' + t('查文件名或文件夹', 'Find by name or folder') + '" placeholder="' + t('查文件名或文件夹', 'Find by name or folder') + '"></span><ul class="rn-chips" aria-label="' + t('只看这几种', 'Show only') + '" id="chips">' + chips() + '</ul></div>' +
      (bad ? '<p class="rn-caption" id="why"></p>' : '') +
      '<ul class="zy-issues" id="list" aria-label="' + title + '"><li class="zy-issues__head" aria-hidden="true">' + head.map(function (x) { return '<span>' + x + '</span>'; }).join('') + '<span></span></li></ul>' +
      '<div class="zy-more" id="more" hidden>' + btn('outline', t('再显示一些', 'Show More'), act('more')) + '</div>' +
      '<div class="rn-empty" id="none" hidden>' + ic('search') + '<h2 class="rn-empty__title rn-heading">' + t('没有对得上的', 'Nothing matches') + '</h2><p class="rn-empty__text">' + t('换个词，或者把筛选松开。清单本身还在。', 'Try another word or fewer filters. The list itself is still there.') + '</p>' + btn('soft', t('全部显示', 'Show All'), act('clear')) + '</div></div>';
  }
  var asked = 0;
  function load(more) {
    if (view === 'main') { return; }
    var me = ++asked, from = more ? P.more : 0, which = view;
    call(which, { filter: { kinds: P.kinds, text: P.text }, from: from }).then(function (p) {
      var ul = $('#list'); if (me !== asked || view !== which || !p || !ul) { return; }
      if (!more) { $$('[data-row]', ul).forEach(function (n) { n.remove(); }); }
      ul.insertAdjacentHTML('beforeend', p.rows.map(item).join(''));
      P.page = p; P.more = from + p.rows.length;
      ul.hidden = !p.shown; $('#none').hidden = !!p.shown; $('#more').hidden = P.more >= p.shown;
      var n = function (x) { return zh ? num(x) + ' 个' : num(x); };
      $('#count').textContent = p.shown === p.all ? t('一共 ' + n(p.all), num(p.all) + ' in all') : t('显示 ' + n(p.shown) + '，一共 ' + n(p.all), num(p.shown) + ' of ' + num(p.all));
      if (which === 'problems') {
        var b = $('#retry-button'), r = p.retry, busy = S.stage === 'working', rest = p.shown - r;
        if (b) { b.disabled = !r || busy; $('#retry').textContent = r ? t('只重试这 ' + n(r), r === 1 ? 'Try This One Again' : 'Try These ' + num(r) + ' Again') : t('只重试这些', 'Try These Again'); }
        $('#why').textContent = t('原片都还在，一个没动。', 'All originals are still there, untouched. ') + (busy ? t('转完以后可以重试。', 'You can try again when it is done.') : r ? (rest ? t('有 ' + n(rest) + '重试也转不了，不算在内。', num(rest) + ' cannot be helped by trying again and are not counted.') : t('先照“怎么办”处理，再重试。', 'Do what it says on the right, then try again.')) : p.shown ? t('这几个重试也转不了。', 'Trying again does not help with these.') : '');
      }
      if (more) { var next = $$('[data-row]', ul)[from]; if (next) { $('button', next).focus(); } }
    });
  }

  /* ---------- 对话框 ---------- */
  function dialog(title, text, body, buttons) {
    return '<div class="rn-scrim" data-scrim><div class="rn-dialog zy-dialog--wide" role="dialog" aria-modal="true" aria-labelledby="dlg"><h2 class="rn-dialog__title" id="dlg" tabindex="-1">' + title + '</h2>' + (text ? '<p class="rn-dialog__text">' + text + '</p>' : '') + '<div class="zy-dialog__body">' + body + '</div><div class="rn-dialog__actions">' + buttons + '</div></div></div>';
  }
  function closeButton() { return btn('outline', t('关闭', 'Close'), act('close')); }
  function check(type, name, on, text, small, attrs) { return '<label class="rn-check"><input type="' + type + '" name="' + name + '"' + (on ? ' checked' : '') + ' ' + (attrs || '') + '><span class="rn-check__text">' + text + (small ? '<small class="zy-path">' + small + '</small>' : '') + '</span></label>'; }
  function toggle(name, on, text) { return '<label class="rn-switch">' + text + '<input type="checkbox" role="switch" data-set="' + name + '"' + (on ? ' checked' : '') + '></label>'; }
  function seg(name, now, list, label) { return '<div class="zy-group"><span class="zy-group__name" id="seg-' + name + '">' + label + '</span><div><div class="rn-seg" role="radiogroup" aria-labelledby="seg-' + name + '">' + list.map(function (x) { return '<button type="button" class="rn-seg__item" role="radio" data-act="seg:' + name + ':' + x[0] + '" aria-checked="' + (now === x[0]) + '" tabindex="' + (now === x[0] ? 0 : -1) + '">' + x[1] + '</button>'; }).join('') + '</div></div></div>'; }
  function destDialog() {
    var d = dest, own = d.mine, now = own ? d.picked : d.usual, bad = now && now.problem;
    var usual = d.usual && !d.usual.problem ? t('推荐。', 'Recommended. ') + esc(d.usual.path) : t('那里不能新建文件夹，用不了。', 'No folder can be made there.');
    var fits = now && !bad && now.free != null && now.need > 0, ok = fits && now.free >= now.need;
    var body = '<div class="zy-group" role="radiogroup" aria-label="' + t('放在哪', 'Where to') + '">' +
      check('radio', 'where', !own, t('原文件夹旁边的新文件夹', 'A new folder next to the originals'), usual, 'data-act="usual"' + (d.usual && d.usual.problem ? ' disabled' : '')) +
      check('radio', 'where', own, t('我自己选一个文件夹', 'A folder I choose'), t('比如移动硬盘。里面照样新建一个文件夹，不和别的混。', 'An external disk, for example. A new folder is made inside, so nothing gets mixed up.'), 'data-act="mine"') +
      '<div class="zy-pick"><div class="rn-well rn-numeric zy-path">' + (d.picked ? esc(d.picked.problem ? d.picked.parent : d.picked.path) : t('还没选', 'Not chosen yet')) + '</div>' + btn('outline', t('选文件夹…', 'Choose…'), act('choose')) + '</div>' +
      (own && bad ? '<p class="rn-field__error zy-pick" role="alert">' + ic('bad') + '<span>' + t('这个文件夹写不进去，可能是只读的。什么都没动。换一个文件夹。', 'This folder cannot be written to; it may be read-only. Nothing was changed. Choose another one.') + '</span></p>' : '') + '</div>' +
      (fits ? '<p class="zy-note" role="status">' + ic(ok ? 'ok' : 'warn', ok ? 'zy-row-icon--success' : 'zy-row-icon--warning') + '<span>' + t('大约要 ' + bytes(now.need) + '，选中的这块盘还剩 ' + bytes(now.free) + (ok ? '，放得下。' : '，可能不够。满了会自己停下，转好的都在。'), 'Needs about ' + bytes(now.need) + '; free on that disk: ' + bytes(now.free) + (ok ? '.' : '. That may not be enough. It stops when the disk is full and keeps what is done.')) + '</span></p>' : '') +
      '<p class="zy-note">' + ic('info') + '<span>' + t('原片不动。子文件夹照原样排。这个地方以前转过的按内容认出来，不重复转。', 'The originals stay as they are. Subfolders are kept. What was converted to this place before is recognised by its content.') + '</span></p>';
    var ready = now && !bad, goes = S.stage === 'stopped' || S.stage === 'finished';
    var yes = btn('primary', goes ? t('放这里，接着转', 'Put Them Here and Go On') : t('就放这里', 'Put Them Here'), act('place') + (ready ? '' : ' disabled')), no = btn('', t('取消', 'Cancel'), act('close'));
    return dialog(t('新文件放在哪', 'Where should new files go?'), '', body, MAC ? no + yes : yes + no);
  }
  function settingsDialog() {
    var s = S.settings;
    return dialog(t('设置', 'Settings'), t('改了立刻生效，不用保存。', 'Changes apply at once.'),
      '<fieldset class="zy-group"><legend>' + t('新文件默认放哪', 'Where new files go') + '</legend>' + check('radio', 'ask', !s.ask_dest, t('原文件夹旁边的新文件夹', 'A new folder next to the originals'), t('子文件夹照原样排。每一批开始前还能改。', 'With the same subfolders. You can change it before each batch.'), 'data-act="ask:0"') + check('radio', 'ask', s.ask_dest, t('每次都先问我', 'Ask me every time'), '', 'data-act="ask:1"') + '</fieldset>' +
      '<div class="zy-group"><span class="zy-group__name">' + t('转完以后', 'Afterwards') + '</span>' + toggle('notify', s.notify, t('叫我一声（系统通知）', 'Tell me (notification)')) + (MAC ? toggle('import', s.import, t('直接导入“照片”', 'Import to Photos right away')) : '') + '</div>' +
      seg('theme', s.theme, [['auto', t('跟着系统', 'Same as system')], ['day', t('日', 'Day')], ['night', t('夜', 'Night')]], t('翻面', 'Look')) + seg('lang', s.lang, [['auto', t('跟着系统', 'Same as system')], ['zh', '中文'], ['en', 'English']], t('文字', 'Language')) +
      '<p class="zy-note">' + ic('shield') + '<span>' + t('不联网，不上传，不收集数据。这里没有要关的开关。', 'Offline. Nothing is uploaded or collected, so there is nothing to switch off.') + '</span></p>', closeButton());
  }
  /* 几百份许可，一段一段放，没滚到的先不排版 */
  function pieces() { return licences.split(/\n-{40}\n/).map(function (x) { return '<div>' + esc(x) + '</div>'; }).join(''); }
  function aboutDialog() {
    var r = function (a, b) { return '<li><span>' + a + '</span><span>' + b + '</span></li>'; };
    return dialog(MARK + W.app, t('三星动态照片和 iPhone 实况照片互相转。原片不动。', 'Samsung motion photos and iPhone Live Photos, both ways. Originals stay as they are.'),
      '<ul class="zy-keys">' + r(t('版本', 'Version'), '<span class="rn-numeric">' + esc(S.version) + '</span>') + r(t('现在能转', 'Converts'), t('三星和 iPhone 互转', 'Samsung and iPhone, both ways')) + r(t('即将支持', 'Coming'), t('小米、华为', 'Xiaomi, Huawei')) + r(t('隐私', 'Privacy'), t('不联网，不上传，不收集数据', 'Offline, no uploads, no data collected')) + '</ul>' +
      '<div class="zy-group"><span class="zy-group__name">' + t('找我们', 'Contact') + '</span><p class="rn-caption zy-path">' + t('邮箱 ', 'Email ') + '<span class="rn-numeric">stillmoves@nymiro.moe</span></p><div class="zy-actions">' +
      btn('outline', t('写邮件', 'Write an Email'), act('link:mail')) + btn('outline', t('在 GitHub 上提问题', 'Report on GitHub'), act('link:issues')) + btn('outline', t('隐私说明', 'Privacy Policy'), act('link:privacy')) + '</div><p class="rn-caption">' + t('会用你的浏览器或邮件程序打开，照样自己不联网。', 'These open in your browser or mail program. Still Moves itself stays offline.') + '</p></div>' +
      '<div class="zy-group"><span class="zy-group__name" id="lic">' + t('开源许可', 'Open source licences') + '</span><div class="rn-well zy-license rn-caption" id="licences" tabindex="0" role="region" aria-labelledby="lic">' + pieces() + '</div></div>', closeButton());
  }
  function keyList() {
    var k = MAC ? [['添加照片或文件夹', 'Add photos or folders', '⌘O'], ['开始转', 'Start', '⌘↩'], ['暂停，接着转', 'Pause, go on', '⌘.'], ['问题清单', 'Problems', '⌘L'], ['在清单里查', 'Find in a list', '⌘F'], ['拷贝选中那一行的路径', 'Copy the path of the selected row', '⌘C'], ['在访达中显示新文件', 'Show new files in Finder', '⇧⌘R'], ['设置', 'Settings', '⌘,'], ['翻面', 'Switch day and night', '⇧⌘D'], ['关掉对话框，回上一页', 'Close, go back', 'esc']]
      : [['选文件夹', 'Choose folders', 'Ctrl+O'], ['选照片', 'Choose photos', 'Ctrl+Shift+O'], ['开始转', 'Start', 'Ctrl+Enter'], ['暂停，接着转', 'Pause, go on', t('空格', 'Space')], ['问题清单', 'Problems', 'Ctrl+L'], ['在清单里查', 'Find in a list', 'Ctrl+F'], ['复制选中那一行的路径', 'Copy the path of the selected row', 'Ctrl+C'], ['在文件资源管理器中显示新文件', 'Show new files in File Explorer', 'Ctrl+Shift+R'], ['设置', 'Settings', 'Ctrl+,'], ['翻面', 'Switch day and night', 'Ctrl+Shift+D'], ['打开菜单', 'Open a menu', 'Alt+F, E, V, H'], ['关掉对话框，回上一页', 'Close, go back', 'Esc']];
    return dialog(t('键盘快捷键', 'Keyboard shortcuts'), '', '<ul class="zy-keys">' + k.map(function (x) { return '<li><span>' + t(x[0], x[1]) + '</span><span class="zy-kbd">' + x[2] + '</span></li>'; }).join('') + '</ul>', closeButton());
  }
  var DIALOGS = { dest: destDialog, settings: settingsDialog, about: aboutDialog, keys: keyList }, opener = null;
  function open(name) {
    if (!dlg) { opener = focusName(document.activeElement); }
    dlg = name; drawDialog(true);
    if (name === 'about' && !licences) { fetch('licences.txt').then(function (r) { return r.text(); }).then(function (x) { licences = x; if (dlg === 'about') { $('#licences').innerHTML = pieces(); } }); }
  }
  function drawDialog(first) {
    var was = focusName(document.activeElement); $('#overlay').innerHTML = dlg ? DIALOGS[dlg]() : ''; main.inert = !!dlg; $('#bar').inert = !!dlg;
    if (dlg) { (!first && refocus(was, $('#overlay'))) || $('#dlg').focus({ preventScroll: true }); }
  }
  function close() { if (!dlg) { return false; } dlg = null; drawDialog(); refocus(opener, document) || focusTitle(); return true; }

  /* ---------- 画 ---------- */
  function focusName(el) { return el && el.dataset ? el.id || el.dataset.act || el.dataset.set || '' : ''; }
  function refocus(name, where) {
    if (!name) { return false; }
    var el = $$('[data-act], [data-set], [id]', where).filter(function (e) { return focusName(e) === name && !e.disabled; })[0];
    if (el) { el.focus({ preventScroll: true }); } return !!el;
  }
  function focusTitle() { var h = $('h1', main); if (h) { h.focus({ preventScroll: true }); } }
  function titleOf() {
    var T = S.tally;
    return ({ empty: '', scanning: t('正在查', 'Looking'), review: T.total ? t('找到 ' + photos(T.total), photos(T.total) + ' found') : t('没有能转的', 'Nothing to convert'), working: t('正在转 ', 'Converting ') + pct() + '%', resume: t('上次转到一半', 'Not finished last time'),
      stopped: ({ paused: t('已暂停 ', 'Paused at ') + tallyPct() + '%', disk_full: t('磁盘满了', 'Disk full') })[S.stop] || t('先停下了', 'Stopped'), finished: T.failed ? t(photos(T.failed) + '没转成', photos(T.failed) + ' not converted') : T.before ? t('转好 ' + photos(T.done), photos(T.done) + ' converted') : t('都转好了', 'All done') })[S.stage];
  }
  function html() {
    if (drag) { return dragView(); }
    if (view !== 'main') { return listView(); }
    return ({ empty: emptyView, scanning: scanningView, review: reviewView, working: workingView, stopped: stoppedView, resume: resumeView, finished: finishedView })[S.stage]();
  }
  var frame = '', place = '';
  function draw() {
    if (!S) { return; }
    if (view !== 'main') { var T = S.tally, any = view === 'problems' ? T.failed + T.before : view === 'hints' ? T.hinted : T.keep + T.minor + T.spoiled; if (!any || /^(empty|scanning|resume)$/.test(S.stage)) { view = 'main'; } }
    var x = html(), bones = x.replace(/(<span data-live="[^"]*">)[^<]*/g, '$1'), here = [!!drag, view, S.stage, S.stop].join();
    if (here === place && bones === frame) {
      var fresh = document.createElement('template'); fresh.innerHTML = x;
      $$('[data-live]', fresh.content).forEach(function (n) { var old = $('[data-live="' + n.dataset.live + '"]', main); if (old && old.textContent !== n.textContent) { old.textContent = n.textContent; } });
    } else {
      var moved = here !== place, was = main.contains(document.activeElement) ? focusName(document.activeElement) : '', top = main.scrollTop;
      if (!moved && view !== 'main') { $('#chips').innerHTML = chips(); refocus(was, main); }
      else {
        main.innerHTML = x; main.scrollTop = moved ? 0 : top;
        if (view !== 'main') { $('#q').value = P.text; load(); }
        if (moved && !dlg) { if (!drag) { focusTitle(); $('#live').textContent = titleOf() || W.app; } } else if (!moved) { refocus(was, main); }
      }
      frame = bones; place = here;
    }
    var bar = $('[data-bar]', main); if (bar) { var p = S.stage === 'working' ? pct() : tallyPct(); bar.style.setProperty('--rn-value', p + '%'); bar.setAttribute('aria-valuenow', p); }
    drawBar();
  }
  var barKind = '';
  function drawBar() {
    var sub = titleOf(), kind = String(zh);
    if (barKind !== kind) {
      barKind = kind;
      var flip = '<button class="rn-flip rn-flip--icon" type="button" role="switch" data-act="flip" id="flip" aria-label="' + t('翻面', 'Night') + '" title="' + t('翻面', 'Switch day and night') + '"><span class="rn-flip__side rn-flip__side--day">' + ic('sun') + '</span><span class="rn-flip__side rn-flip__side--night">' + ic('moon') + '</span></button>';
      $('#bar').innerHTML = MAC ? '<header class="zy-titlebar" data-tauri-drag-region><p class="zy-titlebar__title" data-tauri-drag-region>' + W.app + '<small id="sub" data-tauri-drag-region></small></p>' + flip + '</header>' : '<nav class="zy-cmdbar" aria-label="' + t('菜单', 'Menu') + '">' + MENUS().map(menuHTML).join('') + '<span class="zy-cmdbar__sub" id="sub"></span>' + flip + '</nav>';
    }
    $('#sub').textContent = sub ? (MAC ? '— ' : '') + sub : '';
    $('#flip').setAttribute('aria-checked', String(root.dataset.theme === 'night'));
    if (!MAC) { $$('[data-cmd]').forEach(function (b) { b.setAttribute('aria-disabled', String(!can(b.dataset.cmd))); var c = b.dataset.cmd; if (c === 'pause') { b.firstChild.textContent = /stopped|resume/.test(S.stage) ? t('接着转', 'Go On') : t('暂停', 'Pause'); } }); }
  }

  /* ---------- 菜单（Windows 画在窗口里；Mac 的在屏幕顶上，由系统画） ---------- */
  function MENUS() {
    return [
      [t('文件(F)', 'File'), [[t('选文件夹…', 'Choose Folders…'), 'Ctrl+O', 'pick'], [t('选照片…', 'Choose Photos…'), 'Ctrl+Shift+O', 'files'], 0, [t('开始转', 'Start'), 'Ctrl+Enter', 'start'], [t('暂停', 'Pause'), t('空格', 'Space'), 'pause'], 0, [t('在文件资源管理器中显示新文件', 'Show New Files in File Explorer'), 'Ctrl+Shift+R', 'reveal'], [t('设置', 'Settings'), 'Ctrl+,', 'settings']]],
      [t('编辑(E)', 'Edit'), [[t('复制这些路径', 'Copy These Paths'), '', 'copyall'], [t('查找…', 'Find…'), 'Ctrl+F', 'find']]],
      [t('查看(V)', 'View'), [[t('问题清单', 'Problems'), 'Ctrl+L', 'problems'], [t('翻面', 'Switch Day and Night'), 'Ctrl+Shift+D', 'flip']]],
      [t('帮助(H)', 'Help'), [[t('键盘快捷键', 'Keyboard Shortcuts'), 'F1', 'keys'], [t('关于照样', 'About Still Moves'), '', 'about']]]
    ];
  }
  function menuHTML(m) {
    return '<div class="zy-menubar__group"><button type="button" class="zy-menubar__btn" aria-haspopup="menu" aria-expanded="false">' + m[0] + '</button><ul class="rn-menu" role="menu" aria-label="' + m[0] + '" hidden>' + m[1].map(function (it) { return it ? '<li role="none"><button type="button" class="rn-menu__item" role="menuitem" data-cmd="' + it[2] + '"><span>' + it[0] + '</span>' + (it[1] ? '<span class="zy-menu__key">' + it[1] + '</span>' : '') + '</button></li>' : '<li class="rn-menu__sep" role="separator"></li>'; }).join('') + '</ul></div>';
  }
  function can(c) {
    var T = S.tally, bad = T.failed + T.before > 0, busy = /working|scanning/.test(S.stage) || S.import.running;
    return ({ pick: !busy, files: !busy, start: S.stage === 'review' && T.total > 0, pause: /working|stopped|resume/.test(S.stage), reveal: S.stage !== 'review' && T.done > 0, copyall: view !== 'main', find: bad || view !== 'main', problems: bad })[c] !== false;
  }
  function command(c) {
    if (!S || !can(c)) { return; }
    if (dlg && !/^(flip|settings|about|keys|licences)$/.test(c)) { return; }
    if (c === 'pick') { run(MAC ? 'pick:both' : 'pick:folder'); } else if (c === 'files') { run('pick:files'); }
    else if (c === 'pause') { run(S.stage === 'working' ? 'pause' : 'start'); }
    else if (c === 'start') { run(S.dest && !S.dest.problem ? 'start' : 'dest'); }
    else if (c === 'reveal') { run('new'); } else if (c === 'find') { if (view === 'main') { run('problems'); } $('#q').focus(); }
    else if (c === 'licences') { open('about'); $('#licences').focus(); }
    else if (DIALOGS[c]) { open(c); } else { run(c); }
  }
  function closeMenus(back) { $$('.zy-menubar__btn[aria-expanded="true"]').forEach(function (b) { b.setAttribute('aria-expanded', 'false'); b.nextElementSibling.hidden = true; if (back) { b.focus(); } }); }
  function openMenu(b, focus) { closeMenus(); b.setAttribute('aria-expanded', 'true'); b.nextElementSibling.hidden = false; if (focus) { $('[role="menuitem"]', b.nextElementSibling).focus(); } }
  function menuKeys(e) {
    var it = e.target.closest('[role="menuitem"]'), bar = e.target.closest('.zy-menubar__btn'), all = $$('.zy-menubar__btn'), side = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? all.length - 1 : 0;
    if (bar && /^(ArrowDown|Enter| )$/.test(e.key)) { e.preventDefault(); openMenu(bar, true); return; }
    if (bar && side) { e.preventDefault(); all[(all.indexOf(bar) + side) % all.length].focus(); return; }
    if (!it) { return; }
    var menu = it.closest('.rn-menu'), items = $$('[role="menuitem"]', menu), i = items.indexOf(it), step = { ArrowDown: i + 1, ArrowUp: i + items.length - 1, Home: 0, End: items.length - 1 }[e.key];
    if (step != null) { e.preventDefault(); items[step % items.length].focus(); }
    else if (side) { e.preventDefault(); openMenu(all[(all.indexOf(menu.previousElementSibling) + side) % all.length], true); }
    else if (e.key === 'Escape') { e.preventDefault(); closeMenus(true); } else if (e.key === 'Tab') { closeMenus(); }
  }

  /* ---------- 做 ---------- */
  function toast(text, tone) {
    $('#toast').innerHTML = '<div class="rn-banner rn-banner--' + (tone || 'success') + ' zy-toast" role="status">' + ic(tone ? 'info' : 'ok') + '<div class="rn-banner__body">' + text + '</div></div>';
    clearTimeout(toast.t); toast.t = setTimeout(function () { $('#toast').innerHTML = ''; }, 3200);
  }
  function theme(v) { return v === 'auto' ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'night' : 'day') : v; }
  function paint(next) {
    if (next === root.dataset.theme) { return; }
    var apply = function () { root.dataset.theme = next; if (S) { drawBar(); } };
    if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) { apply(); return; }
    var cls = next === 'night' ? 'rn-to-night' : 'rn-to-day'; root.classList.add(cls);
    document.startViewTransition(apply).finished.finally(function () { root.classList.remove(cls); });
  }
  function set(change) { call('set_settings', { change: change }); }
  function show(what, kinds) { view = what; P = { kinds: kinds || [], text: '', page: null, more: 0 }; place = ''; draw(); }
  function back() { if (view === 'main') { return false; } var w = view; view = 'main'; place = ''; draw(); refocus(w, main); return true; }
  function filter() { return { kinds: P.kinds, text: P.text }; }
  function refilter() { $('#chips').innerHTML = chips(); load(); }
  function goOn() { call('start').catch(function (e) { toast(e === 'place' ? t('那里写不进去，换个地方。', 'Nothing can be written there. Choose another place.') : t('开始不了：', 'Could not start: ') + esc(e), 'danger'); }); }
  function askDest() {
    Promise.all([call('try_dest', { parent: null }), S.dest && S.dest.parent ? call('try_dest', { parent: S.dest.parent }) : null]).then(function (r) { dest = { usual: r[0], picked: r[1], mine: !!r[1] || !!r[0].problem }; open('dest'); });
  }
  function run(name) {
    var a = name.split(':'), x = a[1];
    switch (a[0]) {
      case 'pick': call('pick', { kind: x }); break;
      case 'cancel': call('cancel_scan'); break;
      case 'reset': view = 'main'; call('reset'); break;
      case 'rescan': view = 'main'; call('rescan'); break;
      case 'start': goOn(); break;
      case 'pause': acting = true; call('pause'); draw(); break;
      case 'here': call('stop_here'); break;
      case 'rest': call('rest'); break;
      case 'problems': show('problems', x ? [x] : []); break;
      case 'losses': show('losses', [x || 'keep']); break;
      case 'hints': show('hints', x ? [x] : []); break;
      case 'back': back(); break;
      case 'chip': var i = P.kinds.indexOf(x); if (i < 0) { P.kinds.push(x); } else { P.kinds.splice(i, 1); } refilter(); refocus(name, main); break;
      case 'clear': P.kinds = []; P.text = ''; $('#q').value = ''; refilter(); $('#q').focus(); break;
      case 'more': load(true); break;
      case 'copy': call('copy_path', { i: +x }).then(function (ok) { toast(ok ? t('路径已' + W.copy, 'Path copied') : t('没能' + W.copy, 'Could not copy'), ok ? '' : 'danger'); }); break;
      case 'copyall': call('copy_paths', { list: view, filter: filter() }).then(function (n) { toast(n ? t(num(n) + ' 条路径已' + W.copy + '，一行一条', num(n) + ' paths copied, one per line') : t('没能' + W.copy, 'Could not copy'), n ? '' : 'danger'); }); break;
      case 'reveal': call('reveal', { i: +x }).then(function (ok) { if (!ok) { toast(t('那个地方已经不在了', 'That place no longer exists'), 'danger'); } }); break;
      case 'new': call('reveal_new').then(function (ok) { if (!ok) { toast(t('新文件夹不在了，可能是盘拔掉了', 'The new folder is gone. The disk may be unplugged.'), 'danger'); } }); break;
      case 'import': call('import'); break;
      case 'link': call('open_link', { name: x }).then(function (ok) { if (!ok) { toast(x === 'mail' ? t('没找到邮件程序，地址写在上面，可以自己拷贝', 'No mail program was found. The address above can be copied.') : t('没能打开浏览器', 'Could not open the browser'), 'danger'); } }); break;
      case 'retry': var f = filter(); view = 'main'; call('retry', { filter: f }).then(function (n) { if (n === 0) { show('problems', f.kinds); toast(t('重新看过了，还是老样子', 'Looked again, but nothing has changed'), 'warning'); } }); break;
      case 'dest': askDest(); break;
      case 'usual': dest.mine = false; drawDialog(); break;
      case 'mine': dest.mine = true; drawDialog(); if (!dest.picked) { run('choose'); } break;
      case 'choose': call('pick_dest', { near: dest.picked ? dest.picked.parent : null }).then(function (p) { if (p && dlg === 'dest') { dest.picked = p; dest.mine = true; } if (dlg === 'dest') { drawDialog(); } }); break;
      case 'place': var stopped = S.stage === 'stopped', over = S.stage === 'finished'; call('set_dest', { parent: dest.mine ? dest.picked.parent : null }).then(function (ok) { if (!ok) { askDest(); return; } close(); if (stopped) { goOn(); } if (over) { view = 'main'; call('retry', { filter: { kinds: MOVE, text: '' } }); } }); break;
      case 'close': close(); break;
      case 'ask': set({ ask_dest: x === '1' }); break;
      case 'seg': var c = {}; c[x] = a[2]; set(c); break;
      case 'flip': set({ theme: root.dataset.theme === 'night' ? 'day' : 'night' }); break;
    }
  }

  /* ---------- 接线 ---------- */
  document.addEventListener('click', function (e) {
    var b = e.target.closest('.zy-menubar__btn'); if (b) { if (b.getAttribute('aria-expanded') === 'true') { closeMenus(); } else { openMenu(b, e.detail === 0); } return; }
    b = e.target.closest('[data-cmd]'); if (b) { if (b.getAttribute('aria-disabled') !== 'true') { closeMenus(); command(b.dataset.cmd); } return; }
    closeMenus();
    b = e.target.closest('[data-act]'); if (b && !b.disabled) { if (b.tagName !== 'INPUT') { run(b.dataset.act); } return; }
    if (e.target.matches('[data-scrim]')) { close(); }
  });
  document.addEventListener('change', function (e) { var d = e.target.dataset; if (d.act) { run(d.act); } else if (d.set) { var c = {}; c[d.set] = e.target.checked; set(c); } });
  var typing = 0;
  document.addEventListener('input', function (e) { if (e.target.id === 'q') { P.text = e.target.value; clearTimeout(typing); typing = setTimeout(load, 120); } });
  /* 没有选中文字的时候，拷贝就是拷贝这一行的路径 */
  document.addEventListener('copy', function (e) { var r = document.activeElement.closest('[data-row]'); if (r && getSelection().isCollapsed) { e.preventDefault(); run('copy:' + r.dataset.row); } });
  document.addEventListener('keydown', function (e) {
    menuKeys(e); if (e.defaultPrevented || !S) { return; }
    var k = e.key.toLowerCase(), box = $('.rn-scrim'), el = e.target;
    if (e.key === 'Escape') { if ($('.zy-menubar__btn[aria-expanded="true"]')) { closeMenus(true); } else if (!close()) { back(); } return; }
    if (e.key === 'Tab' && box) {
      var f = $$('button:not(:disabled):not([tabindex="-1"]), input:not(:disabled), [tabindex="0"]', box), a = document.activeElement, one = f[0], end = f[f.length - 1], out = !box.contains(a) || a.tabIndex === -1;
      if (e.shiftKey && (a === one || out)) { e.preventDefault(); end.focus(); } else if (!e.shiftKey && a === end) { e.preventDefault(); one.focus(); } return;
    }
    if (el.getAttribute && el.getAttribute('role') === 'radio' && /^Arrow/.test(e.key)) { e.preventDefault(); var g = $$('[role="radio"]', el.parentNode), n = g[(g.indexOf(el) + (/Right|Down/.test(e.key) ? 1 : g.length - 1)) % g.length]; n.focus(); run(n.dataset.act); return; }
    if (MAC) { return; }
    if (e.altKey && !e.ctrlKey && k.length === 1 && 'fevh'.indexOf(k) >= 0) { e.preventDefault(); if (!dlg) { openMenu($$('.zy-menubar__btn')['fevh'.indexOf(k)], true); } return; }
    if (e.key === 'F1') { e.preventDefault(); command('keys'); return; }
    if (e.key === ' ' && !e.ctrlKey && !el.closest('button, input, select, textarea, a, [role="menuitem"], [tabindex="0"]')) { if (can('pause')) { e.preventDefault(); if (!e.repeat) { command('pause'); } } return; }
    if (!e.ctrlKey || e.altKey) { return; }
    var c = e.shiftKey ? { o: 'files', r: 'reveal', d: 'flip' }[k] : { o: 'pick', enter: 'start', l: 'problems', f: 'find', ',': 'settings' }[k];
    if (c) { e.preventDefault(); command(c); }
  });
  /* 网页自己的右键菜单（重新载入之类）在程序里没有意义；选中文字和输入框里留着系统的 */
  document.addEventListener('contextmenu', function (e) { if (!e.target.closest('input') && getSelection().isCollapsed) { e.preventDefault(); } });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', function () { if (S && S.settings.theme === 'auto') { paint(theme('auto')); } });

  function take(s) {
    var other = S && S.zh !== s.zh, set_ = !S || JSON.stringify(S.settings) !== JSON.stringify(s.settings), moved = S && S.stage !== s.stage;
    S = s; if (s.stage !== 'working') { acting = false; }
    if (s.zh !== zh || other) { zh = s.zh; root.lang = zh ? 'zh-CN' : 'en'; W = names(); place = ''; }
    if (moved && dlg === 'dest') { dlg = null; drawDialog(); }
    paint(theme(s.settings.theme)); draw();
    if (set_ && dlg === 'settings') { drawDialog(); }
  }
  listen('state', function (e) { take(e.payload); });
  listen('drag', function (e) { drag = e.payload; if (dlg && drag) { return; } draw(); });
  listen('menu', function (e) { command(e.payload); });
  call('state').then(function (s) { take(s); return document.fonts.ready; }).then(function () { call('ready'); });
})();

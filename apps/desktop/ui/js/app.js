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
    swap: '<path d="M5 9h14m-4-4 4 4M19 15H5m4 4-4-4"/>',
    library: '<rect x="3" y="7" width="15" height="13" rx="2"/><path d="M7 4h12a2 2 0 0 1 2 2v10"/>',
    trash: '<path d="M4 7h16M10 7V4h4v3M6.5 7l1 13h9l1-13M10 11v5M14 11v5"/>'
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
  function path(p) { return '<p class="rn-numeric zy-path">' + named(p) + '</p>'; }
  function well(label, p, id) { return '<div class="rn-well"><span class="rn-caption">' + label + '</span><p class="rn-numeric zy-path">' + (id ? live(id, esc(p)) : named(p)) + '</p></div>'; }
  function h1(x) { return '<h1 class="rn-title" tabindex="-1">' + x + '</h1>'; }
  function h2(x) { return '<h2 class="rn-heading">' + x + '</h2>'; }
  function kicker(x) { return '<p class="rn-caption zy-kicker">' + x + '</p>'; }
  function actions() { return '<div class="zy-actions">' + [].join.call(arguments, '') + '</div>'; }
  function kbd(x) { return '<span class="zy-kbd">' + x + '</span>'; }
  function cap(x) { return '<span class="rn-caption">' + x + '</span>'; }
  function stage(hero, detail, cls) { return '<div class="zy-stage zy-stage--split' + (cls ? ' ' + cls : '') + '"><section class="zy-hero">' + hero + '</section><section class="zy-detail">' + detail + '</section></div>'; }
  function last(p) { return p.split(/[\\/]/).filter(Boolean).pop() || p; }
  function join(a) { a = a.filter(Boolean); return zh ? a.join('，') : a.join(', '); }

  /* ---------- 现在的样子 ---------- */
  var S = null, view = 'main', dlg = null, drag = null, dest = null, licences = '', acting = false;
  var P = { kinds: [], text: '', page: null, more: 0 };

  function sum(o) { return Object.keys(o || {}).reduce(function (a, k) { return a + o[k]; }, 0); }
  function kindsText(o) { return join(Object.keys(o).map(function (k) { return each(problem(k)[0], o[k]); })); }
  function lossText(o) { return join(Object.keys(o).map(function (k) { return each(loss(k)[0], o[k]); })); }
  /* 换个地方就有救的那几种 */
  var MOVE = ['dest_refused', 'too_long'];
  function movable() { return S.stage === 'finished' && MOVE.some(function (k) { return S.tally.failed_by[k]; }); }
  function pct() { var l = S.live; return l.phase !== 'convert' ? (l.steps ? Math.floor(l.step * 100 / l.steps) : 0) : l.total ? Math.floor((l.done + l.failed) * 100 / l.total) : 0; }
  function tallyPct() { return S.tally.total ? Math.floor((S.tally.done + S.tally.failed) * 100 / S.tally.total) : 0; }

  /* ---------- 选的三件事，和原片现在到底怎么样 ---------- */
  function coming() { return S.tally.before_by.coming || 0; }
  /* 查的时候就有问题的，不算“还不能转”的那些：那些在“跳过”里说 */
  function trouble() { return S.tally.before - coming(); }
  function troubles() { return Object.keys(S.tally.before_by).filter(function (k) { return k !== 'coming'; }); }
  function skippedAll() { return S.tally.skipped + coming(); }
  /* 轮到的时候就已经不在原处的：不是照样移的，也不能说“留下” */
  function absent() { return (S.tally.stay_by.gone || 0) + (S.tally.failed_by.missing || 0); }
  function kept() { return S.plan.trash ? S.tally.stayed + S.tally.failed - absent() : 0; }
  /* 开始前就知道一定留下的：会丢东西的，和只因为共用一个 MOV 的 */
  function certain() { return S.tally.keep + S.tally.shared; }
  function certainWhy() {
    var k = S.tally.keep, s = S.tally.shared;
    return join([k && t(photos(k) + '会丢东西', num(k) + (k === 1 ? ' loses something' : ' lose something')), s && t(photos(s) + '和别的照片共用一个 MOV', num(s) + (s === 1 ? ' shares its MOV with another photo' : ' share a MOV with another photo'))]);
  }
  /* 说不准怎么样了的原片：真的不见了，原处的文件变了，或者看不到。三种说法不一样，都算在 vanished 里 */
  function doubts() { return ['vanished', 'altered', 'unseen'].filter(function (k) { return S.tally.stay_by[k]; }); }
  function doubt(k, bold) {
    var n = S.tally.stay_by[k], b = function (x) { return bold ? '<strong>' + x + '</strong>' : x; };
    return t(stay(k)[0] + ' ' + b(photos(n)), b(num(n)) + ({ vanished: ' not accounted for', altered: ' with a different file in ' + plural(n, 'its', 'their') + ' place', unseen: ' that could not be looked at' })[k]);
  }
  /* “留下的原片”那张清单里一共几行，说不准的也在里面 */
  function stayRows() { return S.plan.trash ? S.tally.stayed + S.tally.failed + S.tally.vanished : 0; }
  /* 转好的都还在。一张也没有的时候不说，只有一张的时候不说“都” */
  function safe() { var n = S.tally.done; return n ? t(n === 1 ? '转好的那 1 张还在。' : '转好的 ' + photos(n) + '都在。', photos(n) + plural(n, ' is', ' are') + ' safe. ') : ''; }
  function allDone() { var n = S.tally.done; return t(n === 1 ? '1 张转好了' : photos(n) + '都转好了', photos(n) + ' converted'); }
  /* 查的时候就有问题的，按问题数 */
  function beforeText() { return join(troubles().map(function (k) { return problem(k)[0] + t(' ', ' (') + num(S.tally.before_by[k]) + t(' 个', ')'); })); }
  /* 说原片的话只从这里出，跟着选择和账走 */
  function originals() {
    var T = S.tally, n = T.moved, cut = T.cut, back = T.stay_by.swapped, home = T.stay_by.back, both = T.stay_by.unclear, odd = absent() + (T.stay_by.split || 0);
    if (!S.plan.trash) { return odd ? t('照样没动过原片。', 'Still Moves has not touched the originals.') : t('原片没动。', 'The originals are untouched.'); }
    if (!n && !T.vanished && !cut && !back && !home && !both && !odd) { return S.ended ? t('原片还没动，都会留着。', 'The originals are untouched, and all of them stay.') : t('原片还没动。全部转完、核对过，能移的才移。', 'The originals are untouched so far. Those that can be moved go only after everything is converted and checked.'); }
    var parts = zh ? [n && '已经' + W.toTrash + ' ' + photos(n), doubts().map(function (k) { return doubt(k); }).join('，'), back && '有 ' + photos(back) + '移走了 MOV、原处又有了一个，就没再移', home && '有 ' + photos(home) + '后来看到在原处', both && '有 ' + photos(both) + '移到一半断过、留在原处了', cut && '有 ' + photos(cut) + '移到一半被打断了，接着来会先看一看，还在原处的就留下、不再移'].filter(Boolean)
      : [n && num(n) + ' in the ' + W.trash + ' already', doubts().map(function (k) { return doubt(k); }).join(', '), back && num(back) + ' left where ' + plural(back, 'it is because its', 'they are because their') + ' MOV was there again after it had moved', home && num(home) + ' found in place later', both && num(both) + ' interrupted while moving and left in place', cut && num(cut) + ' interrupted while moving (when you go on, what is still in its place stays there)'].filter(Boolean);
    return t('原片' + (parts.length ? parts.join('，') + '，' : '') + (odd ? '别的照样没有移，也不都在原处。' : '别的都在原处。'), 'Originals: ' + (parts.length ? parts.join(', ') + ', ' : '') + (odd ? 'the others were not moved by Still Moves, but not all are where they were.' : 'the others are where they were.'));
  }
  /* 移到一半的那张：还在原处的一律留下 */
  function cutNote() { return !S.tally.cut ? '' : /^source_/.test(S.stop) ? t('移的时候被打断的那张除外：现在看不了它，这时候停下，就说不准它怎么样了。', ' Except the one that was interrupted: it cannot be looked at now, so if you stop now, it stays uncertain what became of it.') : t('移的时候被打断的那张，接着来还是停下，都不会再移：还在原处的就留在原处，因为分不清是没移成，还是你放回来的；要是照片和 MOV 只剩一个在原处，会写明哪个在哪里；要是那时看不了它，就说不准它怎么样了。', ' The one that was interrupted is not moved any more, whether you go on or stop: what is still in its place stays there, because it cannot be told whether it never moved or you put it back. If only one of photo and MOV is there, you are told which one is where. If it cannot be looked at then, it stays uncertain what became of it.'); }
  /* 小米、谷歌这些只按照片自己写的牌子说，没写就说没写 */
  function maker(m) {
    var k = m.trim().toLowerCase().split(' ')[0];
    var known = { xiaomi: ['小米', 'Xiaomi'], redmi: ['小米', 'Xiaomi'], google: ['谷歌', 'Google'], huawei: ['华为', 'Huawei'], honor: ['荣耀', 'Honor'], oppo: ['OPPO', 'OPPO'], vivo: ['vivo', 'vivo'], oneplus: ['一加', 'OnePlus'] }[k];
    return known ? t(known[0], known[1]) : m.trim() ? esc(m.trim()) : t('没写牌子', 'no maker given');
  }
  function makers() {
    var by = {}, m = S.tally.makers, all;
    Object.keys(m).forEach(function (k) { var x = maker(k); by[x] = (by[x] || 0) + m[k]; });
    all = Object.keys(by).sort(function (a, b) { return by[b] - by[a]; });
    var out = all.slice(0, 3).map(function (k) { return each(k, by[k]); }), rest = all.slice(3).reduce(function (n, k) { return n + by[k]; }, 0);
    return join(out.concat(rest ? [each(t('别的', 'others'), rest)] : []));
  }
  function mono(x) { return '<span class="f2-mono">' + named(x) + '</span>'; }
  function say(x, warn) { return '<p class="f2-say' + (warn ? ' f2-say--warn' : '') + '">' + x + '</p>'; }
  function where(icon, x) { return '<p class="f2-where">' + ic(icon) + '<span>' + x + '</span></p>'; }
  function link(text, name) { return '<button type="button" class="rn-link f2-link" ' + act(name) + '>' + text + '</button>'; }
  function ask(key, label, now, opts, answer) {
    return '<div class="f2-ask"><span class="rn-label f2-ask__q" id="f2-q-' + key + '">' + label + '</span><div class="rn-seg f2-seg" role="radiogroup" aria-labelledby="f2-q-' + key + '" aria-describedby="f2-a-' + key + '">' + opts.map(function (o) {
      var on = o[0] === now;
      return '<button type="button" class="rn-seg__item" role="radio" aria-checked="' + on + '" tabindex="' + (on ? 0 : -1) + '" ' + act('plan:' + key + ':' + o[0]) + (o[2] ? ' aria-disabled="true" title="' + o[2] + '"' : '') + '>' + o[1] + '</button>';
    }).join('') + '</div><div class="f2-ask__a" id="f2-a-' + key + '">' + answer + '</div></div>';
  }
  function usualPlan() { var p = S.plan; return p.which === 'both' && p.place === 'folder' && !!p.album && !p.trash; }
  function space() { var d = S.dest; return t('要 ' + bytes(d.need) + (d.free != null ? '，还剩 ' + bytes(d.free) : '') + '。', 'Needs ' + bytes(d.need) + (d.free != null ? ', ' + bytes(d.free) + ' free' : '') + '. '); }
  /* 新文件现在为什么放不进去。at 是出问题的那个文件夹；连不上的过几秒会自己再看一次 */
  /* 还没有答案：在等它自己，或者前面等着的太多，还没轮到去看 */
  function silent(p) { return p === 'waiting' || p === 'crowded'; }
  function placeNo(d) {
    var at = mono(d.at || d.parent || d.path || '');
    return d.problem === 'crowded' ? t('还没能去看这个地方：好几个别的文件夹一直没有回应，最早的是 ' + at + '。它们有一个回应了，就会去看，这里会自己变过来。', 'This place has not been looked at yet: several other folders do not answer, the first of them is ' + at + '. Once one of them answers, this place is looked at and this changes by itself.')
      : d.problem === 'waiting' ? t('正在等 ' + at + ' 回应。要是一直这样，看看网络和插头；一有回应，这里会自己变过来。', 'Waiting for ' + at + ' to answer. If this goes on, check the network and the plug. Once it answers, this changes by itself.')
      : d.problem === 'away' ? t('现在找不到 ' + at + '。可能是盘拔掉了，或者网络断了。接上以后，这里会自己变过来。', at + ' cannot be found now. The disk may be unplugged, or the network is down. Once it is back, this changes by itself.')
        : d.problem === 'denied' ? t(at + ' 写不进去，可能是只读的。', 'Nothing can be written to ' + at + '; it may be read-only.') : '';
  }
  /* “开始转”为什么是灰的 */
  function startNo() {
    if (S.dest.problem) { return S.dest.problem === 'none' ? '' : placeNo(S.dest) + (silent(S.dest.problem) ? '' : S.place === 'beside' ? t('也可以换一种存法。', ' Or choose another way to save.') : t('也可以换个地方放。', ' Or choose another place.')); }
    return S.place !== 'library' ? '' : S.photos === 'asking' ? t('先答一下系统的问题：让不让照样进“照片”。', 'First answer the question of the system: may Still Moves use Photos?') : S.photos === 'no' ? t('系统没让照样进“照片”。去系统设置里打开，或者换个地方存。', 'Photos does not let Still Moves in. Allow it in System Settings, or save somewhere else.') : '';
  }
  function planCard() {
    var T = S.tally, P_ = S.plan, d = S.dest, n = coming(), un = n ? t(makers() + '，现在还不能转，也跳过。', ' Skipped too, because ' + plural(n, 'it', 'they') + ' cannot be converted yet: ' + makers() + '.') : '', a1, a2, a3;
    if (P_.which === 'iphone') { a1 = t('转三星的 ' + photos(T.from_samsung) + '。', 'Converts ' + num(T.from_samsung) + ' from Samsung. ') + (T.skipped ? t('<strong>已经是 iPhone 的 ' + photos(T.skipped) + '跳过。</strong>', '<strong>' + num(T.skipped) + ' already for iPhone ' + plural(T.skipped, 'is', 'are') + ' skipped.</strong>') : '') + un; }
    else if (P_.which === 'samsung') { a1 = t('转 iPhone 的 ' + photos(T.from_iphone) + '。', 'Converts ' + num(T.from_iphone) + ' from iPhone. ') + (T.skipped ? t('<strong>已经是三星的 ' + photos(T.skipped) + '跳过。</strong>', '<strong>' + num(T.skipped) + ' already for Samsung ' + plural(T.skipped, 'is', 'are') + ' skipped.</strong>') : '') + un; }
    else if (!T.from_iphone) { a1 = t('这一批只有三星的 ' + photos(T.from_samsung) + '，转成 iPhone 的。', 'Only Samsung ones here: ' + photos(T.from_samsung) + ', converted for iPhone.') + un; }
    else if (!T.from_samsung) { a1 = t('这一批只有 iPhone 的 ' + photos(T.from_iphone) + '，转成三星的。', 'Only iPhone ones here: ' + photos(T.from_iphone) + ', converted for Samsung.') + un; }
    else { a1 = t('三星的 ' + photos(T.from_samsung) + '、iPhone 的 ' + photos(T.from_iphone) + '，各转成对方的。', num(T.from_samsung) + ' from Samsung and ' + num(T.from_iphone) + ' from iPhone, each converted for the other.') + un; }

    var folderNo = d.problem === 'none', change = link(folderNo ? t('选一个地方…', 'Choose a place…') : t('换个地方…', 'Choose another place…'), 'dest');
    var none = say(t('原文件夹旁边不能新建文件夹。选一个能放的地方。', 'No folder can be made next to the originals. Choose a place.'), true), tight = !d.problem && d.free != null && d.free < d.need;
    if (S.place === 'library') {
      a2 = '<label class="rn-check f2-album"><input type="checkbox" ' + act('album') + (P_.album ? ' checked' : '') + '><span class="rn-check__text">' + t('在图库里放进“照样”相簿', 'Put them in a “Still Moves” album') + '<small>' + t('系统规定，用相簿要给访问整个图库的权限；不勾，只要往里加的权限。', 'The system asks for access to the whole library for an album. Without one, the right to add is enough.') + '</small></span></label>';
      if (S.photos === 'asking') { a2 += say(t('系统正在问你让不让照样进“照片”，答一下。', 'The system is asking whether Still Moves may use Photos. Please answer.'), true); }
      else if (S.photos === 'no') { a2 += say((P_.album ? t('系统没给照样访问整个图库的权限，放不了相簿。可以不勾相簿，', 'Still Moves has no access to the whole library, so there can be no album. Go without the album, ') : t('系统没让照样往“照片”里放。可以', 'Photos does not let Still Moves in. ')) + t('在“系统设置 → 隐私与安全性 → 照片”里打开照样，或者换个地方存。', 'allow it in System Settings → Privacy & Security → Photos, or save somewhere else.'), true); }
      else if (S.photos === 'unknown') { a2 += say(t('开始的时候，系统会问一次让不让照样进“照片”。', 'When you start, the system will ask once whether Still Moves may use Photos.')); }
      if (T.to_samsung) {
        a2 += where('library', t('给 iPhone 的 ' + photos(T.to_iphone) + '进“照片”图库' + (P_.album ? '，放在“照样”相簿。' : '。'), photos(T.to_iphone) + ' for iPhone ' + plural(T.to_iphone, 'goes', 'go') + ' into Photos' + (P_.album ? ', album “Still Moves”.' : '.'))) +
          where('folder', t('给三星的 ' + photos(T.to_samsung) + '进不了图库，另放一个新建的文件夹。', photos(T.to_samsung) + ' for Samsung cannot go into Photos. ' + plural(T.to_samsung, 'It goes', 'They go') + ' to a new folder.') + (d.problem ? '' : '<br>' + mono(d.path)) + ' ' + change);
      }
      var to = d.problem && !folderNo ? say(placeNo(d), !silent(d.problem)) + say(change) : where('folder', mono(d.path) + ' ' + change);
      a2 += folderNo ? none : say(t('进图库的先在' + (T.to_samsung ? '同一个文件夹里' : '新建的文件夹里') + '转好，图库收下以后清掉，不留两份。', 'What goes into Photos is made in ' + (T.to_samsung ? 'the same' : 'a new') + ' folder first and cleared away once Photos has it. ') + space()) + (T.to_samsung && !d.problem ? '' : to);
    } else if (S.place === 'beside') {
      a2 = d.problem ? say(placeNo(d) + (d.problem === 'denied' ? t('不能和原片放一起，换一种存法。', ' New files cannot go next to these originals. Choose another way to save.') : ''), !silent(d.problem))
        : say(t('新文件放在每张原片旁边，名字后面加“' + esc(P_.suffix) + '”，不会盖掉任何文件。', 'Each new file sits next to its original, with “' + esc(P_.suffix) + '” added to the name. Nothing is replaced. ') + space());
    } else {
      a2 = (P_.place === 'library' ? say(t('给三星的进不了“照片”图库，改成放新建的文件夹。', 'Photos for Samsung cannot go into the Photos library, so they go to a new folder.'), true) : '') +
        (folderNo ? none + say(change) : d.problem ? say(placeNo(d), !silent(d.problem)) + say(change) : where('folder', mono(d.path)) + say((d.parent ? t('在你选的地方新建，子文件夹照原样排。', 'A new folder in the place you chose, same subfolders. ') : t('另外新建的文件夹，子文件夹照原样排。', 'A folder of its own, same subfolders. ')) + space() + ' ' + change));
    }
    if (tight) { a2 += say(t('这块盘可能不够放。满了会自己停下，转好的都在。以前转过的不占新地方。', 'This disk may be too small. It stops when the disk is full and keeps what is done.'), true); }

    if (P_.trash) {
      a3 = say(T.movable ? t('新文件核对过，才把它的原片' + W.toTrash + '，清空以前能放回原处。' + (certain() ? '一定留下 ' + photos(certain()) + '：' + certainWhy() + '。没转成的也留下。' : '没转成的，原片留下。'), 'An original goes to the ' + W.trash + ' only after its new file has been checked, and can be put back until the ' + W.trash + ' is emptied. ' + (certain() ? 'Staying for certain: ' + photos(certain()) + ' (' + certainWhy() + '). ' : '') + 'Originals of any that fail stay.') : t('这批的原片都会留下，没有能移走的：' + certainWhy() + '。', 'All originals of this batch will stay; none can be moved: ' + certainWhy() + '.'), true) +
        (S.bins === 'some' ? say(t('有的原片所在的盘没有' + W.trash + '，那些原片留下，不会直接删。', 'Some originals are on a disk without a ' + W.trash + '. Those stay; nothing is deleted.'), true) : '') +
        '<p class="rn-caption">' + t('这一项不会记住，每一批都要自己选。', 'This choice is never remembered. You pick it for every batch.') + '</p>';
    } else {
      a3 = say(t('原片不删、不移动、不覆盖。', 'Originals are never deleted, moved or replaced.') + (S.bins === 'none' ? t('这块盘没有' + W.trash + '，所以不能选移走。', ' This disk has no ' + W.trash + ', so moving them is not possible.') : ''));
    }
    var libNo = T.from_samsung && P_.which !== 'samsung' ? '' : t('给三星的进不了“照片”图库', 'Photos for Samsung cannot go into the Photos library');
    var binNo = S.bins === 'none' ? t('原片所在的盘没有' + W.trash + '，不能移走', 'The originals are on a disk without a ' + W.trash) : '';
    return '<div class="f2-plan">' +
      ask('which', t('转成什么', 'Convert'), P_.which, [['iphone', t('都给 iPhone', 'All for iPhone')], ['samsung', t('都给三星', 'All for Samsung')], ['both', t('两边都转', 'Both ways')]], say(a1)) +
      ask('place', t('存到哪里', 'Save to'), S.place, [['folder', t('新建文件夹', 'New folder')], ['beside', t('和原片放一起', 'Beside originals')]].concat(MAC ? [['library', t('“照片”图库', 'Photos library'), libNo]] : []), a2) +
      ask('trash', t('原片', 'Originals'), P_.trash ? 'move' : 'keep', [['keep', t('留着', 'Keep')], ['move', t('转好后' + W.toTrash, W.toTrash + ' when done'), binNo]], a3) + '</div>';
  }

  function promises() {
    return list([
      { icon: 'shield', tone: 'accent', title: t('原片默认留着', 'Originals stay where they are'), meta: t('不删，不覆盖。只有你自己给这一批选了“转好后' + W.toTrash + '”，才会移走。', 'Never deleted or replaced. They go to the ' + W.trash + ' only if you choose that for a batch.') },
      { icon: 'offline', tone: 'accent', title: t('不联网', 'Offline'), meta: t('不上传，不收集数据。', 'Nothing is uploaded, nothing is collected.') },
      { icon: 'image', tone: 'accent', title: t('画面原样', 'Same picture'), meta: t('照片和那一小段视频，画面都和原来一样。', 'Photo and clip keep exactly the picture they had.') },
      { icon: 'swap', tone: 'accent', title: t('三星和 iPhone 互转', 'Samsung and iPhone, both ways'), meta: t('小米、华为即将支持。', 'Xiaomi and Huawei are coming.') }
    ]);
  }
  function lossRow(done) {
    var T = S.tally; if (!T.keep) { return null; }
    var what = lossText(T.keep_by);
    return done
      ? { icon: 'warn', tone: 'warning', title: t(photos(T.keep) + '丢了一点东西', photos(T.keep) + ' lost something'), meta: what + (S.plan.trash ? t('。原片里都还在，所以' + (T.keep === 1 ? '原片留下了。' : '这些原片都留下了。'), plural(T.keep, '. It is all still in the original, so that was not moved.', '. It is all still in the originals, so these were not moved.')) : t('。原片里都还在，建议留着原片。', plural(T.keep, '. It is all still in the original, so keep that.', '. It is all still in the originals, so keep them.'))), act: 'losses' }
      : { icon: 'warn', tone: 'warning', title: t('其中 ' + photos(T.keep) + '会丢一点东西', photos(T.keep) + ' will lose something'), meta: what + t('，新文件里放不下。画面不受影响，' + (S.plan.trash ? (T.keep === 1 ? '它的原片一定留下。' : '这些的原片一定留下。') : '建议留着原片。'), plural(T.keep, ': the new file has', ': the new files have') + ' no place for it. The picture is not affected. ' + (S.plan.trash ? plural(T.keep, 'Its original always stays.', 'Their originals always stay.') : plural(T.keep, 'Keep the original.', 'Keep the originals.'))), count: num(T.keep), unit: t('张', ''), act: 'losses' };
  }
  /* 提示不是丢失，和上面分开说。安卓相册可能认不出的单独一行，其余的合在一起 */
  var ODD = 'android_mark_unusual';
  function hintRows(done) {
    var by = S.tally.hint_by, n = by[ODD], rest = Object.keys(by).filter(function (k) { return k !== ODD; });
    return [
      n && { icon: 'info', tone: 'accent', title: t((done ? '' : '其中 ') + photos(n) + '可能被安卓相册当成普通照片', photos(n) + ' may be listed as ordinary on Android'), meta: t('照片自带的说明信息写法少见，转好以后可能认不出是会动的。照片和视频都在，不算丢失。', plural(n, 'Its own description has an unusual form, so Android’s media library may not see that it moves.', 'Their own description has an unusual form, so Android’s media library may not see that they move.') + ' Picture and video are both there; this is not a loss.'), count: num(n), unit: t('张', ''), act: 'hints:' + ODD },
      rest.length && { icon: 'info', title: t('另外说一声', 'Good to know'), meta: join(rest.map(function (k) { return each(hint(k)[0], by[k]); })) + t('。这些不算丢失。', '. These are not losses.'), act: 'hints' }
    ];
  }
  /* 已经是目标格式的、现在还不能转的：都原样不动，点进去是清单 */
  function skipRows() {
    var T = S.tally, n = coming(), iphone = S.plan.which === 'iphone';
    return [
      T.skipped && { icon: 'skip', title: iphone ? t('已经是 iPhone 的，跳过', 'Already for iPhone, skipped') : t('已经是三星的，跳过', 'Already for Samsung, skipped'), meta: iphone ? t('实况照片 ' + pairs(T.skipped) + '。原样不动。', many(T.skipped, 'Live Photo') + plural(T.skipped, '. Left as it is.', '. Left as they are.')) : t('三星动态照片 ' + photos(T.skipped) + '。原样不动。', many(T.skipped, 'motion photo') + plural(T.skipped, '. Left as it is.', '. Left as they are.')), count: num(T.skipped), unit: iphone ? t('对', '') : t('张', ''), act: 'skips:' + S.plan.which },
      n && { icon: 'info', title: t('现在还不能转，跳过', 'Cannot be converted yet, skipped'), meta: t('别的手机的动态照片：', 'Motion photos of other phones: ') + makers() + t('。以后支持了再转。', '. Convert them once they are supported.'), count: num(n), unit: t('张', ''), act: 'skips:coming' }
    ];
  }
  function plainRow() {
    var c = S.counts, n = c.plain + 2 * c.live + c.videos + c.others + c.made;
    var meta = [c.plain && t('普通照片 ' + photos(c.plain), many(c.plain, 'ordinary photo')), c.live && t('以前从三星转好的实况照片 ' + pairs(c.live), pairs(c.live) + ' converted from Samsung earlier'), c.made && t('以前放在原片旁边的新文件 ' + num(c.made) + ' 个', many(c.made, 'earlier result') + ' beside originals'), c.videos && t('视频 ' + num(c.videos) + ' 个', many(c.videos, 'movie')), c.others && t('不是照片的文件 ' + num(c.others) + ' 个', many(c.others, 'other file'))];
    var left = [c.ours && t('以前转好的文件夹 ' + num(c.ours) + ' 个', many(c.ours, 'folder') + ' of earlier results'), c.links && t('链接 ' + num(c.links) + ' 个', many(c.links, 'link')), c.hidden && t('隐藏文件夹 ' + num(c.hidden) + ' 个', many(c.hidden, 'hidden folder'))].filter(Boolean);
    if (!n && !left.length) { return null; }
    return { icon: 'skip', title: t('不用转', 'Nothing to do'), meta: join(meta) + (n ? t('。', '. ') : '') + (left.length ? t('没进去看：', 'Not looked into: ') + join(left) + t('。', '.') : ''), count: num(n), unit: t('个', '') };
  }
  /* 内容一样的几份只转一份，按内容认，不看文件名 */
  function twinRow() {
    var n = S.counts.twins; if (!n) { return null; }
    return { icon: 'copy', title: t('内容一样的，只转一份', 'Same content, converted once'), meta: t('还有 ' + photos(n) + '和别的一模一样，不重复转。', plural(n, 'An exact copy of another one in here. It is not converted again.', 'Exact copies of others in here. They are not converted again.')), count: num(n), unit: t('张', '') };
  }
  function knownRow() {
    var n = S.tally.known; if (!n) { return null; }
    return { icon: 'ok', tone: 'success', title: t('其中 ' + photos(n) + '以前转过', photos(n) + plural(n, ' was', ' were') + ' converted before'), meta: t('按内容认出来的，用的是原来那份，没有重复存。', plural(n, 'Recognised by its content. The earlier result is used, nothing was stored twice.', 'Recognised by their content. The earlier results are used, nothing was stored twice.')), count: num(n), unit: t('张', '') };
  }
  function spoiledRow() {
    var n = S.tally.spoiled; if (!n) { return null; }
    return { icon: 'warn', tone: 'warning', title: t('有 ' + photos(n) + '以前那份坏了', photos(n) + ' had a damaged earlier file'), meta: t('已经另存了一份好的，坏的没动。点开看是哪几个文件。', plural(n, 'A good one was made. The damaged one was left alone; open this to see which.', 'Good ones were made. The damaged ones were left alone; open this to see which.')), count: num(n), unit: t('张', ''), act: 'losses:earlier_spoiled' };
  }
  function beforeRows() {
    var b = S.tally.before_by;
    return troubles().map(function (k) {
      var x = problem(k); return { icon: { danger: 'bad', warning: 'warn' }[x[1]] || 'info', tone: x[1], title: x[0], meta: k === 'half' ? t('只有照片没有 MOV，或者反过来。先不转。', 'Photo without MOV, or the other way round. Left out for now.') : k === 'broken' ? t('可能没拷完。先不转。', 'Probably not copied completely. Left out for now.') : x[2], count: num(b[k]), unit: t('个', ''), act: 'problems:' + k };
    });
  }
  function soFar(T) {
    var left = T.total - T.done - T.failed, K = S.tally, p = S.plan;
    return list([
      { icon: 'ok', tone: 'success', title: t('转好', 'Converted'), meta: p.place === 'library' ? t('全部转完以后，再把给 iPhone 的放进“照片”。', 'Those for iPhone go into Photos after everything is converted.') : p.place === 'beside' ? t('已经在原片旁边，可以先用。', 'Next to the originals already, ready to use.') : t('已经在新文件夹里，可以先用。', 'In the new folder already, ready to use.'), count: num(T.done), live: 'done', unit: t('张', '') },
      T.failed && { icon: 'bad', tone: 'danger', title: t('没转成', 'Not converted'), meta: t(T.failed === 1 ? '它的原片没动。转完可以只重试它。' : '这些的原片没动。转完可以只重试这些。', plural(T.failed, 'Its original is untouched. You can try just this one again afterwards.', 'Their originals are untouched. You can try just these again afterwards.')), count: num(T.failed), live: 'failed', unit: t('张', ''), act: 'problems' },
      left && { icon: 'clock', title: t('还没轮到', 'Still to do'), count: num(left), live: 'left', unit: t('张', '') },
      p.place === 'library' && K.done_iphone && { icon: 'library', tone: 'accent', title: t('已经在“照片”里', 'In Photos already'), count: num(K.imported), live: 'inphotos', unit: t('张', '') },
      p.trash && { icon: 'trash', tone: K.moved ? 'success' : '', title: t('原片已' + W.toTrash, 'Originals in the ' + W.trash), meta: S.ended ? t('你点过“到此为止”，没移的都留着。', 'You chose “Stop Here”, so those that have not moved stay.') : K.vanished || K.moved && !(K.pending + K.to_move + K.not_in_photos) ? '' : K.moved ? t('别的要全部转完、核对过，能移的才移。', 'Of the others, those that can be moved go only after everything is converted and checked.') : t('全部转完、核对过，能移的才移。', 'Those that can be moved go only after everything is converted and checked.'), count: num(K.moved), live: 'moved', unit: t('张', '') },
      p.trash && K.stay_by.back && { icon: 'shield', tone: 'accent', title: stay('back')[0], meta: t('那时候内容没变，所以留着，不再移。', plural(K.stay_by.back, 'Its content was unchanged then, so it stays and is not moved any more.', 'Their content was unchanged then, so they stay and are not moved any more.')), count: num(K.stay_by.back), unit: t('张', ''), act: 'stays:back' },
      p.trash && K.stay_by.unclear && { icon: 'shield', tone: 'accent', title: stay('unclear')[0], meta: unclearNote(), count: num(K.stay_by.unclear), unit: t('张', ''), act: 'stays:unclear' }
    ]);
  }
  function progress(T, p, tone, text) {
    return '<div class="zy-big"><span class="rn-figure">' + live('sum', num(T.done + T.failed)) + '</span><span class="rn-body">/ ' + photos(T.total) + '</span></div>' +
      '<div class="zy-progress"><span class="rn-progress' + (tone ? ' rn-progress--' + tone : '') + '" role="progressbar" aria-label="' + t('转了多少', 'Progress') + '" aria-valuemin="0" aria-valuemax="100" data-bar><span></span></span><p class="rn-caption">' + live('note', text) + '</p></div>';
  }

  /* 都转完了，停在后面两步里的哪一步，还剩多少。都不剩时只差收尾 */
  function step() {
    var T = S.tally, move = T.to_move && (!T.not_in_photos || S.live.phase === 'move' || T.moved);
    return { move: move, n: move ? T.to_move : T.not_in_photos };
  }
  function restText(n, move) {
    return move ? t(num(n) + ' 张原片' + (S.tally.vanished ? '' : '还') + '没移' + (S.tally.cut ? '完' : ''), many(n, 'original') + ' not ' + (S.tally.cut ? 'completely ' : '') + 'moved' + (S.tally.vanished ? '' : ' yet')) : t(num(n) + ' 张还没放进“照片”', photos(n) + ' not in Photos yet');
  }
  /* 接着来会转几张，和 Job::go_on 一致：先只做点名要的；都做完了，又没点过“到此为止”，才轮到别的 */
  function toGo() { var T = S.tally; return T.pending || (S.ended || T.to_move || T.not_in_photos ? 0 : T.left); }
  function leftOut() { var n = S.tally.pending + S.tally.left - toGo(); return n ? t('另外 ' + photos(n) + '这次先不转。', ' ' + many(n, 'other photo') + ' will not be converted this time.') : ''; }
  /* 停下的时候做到了哪里。转完以后不能再说 70 / 70、100%：还有事没做完 */
  function reached(tone, text) {
    var T = S.tally, x = step(), other = x.move ? T.not_in_photos : T.to_move;
    if (T.total - T.done - T.failed) { return progress(T, tallyPct(), tone, text); }
    var rest = restText(x.n, x.move), n = num(x.n);
    return (x.n ? '<div class="zy-big"><span class="rn-figure">' + live('sum', n) + '</span><span class="rn-body">' + rest.slice(n.length).trim() + '</span></div>' : '') +
      '<div class="zy-progress"><p class="rn-caption">' + live('note', (x.n ? t((T.total === 1 ? '' : '都') + '已经转完，停在' + (x.move ? '移原片' : '放进“照片”') + '这一步。', 'Everything is converted. It stopped while ' + (x.move ? 'moving originals' : 'adding to Photos') + '. ') : t((T.total === 1 ? '' : '都') + '已经转完，只差收尾。', 'Everything is converted; only the clearing up is left. ')) + (x.n && other ? t('另外还有 ', 'Also ') + restText(other, !x.move) + t('。', '. ') : '') + text) + '</p></div>';
  }

  /* ---------- 每一步 ---------- */
  function emptyView() {
    return stage(
      '<div class="rn-satin rn-satin--grand rn-has-hem"><div class="zy-satin-text"><h1 class="rn-display-compact" tabindex="-1">' + t('把照片或文件夹拖进来', 'Drop photos or folders here') + '</h1><p class="rn-body">' + t('三星动态照片和 iPhone 实况照片互相转。往哪边转，程序自己认，混在一起也行。', 'Turns Samsung motion photos into iPhone Live Photos and back. It sees by itself which way each one goes, even in a mix.') + '</p></div><span class="rn-hem" aria-hidden="true"></span></div>' +
      actions(MAC ? btn('primary', t('选照片或文件夹…', 'Choose Photos or Folders…'), act('pick:both'), 'folder') : btn('primary', t('选文件夹…', 'Choose Folders…'), act('pick:folder'), 'folder') + btn('outline', t('选照片…', 'Choose Photos…'), act('pick:files'), 'image'), kbd(W.open)),
      h2(t('放心拖', 'Safe to drop')) + promises());
  }
  function dragView() {
    /* 盘还没回应，就不知道哪些是文件夹，先只说几样东西 */
    var d = drag.folders, f = drag.all - d, a = d == null ? [t(num(drag.all) + ' 样东西', drag.all === 1 ? 'one thing' : num(drag.all) + ' things')] : [d && (zh ? num(d) + ' 个文件夹' : num(d) + (d === 1 ? ' folder' : ' folders')), f && files(f)];
    var busy = /^(working|scanning|opening|leaving)$/.test(S.stage) || S.import.running;
    return '<div class="zy-stage zy-stage--fill"><div class="rn-card rn-stitch zy-drop">' + ic(busy ? 'clock' : 'drop') + '<h1 class="rn-title" tabindex="-1">' + (busy ? t('这一批还没忙完', 'Still busy with the last ones') : t('松手，开始查', 'Let go to start looking')) + '</h1><p class="rn-body">' + (busy ? t('等它停下来，再拖新的进来。', 'Wait until it is done, then drop new ones.') : t('拖进来 ', '') + a.filter(Boolean).join(t('、', ' and ')) + t('。先只是看，不动任何文件。', '. It only looks first and changes nothing.')) + '</p></div></div>';
  }
  /* 上次那批还没打开：放新文件的盘可能很久才回应 */
  function openingView() {
    return '<div class="zy-stage zy-stage--one"><div class="rn-card rn-stitch"><div class="rn-empty"><span class="rn-spinner" aria-hidden="true"></span><h1 class="rn-empty__title rn-title-compact" tabindex="-1">' + t('正在打开上次那批', 'Opening the last batch') + '</h1><p class="rn-empty__text">' + t('要是一直停在这里，多半是放新文件的盘没有回应。看看那个盘，或者先关掉窗口，下次再开。', 'If this does not go on, the disk with the new files probably does not answer. Have a look at that disk, or close the window and open it again later.') + '</p>' + waitNote() + '</div></div></div>';
  }
  /* 用户说不要这一批了，还在最后看一眼原片、把结果记下来 */
  function leavingView() {
    return '<div class="zy-stage zy-stage--one"><div class="rn-card rn-stitch"><div class="rn-empty"><span class="rn-spinner" aria-hidden="true"></span><h1 class="rn-empty__title rn-title-compact" tabindex="-1">' + t('正在收尾', 'Finishing up') + '</h1><p class="rn-empty__text">' + t('最后看一眼原片都在不在。要是一直停在这里，多半是哪个盘没有回应。这时可以关掉窗口，这一批会照原样留着，下次再开还在。', 'It has a last look whether the originals are there. If this does not go on, a disk probably does not answer. Then you can close the window: this batch stays as it was and is here the next time.') + '</p>' + waitNote() + '</div></div></div>';
  }
  function scanningView() {
    var c = S.scan;
    return stage(kicker(t('只是看，不改任何文件。查完会停在这里等你。', 'Only looking, nothing is changed. It will wait for you afterwards.')) + h1(t('正在查有哪些照片', 'Looking for photos')) + waitNote() +
      '<div class="zy-big"><span class="rn-figure">' + live('files', num(c.files)) + '</span><span class="rn-body">' + t('个文件查过了', plural(c.files, 'file', 'files') + ' looked at') + '</span></div>' +
      '<div class="rn-loading"><span class="rn-spinner" aria-hidden="true"></span>' + t('还在查，总数要查完才知道', 'Still looking. The total is known at the end.') + '</div>' + well(t('正在查', 'Looking in'), c.folder, 'folder') + actions(btn('outline', t('不查了', 'Stop Looking'), act('cancel'))),
      h2(t('已经找到', 'Found so far')) + list([
        { icon: 'split', tone: 'accent', title: t('三星动态照片，能转成实况照片', 'Samsung motion photos'), count: num(c.to_iphone), live: 'a', unit: t('张', '') },
        { icon: 'merge', tone: 'accent', title: t('实况照片，能转成三星动态照片', 'iPhone Live Photos'), count: num(c.to_samsung), live: 'b', unit: t('对', '') },
        { icon: 'skip', title: t('普通照片，不用转', 'Ordinary photos, nothing to do'), count: num(c.plain), live: 'c', unit: t('张', '') },
        { icon: 'warn', tone: 'warning', title: t('有点问题', 'Something is wrong'), meta: t('文件不完整、不支持、没权限。查完可以细看。', 'Incomplete, not supported or no permission. Details afterwards.'), count: num(c.trouble), live: 'd', unit: t('个', '') }
      ]));
  }
  function noneView(looked) {
    var T = S.tally, iphone = S.plan.which === 'iphone', name = iphone ? 'iPhone' : t('三星', 'Samsung'), other = iphone ? t('三星', 'Samsung') : 'iPhone';
    return '<div class="zy-stage zy-stage--one"><div class="rn-card rn-stitch"><div class="rn-empty">' + ic('ok') + '<h1 class="rn-empty__title rn-title-compact" tabindex="-1">' + t('这一批能转的已经都是 ' + name + ' 的了', 'What could be converted is already for ' + name) + '</h1><p class="rn-empty__text">' + looked + t('。', '. ') +
      t((S.last ? '照上次的选法' : '选的是') + '“都给 ' + name + '”，没有要转的。' + (iphone ? '实况照片 ' + pairs(T.skipped) : '三星动态照片 ' + photos(T.skipped)) + '跳过，原样不动。', (S.last ? 'With last time’s choice, “All for ' : 'With “All for ') + name + '”, there is nothing to convert. ' + many(T.skipped, iphone ? 'Live Photo' : 'motion photo') + ' skipped and left as ' + plural(T.skipped, 'it is', 'they are') + '.') + '</p>' +
      actions(btn('soft', t('换一批', 'Choose Others'), act('reset')), btn('outline', t('改成都给' + (iphone ? other : ' ' + other) + '，转这 ' + photos(T.skipped), plural(T.skipped, 'Convert This One', 'Convert These ' + num(T.skipped)) + ' for ' + other + ' Instead'), act('plan:which:' + (iphone ? 'samsung' : 'iphone')))) + '</div></div>' + h2(t('这次不转，原样不动', 'Left as they are')) + list(skipRows().concat(beforeRows(), [plainRow()])) + '</div>';
  }
  function reviewView() {
    var T = S.tally, c = S.counts, looked = t('查了 ' + files(c.files) + '，用了 ' + span(S.scan_ms), 'Looked at ' + files(c.files) + ' in ' + span(S.scan_ms));
    if (!T.total && T.skipped) { return noneView(looked); }
    if (!T.total) {
      var bad = beforeRows();
      return '<div class="zy-stage zy-stage--one"><div class="rn-card rn-stitch"><div class="rn-empty">' + ic('image') + '<h1 class="rn-empty__title rn-title-compact" tabindex="-1">' + t('这里面没有能转的', 'Nothing to convert here') + '</h1><p class="rn-empty__text">' + looked + t('。', '. ') + (bad.length ? t('有问题的在下面，处理好再查一遍。', 'Those with a problem are below.') : coming() ? t('别的手机的动态照片，现在还不能转。', 'Motion photos of other phones cannot be converted yet.') : t('都不用动。', 'Nothing needs to be done.')) + '</p>' + btn('soft', t('换一批', 'Choose Others'), act('reset')) + '</div></div>' + list(skipRows().concat([plainRow()], bad)) + (bad.length ? actions(btn('outline', t('再查一遍', 'Look Again'), act('rescan'), 'retry')) : '') + '</div>';
    }
    var d = S.dest, trash = S.plan.trash, reset = link(t('回到默认', 'Back to defaults'), 'defaults');
    var lead = usualPlan() ? t('下面都替你选好了，可以直接开始。', 'Everything below is already chosen. You can just start.') : S.last ? t('这次照上次的选法。', 'Same choices as last time. ') + reset : reset;
    var no = startNo();
    var go = d.problem === 'none' ? btn('primary', t('选放哪…', 'Choose a Place…'), act('dest'), 'folder') : btn('primary', t('开始转 ' + photos(T.total), 'Convert ' + photos(T.total)) + (trash ? '…' : ''), act('start') + (no ? ' disabled aria-describedby="no"' : '')) + kbd(W.start);
    var hero = kicker(looked + t('。', '. ') + lead) + h1(t('找到 ' + photos(T.from_samsung + T.from_iphone) + '能转的', photos(T.from_samsung + T.from_iphone) + ' can be converted')) + planCard() +
      '<div class="f2-go">' + go + btn('', t('换一批', 'Choose Others'), act('reset')) + (no ? '<p class="f2-say f2-say--warn" id="no" role="status">' + t('还不能开始。', 'It cannot start yet. ') + no + '</p>' : '') + cap(trash ? t('开始前再跟你对一次数。', 'You will see the numbers once more before it starts.') : t('开始后不再问。中途可以暂停。', 'No more questions after this. You can pause any time.')) + '</div>';
    var going = S.first.length ? S.first.map(function (f) { return { icon: 'image', tone: 'accent', title: '<span class="rn-numeric">' + named(f[0]) + '</span>', extra: flowTo(f[2] === 'iphone'), count: bytes(f[1]) }; }) : [
      T.to_iphone && { icon: 'split', tone: 'accent', title: t('三星动态照片，转成实况照片', 'Samsung motion photos become Live Photos'), extra: flowTo(true), count: num(T.to_iphone), unit: t('张', '') },
      T.to_samsung && { icon: 'merge', tone: 'accent', title: t('实况照片，转成三星动态照片', 'Live Photos become Samsung motion photos'), meta: t('照片和 MOV 按编号配对，不看文件名。', 'Photo and MOV are paired by their number, not by name.'), extra: flowTo(false), count: num(T.to_samsung), unit: t('对', '') }
    ];
    var staying = skipRows().concat(beforeRows(), [twinRow(), plainRow()]).filter(Boolean);
    return stage(hero, h2(t('这次转', 'Converting')) + list(going.concat([lossRow(false)], hintRows(false))) + (staying.length ? h2(t('这次不转，原样不动', 'Left as they are')) + list(staying) : ''), 'f2-review');
  }
  /* 有个盘几秒没回应了。程序打断不了已经发出去的读写，所以只说在等谁、等了多久、可以做什么 */
  function waitNote() {
    var w = S.waiting; if (!w) { return ''; }
    var two = w.folders.length > 1, work = S.stage === 'working' || S.stage === 'finished', s = live('wait', num(w.secs));
    return banner('warning', two ? t('这两个文件夹里，有一个没有回应', 'One of these two folders does not answer') : t('这个文件夹没有回应', 'This folder does not answer'),
      w.folders.map(path).join('') + t('已经等了 ' + s + ' 秒。看看网络、插头和电源。它一有回应，就会自己接着来。一直没有的话，只能等系统自己放弃，可能要好几分钟，有时更久，到时这里会说明。', 'Waiting for ' + s + ' s. Check the network, the plug and the power. Once it answers, this goes on by itself. If it never does, only the system can give up. That may take several minutes, sometimes longer; then you will be told here.') +
      (work ? t('做完的都记下了。', ' What is done is noted.') : S.stage === 'scanning' ? t('现在只是在看，没有改动文件。不想等，可以先关掉窗口。', ' It is only looking and has changed nothing. If you do not want to wait, you can close the window.') : ''));
  }
  function workingView() {
    var l = S.live, left = l.total - l.done - l.failed, note = pct() + '%', p = S.plan;
    if (S.closing) { note = S.waiting ? t('要等它有回应，或者系统放弃，才能关。', 'It can close once that folder answers, or the system gives up.') : t('等手上这几张收尾，然后就关。', 'Finishing the current files, then closing.'); }
    else if (acting) { note = S.waiting ? t('要等它有回应，或者系统放弃，才能停。', 'It can stop once that folder answers, or the system gives up.') : t('等手上这几张弄完就停。', 'Stopping after the current files.'); }
    else if (l.phase === 'convert' && l.ms > 3000 && l.bytes > 0 && left > 0) { note += t('，', ', ') + rough(l.bytes_left * l.ms / l.bytes) + t('。', '.'); }
    var next = l.phase === 'move' ? [] : [l.phase === 'convert' && p.place === 'library' && t('放进“照片”', 'add them to Photos'), p.trash && !S.ended && !S.tally.vanished && t('核对新文件、移走能移的原片', 'check the new files and move the originals that can be moved')].filter(Boolean);
    var title = { convert: t('正在转', 'Converting'), import: t('正在放进“照片”', 'Adding to Photos'), move: t('正在核对，移走原片', 'Checking and moving originals') }[l.phase];
    var bar = l.phase === 'convert' ? progress(l, pct(), '', note) : progress({ done: l.step, failed: 0, total: l.steps }, pct(), '', note);
    var what = l.phase === 'import' ? '' : well(l.phase === 'move' ? t('正在核对', 'Checking') : t('正在转', 'Working on'), l.current, 'current');
    return stage(kicker((S.waiting ? t('现在暂停或者关窗口，也要先等那个文件夹。', 'To pause or to close the window, it has to wait for that folder first.') : t('可以直接关窗口，下次打开接着来。', 'You can just close the window. Next time it goes on from here.')) + (next.length ? t((l.phase === 'import' ? '放好' : '转完') + '以后接着' + next.join('，再') + '。', ' Afterwards it will ' + next.join(', then ') + '.') : '')) + h1(title) + waitNote() + bar + what + actions(btn('soft', t('暂停', 'Pause'), act('pause') + (acting || S.closing ? ' disabled' : ''), 'pause'), kbd(W.pause)), h2(t('到现在', 'So far')) + soFar(l));
  }
  function unclearNote() { var n = S.tally.stay_by.unclear; return t('在原处，分不清是没移成，还是你放回来的，所以不再移。想移的话，自己移。', plural(n, 'It was in its place, and it cannot be told whether it never moved or you put it back, so it is not moved any more. Move it yourself if you like.', 'They were in their place, and it cannot be told whether they never moved or you put them back, so they are not moved any more. Move them yourself if you like.')); }
  function lostBanner() {
    var by = S.tally.stay_by, a = by.altered, u = by.unseen, n = by.vanished, bin = W.trash;
    var end = t('新文件转好时核对过，都在。这一批后面的原片都不再移。', 'The new files were checked and are all there. No more originals of this batch will be moved.') + ' ';
    var one = function (k, title, text) { return banner('danger', title, text + end + link(t('看是哪几张', 'See which'), 'stays:' + k), 'alert'); };
    return (n ? one('vanished', t(photos(n) + '的原片不在原处，也没法确认在' + bin + '里', many(n, 'original') + ' not in place, and not confirmed to be in the ' + bin), t('可能已经被系统直接删掉，也可能被别的程序移走了。先别清空' + bin + '，进去找找看。', plural(n, 'The system may have deleted it, or another program moved it.', 'The system may have deleted them, or another program moved them.') + ' Do not empty the ' + bin + ' yet; have a look in it. ')) : '') +
      (a ? one('altered', t(photos(a) + '的原片，原处的文件已经不是原来那个', many(a, 'original') + ' with a different file in ' + plural(a, 'its', 'their') + ' place'), t('可能被改过，也可能被换了。现在在那里的没有动。先别清空' + bin + '：要是 MOV 已经移进去了，清单里会写，可以放回来。', plural(a, 'It was edited, or replaced.', 'They were edited, or replaced.') + ' What is there now was not touched. Do not empty the ' + bin + ' yet: if a MOV has already moved there, the list says so, and you can put it back. ')) : '') +
      (u ? one('unseen', t(photos(u) + '的原片，看不到还在不在', many(u, 'original') + ' could not be looked at'), t('移到一半断了，后来它在的地方又看不了，可能是盘没接上，也可能是没有权限。先别清空' + bin + '。能看了以后，到原处和' + bin + '里都找一找。', 'The move was interrupted, and then the place could not be looked at: the disk may be unplugged, or access denied. Do not empty the ' + bin + ' yet. Once you can, look in both places. ')) : '');
  }
  function tornBanner() {
    var split = S.tally.stay_by.split || 0;
    return split ? banner('danger', t(photos(split) + '的照片和 MOV 分开了', plural(split, '1 photo and its MOV are apart', num(split) + ' photos and their MOVs are apart')), t('一个已经在' + W.trash + '里，另一个还在原处，没有再移。趁' + W.trash + '还没清空，把' + W.trash + '里的那个放回原处。', plural(split, 'One of the two', 'One of each two') + ' is in the ' + W.trash + ', the other is still in its place and was left there. Put back the one in the ' + W.trash + ' before that is emptied. ') + link(t('看是哪几张', 'See which'), 'stays:split'), 'alert') : '';
  }
  /* 换过地方：旧地方没转完的，另外找时间清。清不掉就说在哪里。那里也可能有别人放的文件，所以不教人照着样子删 */
  function halfNote() {
    var n = S.halves.length, u = S.unsure.length, p = S.parts.length;
    return (n ? banner('warning', t('以前放新文件的地方，可能还有没转完的半截文件', 'Half-written files may be left in the earlier place'), t('还没能清掉，可能是那里现在看不了。照样开着的时候会一直再试，清掉了这里就不再写。想自己删，只删名字用“.stillmoves-”开头、“.part”结尾的，别的都别动，可能是你自己的。', 'They could not be removed yet; perhaps it cannot be reached now. Still Moves keeps trying while it is open, and once they are gone, this note goes too. If you want to delete them yourself, delete only names that begin with “.stillmoves-” and end with “.part”. Leave everything else alone, it may be yours.')) + '<div class="zy-paths">' + S.halves.map(path).join('') + '</div>' : '') +
      (u ? banner('secondary', t('有 ' + num(u) + ' 个 MOV 旁边没有照片，照样没动', plural(u, '1 MOV has no photo next to it and was left alone', num(u) + ' MOVs have no photo next to them and were left alone')), t('可能是没转完留下的，也可能是你自己放过去的，分不清，所以都留着。它可能是唯一的一份，删之前先打开看看。', plural(u, 'It', 'Each') + ' may be left from work that was cut off, or you may have put ' + plural(u, 'it', 'them') + ' there yourself. That cannot be told, so nothing was deleted. ' + plural(u, 'It', 'Each') + ' may be the only copy: open it before you delete it.')) + '<div class="zy-paths">' + S.unsure.map(path).join('') + '</div>' : '') +
      (p ? banner('secondary', t('放新文件的地方，可能还有没删掉的临时文件', 'Temporary files may be left where the new files went'), t('转好的照片不受影响。可能是别的程序正占着它们，也可能是那里现在看不了。照样开着的时候会一直再试，删掉了这里就不再写。想自己删，只删名字用“.stillmoves-”开头、“.part”结尾的。', 'The converted photos are fine. Perhaps another program has these files open, or the place cannot be reached now. Still Moves keeps trying while it is open, and once they are gone, this note goes too. If you want to delete them yourself, delete only names that begin with “.stillmoves-” and end with “.part”.')) + '<div class="zy-paths">' + S.parts.map(path).join('') + '</div>' : '');
  }
  function stoppedView() {
    var T = S.tally, why = S.stop, at = tallyPct() + '%', left = toGo(), O = originals();
    var text = (left ? t(at + '，还剩 ' + photos(left) + '。', at + ', ' + photos(left) + ' left.') : '') + leftOut(), on = left ? '接着转' : '接着来', here = btn('', t('到此为止', 'Stop Here'), act('here')), go = left ? t('接着转', 'Go On') : t('接着来', 'Go On');
    var side = (T.vanished && why !== 'vanished' ? lostBanner() : '') + tornBanner() + halfNote() + h2(t('到现在', 'So far')) + soFar(T) + (S.plan.trash && T.to_move ? '<p class="rn-caption">' + t('点“到此为止”，还没移的原片就都留着。', 'If you stop here, originals that have not moved yet all stay.') + cutNote() + '</p>' : ''), dst = S.dests[S.dests.length - 1] || S.source;
    var stop = left || T.left ? t('转到 ' + at + ' 停下了。', 'Stopped at ' + at + '.') : t((T.total === 1 ? '' : '都') + '转完了，后面的还没做完。', 'Everything is converted; what comes after is not finished.');
    if (why === 'photos_denied') {
      return stage(kicker(stop) + h1(t('没能放进“照片”', 'Could not add to Photos')) + banner('danger', S.plan.album ? t('系统没给访问整个图库的权限', 'No access to the whole library') : t('系统没让照样往“照片”里放', 'Photos did not let Still Moves in'), t('在“系统设置 → 隐私与安全性 → 照片”里打开照样，再试。也可以就留在新建的文件夹里，以后自己拖进“照片”。', 'Allow Still Moves in System Settings → Privacy & Security → Photos, then try again. Or leave the files in the new folder and drag them into Photos yourself later. ') + O, 'alert') + well(t('新文件现在在', 'The new files are in'), dst) +
        actions(btn('primary', t('再试一次', 'Try Again'), act('start')), btn('outline', t('留在文件夹里', 'Leave Them in the Folder'), act('keep')), here), side);
    }
    if (why === 'dest_denied' || why === 'dest_gone' || why === 'disk_full') {
      var clean = S.halves.length || S.unsure.length || S.parts.length ? '' : t('没有留下半截的新文件。', 'No half-written files are left. ');
      var x = {
        dest_denied: [t('新文件夹写不进去', 'The new folder cannot be written to'), t('新文件夹写不进去：没权限', 'No permission to write there'), O + t(clean + '换个地方放，再接着转。', ' ' + clean + 'Choose another place and go on.'), t('换个地方再试', 'Choose Another Place…'), t('再试一次', 'Try Again')],
        dest_gone: [t('放新文件的地方不见了', 'The new folder is gone'), t('可能是盘拔掉了，网络断了，或者文件夹被移走了', 'The disk may be unplugged, the network down, or the folder moved'), O + t('把盘或网络接回来，再接着转，或者换个地方放剩下的。', ' Connect the disk or the network again and go on, or put the rest somewhere else.'), t('换个地方接着转', 'Put the Rest Elsewhere…'), t('接好了，接着转', 'It Is Back, Go On')],
        disk_full: [t('磁盘满了，先停一下', 'The disk is full'), t('新文件夹所在的盘没地方了', 'No space left where the new files go'), safe() + t(clean + O + '腾出大约 ' + bytes(T.bytes_left) + '，或者换个地方放，再接着转。', clean + O + ' Free about ' + bytes(T.bytes_left) + ', or put the rest elsewhere.'), t('换个地方接着转', 'Put the Rest Elsewhere…'), t('腾好了，接着转', 'Made Space, Go On')]
      }[why];
      return stage(kicker(T.done ? stop : t(photos(T.total) + (T.total === 1 ? '，还没转。' : '，一张都还没转。'), plural(T.total, 'The one photo is not converted yet.', 'None of the ' + photos(T.total) + ' yet.'))) + h1(x[0]) + (T.done ? reached('danger', text) : '') + banner('danger', x[1], x[2], 'alert') + well(t('放新文件的地方', 'Place for the new files'), dst) + actions(btn('primary', x[3], act('dest')), btn('outline', x[4], act('start')), here), side);
    }
    /* 看不了不等于坏了：没有记成对不上，接好以后还能接着来 */
    if (why === 'dest_unread') {
      return stage(kicker(stop) + h1(t('新文件现在看不了', 'The new files cannot be read now')) + reached('danger', text) + banner('danger', t('可能是盘或网络断开了，也可能没有权限', 'The disk or the network may be disconnected, or access denied'), t('移原片、放进“照片”以前，都要把新文件从头读一遍。现在读不了，不是说新文件坏了。' + O + '等那里能打开了，再接着来：读过、对得上的，才往下做。', 'Before originals move or anything goes into Photos, each new file is read once more. Right now that is not possible, which does not mean that the files are damaged. ' + O + ' Once that place can be opened again, go on: only what was read and is right is used.'), 'alert') + well(t('看不了的是这里', 'This cannot be read'), S.shut || dst) + actions(btn('primary', t('能打开了，接着来', 'It Opens Again, Go On'), act('start'), 'play'), here), side);
    }
    /* 文件夹好好的，只有记着“哪些已经放进照片”的那个文件读不了：不是新文件的事，也不是盘的事 */
    if (why === 'book_unread') {
      return stage(kicker(stop) + h1(t('先不往“照片”里放了', 'Stopped adding to Photos')) + reached('danger', text) + banner('danger', t('记着哪些已放进“照片”的文件读不了', 'The file that notes what is in Photos cannot be read'), bookText() + O, 'alert') + well(t('读不了的是这个文件', 'This file cannot be read'), S.shut) +
        (S.plan.trash && !S.ended && (T.to_move || T.not_in_photos) ? '<p class="rn-caption">' + t('这一批选了移走原片：留在文件夹里的话，核对过、能移的原片还是会' + W.toTrash + '。', 'This batch moves originals: if you leave the new files in the folder, originals that are checked and can be moved still go to the ' + W.trash + '.') + '</p>' : '') +
        actions(btn('primary', t('弄好了，接着放', 'It Is Fixed, Go On'), act('start'), 'play'), btn('outline', t('留在文件夹里', 'Leave Them in the Folder'), act('keep')), here), side);
    }
    if (why === 'vanished') {
      return stage(kicker(stop) + h1(S.tally.stay_by.vanished ? t('有原片下落不明，已经停下', 'Stopped: an original is not accounted for') : S.tally.stay_by.altered ? t('有原片变了样，已经停下', 'Stopped: an original is not the same any more') : t('有原片看不到还在不在，已经停下', 'Stopped: an original could not be looked at')) + lostBanner() + actions(btn('primary', t('看是哪几张', 'See Which'), act('stays:' + doubts()[0])), btn('outline', t('打开' + W.trash, 'Open the ' + W.trash), act('trash')), here), side);
    }
    /* “到此为止”或“换一批”没能记下：不算数，这一批还和刚才一样 */
    if (why === 'unnoted') {
      /* 以前点过“到此为止”又重试的：那一次还算数，没记下的只是这一次 */
      var u = S.ended ? [t('重试的还没停下来。', 'What you tried again is not over yet.'), t('这一次没能记下', 'This time it could not be noted'), t('上次点的“到此为止”还算数，没记下的是这一次。腾出一点地方，再点一次，重试的就不再转。', 'Your earlier “Stop Here” still counts; only this one could not be noted. Free some space, then choose it again, and what you tried again is not converted any more. ')]
        : [t('这一批还没停下来。', 'This batch is not over yet.'), t('你的选择没能记下', 'Your choice could not be noted'), t('照样要先记下来，你的选择才算数。腾出一点地方，再点一次“到此为止”。你点之前，原片一张都不会动。', 'Your choice counts only once Still Moves has noted it. Free some space, then choose “Stop Here” again. No original moves until you click something. ')];
      return stage(kicker(u[0]) + h1(u[1]) + reached('danger', text) + banner('danger', t('这台电脑自己的盘可能满了', 'This computer’s own disk may be full'), u[2] + O + (T.cut ? '' : t('也可以先换一批，不过这一批下次打开可能还会问你。', ' You can also choose others first, but you may be asked about this batch again next time.')), 'alert') +
        actions(btn('primary', t('腾好了，到此为止', 'Made Space, Stop Here'), act('here')), btn('outline', go, act('start')), T.cut ? '' : btn('', t('换一批', 'Choose Others'), act('reset'))), side);
    }
    if (why === 'source_gone' || why === 'source_denied' || why === 'journal') {
      var y = why === 'journal' ? [t('记不了账，先停一下', 'Cannot keep notes'), t('这台电脑自己的盘可能满了', 'This computer’s own disk may be full'), t('照样要记下' + (left ? '转' : '做') + '到了哪一张。腾出一点地方，再' + on + '。' + safe() + O, 'Still Moves has to note how far it got. Free some space, then go on. ' + O), t('腾好了，' + on, 'Made Space, Go On')]
        : why === 'source_denied' ? [t('原片现在看不了', 'The originals cannot be looked at'), t('可能没有权限打开那个文件夹，也可能是和那边的连接断了', 'Access to the folder may be denied, or the connection to it lost'), safe() + t('看不了的原片没有再动。等那个文件夹能打开了，再' + on + '。', 'Originals that cannot be looked at are left alone. Once that folder can be opened again, go on.'), t('能打开了，' + on, 'It Opens Again, Go On')]
        : [t('原片所在的地方不见了', 'The originals are gone'), t('可能是盘拔掉了，网络断了，或者文件夹被移走了', 'The disk may be unplugged, the network down, or the folder moved'), safe() + t('把盘或网络接回来，再' + on + '。', 'Connect the disk or the network again, then go on.'), t('接好了，' + on, 'It Is Back, Go On')];
      return stage(kicker(stop) + h1(y[0]) + reached('danger', text) + banner('danger', y[1], y[2], 'alert') + (why === 'journal' ? '' : why === 'source_denied' && S.shut ? well(t('看不了的是这个文件夹', 'This folder cannot be looked at'), S.shut) : well(t('原片在', 'Originals'), S.source)) + actions(btn('primary', y[3], act('start'), 'play'), here), side);
    }
    return stage(kicker(t('停在这里也没关系，转好的都能用。', 'It is fine to stop here. Everything converted so far can be used.')) + h1(t('已暂停', 'Paused')) + reached('', text) + actions(btn('primary', go, act('start'), 'play'), here, kbd(W.pause)), side);
  }
  function placeText() {
    var dst = S.dests[S.dests.length - 1];
    return dst ? path(dst) : '<p class="rn-body">' + t('每张原片旁边，名字后面加“' + esc(S.plan.suffix) + '”', 'Next to each original, with “' + esc(S.plan.suffix) + '” in the name') + '</p>';
  }
  function resumeView() {
    var T = S.tally, left = toGo(), lost = T.vanished, trash = S.plan.trash && !S.ended && !lost && (left || T.to_move || T.not_in_photos);
    return stage(kicker(t('上次关掉的时候，这一批还没做完。', 'The last batch was not finished.')) + h1(left ? t('接着上次转', 'Go On From Last Time') : t('接着上次来', 'Go On From Last Time')) + reached('', (left ? t('还剩 ' + photos(left) + '。转过的会认出来，不重复转。', photos(left) + ' left. Nothing is done twice. ') : '') + leftOut() + t('', ' ') + originals()) +
      '<div class="zy-dest"><span class="rn-label">' + t('新文件放在', 'New files go to') + '</span><div class="rn-well">' + placeText() + '</div>' + (S.plan.place === 'library' ? '<p class="rn-caption">' + t('给 iPhone 的转完以后放进“照片”，再从这里清掉。', 'Those for iPhone go into Photos afterwards and are then cleared from here.') + '</p>' : '') + '</div>' +
      (lost ? lostBanner() : '') + tornBanner() +
      (trash && !left && !T.not_in_photos && T.to_move === T.cut ? banner('secondary', t('接着来不会再移原片', 'No more originals move'), cutNote()) : trash ? banner('warning', t('这一批选了移走原片', 'This batch moves originals'), t('接着来，全部转完、核对过以后，能移的原片会' + W.toTrash + '。不想移，点“不转了，换一批”，没移的就都留着。', 'If you go on, originals that can be moved go to the ' + W.trash + ' once everything is converted and checked. To keep them, choose others instead; what has not moved stays.') + cutNote()) : '') +
      actions(lost && !left && !T.not_in_photos ? btn('primary', t('看是哪几张', 'See Which'), act('stays:' + doubts()[0])) + btn('outline', t('到此为止', 'Stop Here'), act('here')) : btn('primary', left ? t('接着转', 'Go On') : t('接着来', 'Go On'), act('start'), 'play'), btn('', t('不转了，换一批', 'Choose Others'), act('reset'))), h2(t('上次到这里', 'Last time')) + soFar(T));
  }
  function importButton(primary) {
    var m = S.import, T = S.tally, left = T.done_iphone - T.imported;
    if (!MAC || !T.done_iphone) { return ''; }
    if (S.plan.place === 'library') { return T.not_in_photos ? btn(primary ? 'primary' : 'outline', t('再放一次', 'Try Photos Again'), act('import')) + btn('outline', t('留在文件夹里', 'Leave Them in the Folder'), act('keep')) : ''; }
    if (m.running) { return btn(primary ? 'primary' : 'outline', live('imp', t('正在导入 ', 'Importing ') + num(m.done) + ' / ' + num(m.total)), 'disabled'); }
    if (left <= T.unsure) { return btn('outline', T.unsure ? t('能导的都导入了', 'Everything else is in Photos') : t('都导入“照片”了', 'All in Photos'), 'disabled', 'ok'); }
    return btn(primary ? 'primary' : 'outline', T.imported ? t('接着导入“照片”', 'Import the Rest to Photos') : t('导入“照片”', 'Import to Photos'), act('import'));
  }
  function bookText() {
    return t('不是新文件坏了。不知道哪些已经放过，再放可能会重复，所以先停下。可能是没有读取权限，也可能是有个同名的文件夹占了位置。把它改到能读，或者移到别处，就能接着放；移走的话，以前放过的可能会再放一遍。它是隐藏的，在访达里按 ⌘⇧. 才看得到。', 'The new files are not the problem. It is not known what was added before, and adding it again could store it twice, so this stopped. Perhaps there is no permission to read the file, or a folder with the same name is in its place. Make it readable, or move it somewhere else, and then go on. If you move it away, what was added before may be added again. It is hidden: press ⌘⇧. in Finder to see it. ');
  }
  /* 导入以后要说的话：和账本上记的一致 */
  function importNote() {
    var m = S.import, T = S.tally, drag = t('在访达里显示，把照片和 MOV 两个文件一起选中，拖进“照片”。', 'Show the files in Finder, select photo and MOV together, and drag them into Photos.');
    if (!MAC || m.running) { return waitNote(); }
    var out = '';
    if (m.error === 'denied') { out += banner('warning', t('系统没让照样往“照片”里放', 'Photos did not let Still Moves in'), t('在“系统设置 → 隐私与安全性 → 照片”里打开照样，再点一次。也可以', 'Allow it in System Settings → Privacy & Security → Photos and try again. Or: ') + drag, 'alert'); }
    else if (m.error === 'notes') { out += banner('danger', t('记不了账，先停下了', 'Cannot keep notes, so it stopped'), t('导过哪几张要先记下来，免得存两遍。这台电脑的盘可能满了，腾出一点地方再点一次。', 'What was imported has to be noted first, so that nothing is stored twice. This computer’s disk may be full. Free some space and try again.'), 'alert'); }
    else if (m.error === 'unread') { out += banner('danger', t('新文件现在看不了，先停下了', 'The new files cannot be read now, so it stopped'), t('可能是盘或网络断开了，也可能没有权限。不是说新文件坏了。等能打开了，再点一次，导过的不会再导一遍。', 'The disk or the network may be disconnected, or access denied. That does not mean that the files are damaged. Once they can be opened again, try again; what is in Photos already is not added twice.'), 'alert'); }
    else if (m.error === 'book') { out += banner('danger', t('记着哪些已放进“照片”的文件读不了，先停下了', 'The file that notes what is in Photos cannot be read, so it stopped'), bookText() + t('弄好了再点一次。也可以就留在文件夹里，自己来：', 'Then try again. Or leave the new files in the folder and do it yourself: ') + drag + (S.shut ? path(S.shut) : ''), 'alert'); }
    else if (m.refused) { out += banner('danger', t('“照片”没收下 ' + photos(m.refused), 'Photos did not take ' + photos(m.refused)), t('收下的都记着，不会再导一遍。可以再点一次，只导没收下的。也可以', 'What it took is noted and not added again. Try again for the others. Or: ') + drag + ' <span class="rn-caption">' + esc(m.error || '') + '</span>', 'alert'); }
    if (m.spoiled) { out += banner('danger', t('有 ' + photos(m.spoiled) + '的新文件坏了，没导入', photos(m.spoiled) + ' not imported: ' + plural(m.spoiled, 'the new file is damaged', 'the new files are damaged')), t('转好以后内容又变了，可能是盘有问题。' + (m.spoiled === 1 ? '它' : '它们') + '的原片没有移走。把原来的文件夹再拖进来转一次，会另存一份好的。', 'The content changed after ' + plural(m.spoiled, 'it was', 'they were') + ' made; the disk may be failing. ' + plural(m.spoiled, 'The original was', 'The originals were') + ' not moved. Drop the original folder again and ' + plural(m.spoiled, 'a good one', 'good ones') + ' will be made.'), 'alert'); }
    if (T.unsure) { out += banner('warning', t('有 ' + photos(T.unsure) + '说不准进没进“照片”', photos(T.unsure) + ' may or may not be in Photos'), t('导到一半程序断了。为了不存两遍，没有再导：', 'The program ended in the middle. To avoid storing it twice, it was not added again: ') + '<span class="rn-numeric">' + named(T.unsure_name || '') + '</span>' + t('。到“照片”里看一眼，没有就自己拖进去。', '. Have a look in Photos, and drag it in if it is missing.')); }
    return out;
  }
  function nextRows() {
    var T = S.tally;
    return [
      T.done_iphone > T.not_in_photos && { icon: 'phone', tone: 'accent', title: t('给 iPhone 的 ' + photos(T.done_iphone - T.not_in_photos), photos(T.done_iphone - T.not_in_photos) + ' for iPhone'), meta: S.plan.place === 'library' ? t('在“照片”图库里。开着 iCloud 照片，就会自己同步到 iPhone。', 'In Photos. With iCloud Photos on, ' + plural(T.done_iphone - T.not_in_photos, 'it reaches the iPhone by itself.', 'they reach the iPhone by themselves.')) : MAC ? t('一键导入“照片”，导过的会记着，不会存两遍。自己拖也行：照片和 MOV 两个文件要一起拖进去。', 'Import to Photos with one click; what is in is noted and not stored twice. Or drag the new files in yourself: photo and MOV together.') : t('用 Mac 导入：把照片和 MOV 两个文件一起拖进“照片”。', 'Import on a Mac: drag photo and MOV into Photos together.') },
      T.done_samsung && { icon: 'phone', tone: 'accent', title: t('给三星手机的 ' + photos(T.done_samsung), photos(T.done_samsung) + ' for Samsung'), meta: t('用数据线或网盘这类不压缩的办法发过去。', plural(T.done_samsung, 'Send it by cable or a cloud drive, so that nothing compresses it.', 'Send them by cable or a cloud drive, so that nothing compresses them.')) },
      lossRow(true),
      T.minor && { icon: 'info', title: t(photos(T.minor) + '只少了手机的小记录', photos(T.minor) + plural(T.minor, ' lacks', ' lack') + ' only small notes'), meta: t('手机或相机自己用的记录，不影响画面、声音和拍摄时间。', 'Notes for the phone or camera itself. Picture, sound and date are all there.'), act: 'losses:minor' }
    ].concat(hintRows(true));
  }
  function whereDone() {
    var T = S.tally, p = S.plan, dir = S.dests.length ? '“' + named(last(S.dests[S.dests.length - 1])) + '”' : '';
    /* 真的文件叫什么就说什么：以前转过、现在认出来的，结尾可能是另一种语言的 */
    var ends = (T.endings || []).length ? T.endings : [p.suffix], quoted = ends.map(function (e) { return '“' + esc(e) + '”'; }).join(t('或', ' or '));
    var beside = t('新文件在每张原片旁边，名字后面有' + quoted + '。', 'Each new file is next to its original, with ' + quoted + ' in the name.');
    if (p.place === 'library') {
      var album = p.album ? t('的“' + esc(p.album) + '”相簿', ', album “' + esc(p.album) + '”') : '', inside = T.done_iphone - T.not_in_photos;
      return (inside ? t('给 iPhone 的在“照片”图库' + album + '。', 'Those for iPhone are in Photos' + album + '. ') : '') + (T.done_samsung && dir ? t('给三星的在' + dir + '。', 'Those for Samsung are in ' + dir + '. ') : '') + (T.not_in_photos && dir ? t('没放进图库的在' + dir + '。', 'What Photos did not take is in ' + dir + '.') : '');
    }
    if (dir && T.beside) { return t('新文件有 ' + photos(T.beside) + '在原片旁边，后面的在' + dir + '。', num(T.beside) + plural(T.beside, ' of the new files is next to its original', ' of the new files are next to their originals') + ', the later ones in ' + dir + '.'); }
    return dir ? t('新文件在' + dir + '。', 'New files are in ' + dir + '.') : beside;
  }
  function originalRows() {
    var T = S.tally, n = kept(), still = T.failed - (T.failed_by.missing || 0);
    if (!S.plan.trash) { return [{ icon: 'shield', tone: 'accent', title: absent() ? t('照样没动过原片', 'Still Moves has not touched the originals') : t('原片都在原处', 'All originals are where they were'), meta: absent() ? t(photos(absent()) + '轮到的时候就已经不在原处了。', num(absent()) + ' had gone before ' + plural(absent(), 'its', 'their') + ' turn.') : t('没删、没移动、没覆盖。', 'Nothing deleted, moved or replaced.') }]; }
    var by = Object.keys(T.stay_by).filter(function (k) { return !/^(vanished|altered|unseen|gone)$/.test(k); }).map(function (k) { return each(stay(k)[0], T.stay_by[k]); }).concat(still ? [each(stay('failed')[0], still)] : []);
    return [
      { icon: 'trash', tone: T.moved ? 'success' : '', title: t('移到' + W.trash, 'Moved to the ' + W.trash), meta: T.moved ? t('新文件都核对过。在' + W.trash + '里能放回原处，被清空或自动清理以后就找不回了。', 'Every new file was checked. Originals can be put back until the ' + W.trash + ' is emptied, by you or by the system.') : T.vanished || T.stay_by.split || T.stay_by.swapped ? t('没有一张能确认移好了。', 'None that has certainly moved completely.') : t('一张都没移。', 'None.'), count: num(T.moved), unit: t('张', ''), act: T.moved ? 'trash' : '' },
      ].concat(doubts().map(function (k) {
        var n = T.stay_by[k], why = { vanished: t('不在原处，也没法确认在' + W.trash + '里。', plural(n, 'Not where it was', 'Not where they were') + ', and not confirmed to be in the ' + W.trash + '.'), altered: t('原处的文件已经不是原来那个：可能被改过，也可能被换了。', 'The file in place is not the original any more: it was edited, or replaced.'), unseen: t('移到一半断了，后来又看不了它在的地方。', 'The move was interrupted, and then the place could not be looked at.') }[k];
        return { icon: 'bad', tone: 'danger', title: stay(k)[0], meta: why + t('新文件都在。', ' The new files are all there.'), count: num(n), unit: t('张', ''), act: 'stays:' + k };
      }), [
      n && { icon: 'shield', tone: T.stay_by.split ? 'warning' : 'accent', title: t('留下', 'Kept'), meta: join(by) + t('。', '.') + (T.stay_by.unclear ? t('移到一半断过的 ' + photos(T.stay_by.unclear), ' ' + num(T.stay_by.unclear) + ' interrupted') + t('：', ': ') + unclearNote() : ''), count: num(n), unit: t('张', ''), act: 'stays' },
      absent() && { icon: 'warn', tone: 'warning', title: t('早就不在原处', 'Gone before ' + plural(absent(), 'its', 'their') + ' turn'), meta: t('轮到' + (absent() === 1 ? '它' : '它们') + '的时候，照片或 MOV 已经不在那里了。不是照样移的。', 'The photo or its MOV was not there any more. Still Moves did not move it.'), count: num(absent()), unit: t('张', ''), act: 'stays' },
      { icon: 'skip', title: t('没碰', 'Not touched'), meta: t('跳过的、不用转的、有问题的，都在原处。', 'Everything skipped, not needing conversion or with a problem is where it was.') }
    ]);
  }
  function finishedView() {
    var T = S.tally, dst = S.dests, used = span(S.ran_ms), open = T.left, trash = S.plan.trash, halted = T.stay_by.stopped || 0, skipped = skippedAll(), bad = trouble();
    var imp = importNote(), split = T.stay_by.split || 0;
    /* 有一张下落不明，这一批就不再移 */
    if (T.vanished) { halted = 0; }
    var rest = open || halted ? btn('outline', open ? t('接着转剩下的 ' + photos(open) + (trash && !T.vanished ? '，再移原片' : ''), plural(open, 'Convert the Last One', 'Convert the Other ' + num(open)) + (trash && !T.vanished ? ', Then Move Originals' : '')) : t('接着移原片 ' + photos(halted), plural(halted, 'Move the Last Original', 'Move the Other ' + many(halted, 'Original'))), act('rest'), 'play') : '';
    var has = dst.length || S.plan.place === 'beside';
    var again = btn('', t('再转一批', 'Convert More'), act('reset')), show = function (p) { return has ? btn(p ? 'primary' : 'outline', W.reveal, act('new')) : ''; };
    var lede = '<p class="f2-lede">' + (trash ? t('原片' + W.toTrash + ' <strong>' + photos(T.moved) + '</strong>，留下 <strong>' + photos(kept()) + '</strong>' + doubts().map(function (k) { return '，' + doubt(k, true); }).join('') + (absent() ? '，早就不在原处 <strong>' + photos(absent()) + '</strong>' : '') + '。', '<strong>' + num(T.moved) + '</strong> ' + plural(T.moved, 'original', 'originals') + ' moved to the ' + W.trash + ', <strong>' + num(kept()) + '</strong> kept' + doubts().map(function (k) { return ', ' + doubt(k, true); }).join('') + (absent() ? ', <strong>' + num(absent()) + '</strong> gone before ' + plural(absent(), 'its', 'their') + ' turn' : '') + '. ') : absent() ? originals() + t('', ' ') : t('原片都在原处。', 'All originals are where they were. ')) + (skipped ? t('跳过 <strong>' + photos(skipped) + '</strong>，没动。', '<strong>' + num(skipped) + '</strong> skipped and untouched.') : '') + '</p>';
    var skipMeta = [T.skipped && (S.plan.which === 'iphone' ? t('已经是 iPhone 的 ' + pairs(T.skipped), num(T.skipped) + ' already for iPhone') : t('已经是三星的 ' + photos(T.skipped), num(T.skipped) + ' already for Samsung')), coming() && t('还不能转的 ' + photos(coming()), num(coming()) + ' not supported yet')];
    var bill = halfNote() + h2(t('原片', 'Originals')) + list(originalRows()) + h2(t('这一批的账', 'The bill')) + list([
      { icon: 'ok', tone: 'success', title: t('转好', 'Converted'), count: num(T.done), unit: t('张', '') },
      T.failed && { icon: 'bad', tone: 'danger', title: t('没转成', 'Not converted'), meta: kindsText(T.failed_by) + t('。', '.'), count: num(T.failed), unit: t('张', ''), act: 'problems' },
      skipped && { icon: 'skip', title: t('跳过', 'Skipped'), meta: join(skipMeta) + t('。', '.'), count: num(skipped), unit: t('张', ''), act: 'skips' },
      knownRow(), spoiledRow(), twinRow(),
      open && { icon: 'clock', title: t('还没转', 'Not tried yet'), meta: t('停下的时候还没轮到，照旧留着。', 'It was not their turn. They are still waiting.'), count: num(open), unit: t('张', '') },
      bad && { icon: 'warn', tone: 'warning', title: t('查的时候就有问题，没去转', 'Left out from the start'), meta: beforeText() + t('。', '.'), count: num(bad), unit: t('个', ''), act: 'problems' },
      plainRow()
    ]);
    if (!T.done) {
      var one = Object.keys(T.failed_by).length === 1;
      return stage(kicker(one ? t(photos(T.failed) + (T.failed === 1 ? '，卡在这里。' : '，都卡在同一个地方。'), photos(T.failed) + plural(T.failed, ', for this reason.', ', all for the same reason.')) : t('用了 ' + used + '。', 'Took ' + used + '.')) + h1(T.failed ? t(T.failed === 1 && !open ? '这 1 张没转成' : '一张都没转成', T.failed === 1 && !open ? 'Not converted' : 'None were converted') : t('一张都还没转', 'None converted yet')) + (T.failed ? banner('danger', kindsText(T.failed_by), (S.halves.length || S.parts.length ? t('原片没动。', 'The originals are untouched. ') : t('原片没动，也没有留下半截的新文件。', 'The originals are untouched and no half-written files are left. ')) + (one ? problem(Object.keys(T.failed_by)[0])[2] : ''), 'alert') : '') + actions(movable() ? btn('primary', t('换个地方再试', 'Try Another Place…'), act('dest')) : '', T.failed ? btn(movable() ? 'outline' : 'primary', t('看问题清单', 'See the Problems'), act('problems')) : '', rest, btn('', t('换一批', 'Choose Others'), act('reset'))), bill);
    }
    var first = nextRows().filter(Boolean); first = first.length ? h2(t('接下来', 'What next')) + list(first) : '';
    /* 都转好了，但查的时候就挑出来的那些不能只写在下面的账里 */
    var out = bad ? banner('warning', t('还有 ' + num(bad) + ' 个没去转', num(bad) + ' more ' + plural(bad, 'was', 'were') + ' left out'), t('查的时候就有问题：', 'Something was wrong with ' + plural(bad, 'it', 'them') + ' from the start: ') + beforeText() + t(bad === 1 ? '。它还在原处。' : '。这些都还在原处。', plural(bad, '. It is where it was.', '. They are all where they were.'))) : '';
    var torn = tornBanner();
    var lost = T.vanished ? lostBanner() : '';
    var no = S.plan.place === 'library' && T.not_in_photos;
    if (!T.failed && !open && !no && !split && !halted && !lost) {
      return stage('<div class="rn-satin rn-has-hem"><div class="zy-satin-text"><h1 class="rn-display-compact" tabindex="-1">' + allDone() + '</h1><p class="rn-body">' + t('用了 ' + used + '。', 'Took ' + used + '. ') + whereDone() + '</p>' + (dst.length ? '<div class="zy-paths">' + dst.map(path).join('') + '</div>' : '') + '</div><span class="rn-hem" aria-hidden="true"></span></div>' + lede + out + imp + actions(importButton(true), show(!importButton(true)), bad ? btn('outline', t('看问题清单', 'See the Problems'), act('problems')) : '', again), bill + first);
    }
    var some = T.failed ? banner('warning', T.failed_by.missing ? t('没转成的 ' + photos(T.failed) + '，照样没动' + (T.failed === 1 ? '它' : '它们') + '的原片', 'Still Moves has not touched the ' + plural(T.failed, 'original of the one', 'originals of the ' + num(T.failed)) + ' not converted') : t('没转成的 ' + photos(T.failed) + '，原片' + (T.failed === 1 ? '' : '都') + '留着', plural(T.failed, 'The original of the one not converted is kept', 'Originals of the ' + num(T.failed) + ' not converted are all kept')), kindsText(T.failed_by) + t('。处理好以后可以只重试' + (T.failed === 1 ? '它。' : '这些。'), '. Once solved, you can try just ' + plural(T.failed, 'this one', 'these') + ' again.')) : '';
    var title = T.failed ? t('转好 ' + photos(T.done) + '，' + photos(T.failed) + '没转成', photos(T.done) + ' converted, ' + num(T.failed) + ' not') : no ? t('转好 ' + photos(T.done) + '，' + photos(no) + '没进“照片”', photos(T.done) + ' converted, ' + num(no) + ' not in Photos') : open || halted ? t('转好 ' + photos(T.done) + '，停在这里', photos(T.done) + ' converted, stopped here') : allDone();
    return stage(kicker(t('用了 ' + used + '。', 'Took ' + used + '. ') + whereDone()) + h1(title) + lede + lost + torn + some + imp +
      actions(T.failed ? btn('primary', t('看没转成的 ' + photos(T.failed), plural(T.failed, 'See Which One', 'See the ' + photos(T.failed))), act('problems')) : '', rest, importButton(!T.failed && !!no), show(false), again), bill + first);
  }

  /* ---------- 几张清单：问题、丢了什么、跳过的、留下的原片 ---------- */
  function mini(a, label, icon) { return '<button type="button" class="zy-mini" data-act="' + a + '" aria-label="' + label + '" title="' + label + '">' + ic(icon) + '</button>'; }
  /* 清单里的路径各占一行，不和前后的话连在一起 */
  function lines(a) { return a.map(function (p) { return '<span class="rn-caption zy-path zy-line">' + named(p) + '</span>'; }).join(''); }
  function item(r) {
    var kind, todo, x, at = [r.name, r.movie || '', r.folder].map(named);
    if (view === 'problems') {
      x = problem(r.code); kind = tag(x[1], x[0]);
      var more = r.code === 'half' ? (r.detail === 'no movie' ? t('缺 MOV。', 'The MOV is missing. ') : t('缺照片。', 'The photo is missing. ')) : '';
      todo = more + x[2] + (/^(unsupported|other)$/.test(r.code) && r.detail ? ' <span class="rn-caption">' + esc(r.detail) + '</span>' : '');
    } else if (view === 'skips') {
      x = skip(r.why); kind = (r.why === 'coming' ? tag('', maker(r.maker)) : '') + tag('', x[0]); todo = x[1];
    } else if (view === 'stays') {
      x = r.cut && !S.ended && S.stage !== 'working' ? [t('移到一半被打断了', 'Interrupted while moving'), 'warning', t('接着来的时候先看一看：还在原处的就留下，不再移。', 'When you go on, it is looked at first: what is still in its place stays there.')] : stay(r.why, r.pair === false); kind = tag(x[1], x[0]); todo = x[2] + (r.detail ? lines(r.detail.split('\n')) : '') + (r.went && r.went.length ? ' ' + t('已经移到' + W.trash + '的是下面这个，趁还没清空可以放回原处：', 'This one has moved to the ' + W.trash + ' and can be put back until that is emptied:') + lines(r.went) : '') + (r.made && r.made.length ? ' ' + t('它的新文件：', 'Its new files:') + lines(r.made) : '');
    } else if (view === 'hints') {
      kind = r.notes.map(function (n) { return tag('', hint(n.code)[0]); }).join('');
      todo = r.notes.map(function (n) { return hint(n.code)[1] || '<span class="rn-caption">' + esc(n.detail || n.code) + '</span>'; }).join(' ');
    } else {
      var big = r.notes.filter(function (n) { return n.important || !r.keep || n.code === 'earlier_spoiled'; }), seen = {};
      var kinds = big.map(function (n) { return n.code; }).filter(function (c) { return seen[c] ? false : (seen[c] = true); });
      kind = kinds.map(function (c) { return tag(r.keep || c === 'earlier_spoiled' ? 'warning' : '', loss(c)[0]); }).join('');
      var old = function (n) { return n.code === 'earlier_spoiled'; }, rest = big.filter(function (n) { return !old(n) && n.detail; });
      todo = kinds.map(function (c) { return loss(c)[1] + (c === 'earlier_spoiled' ? lines(big.filter(old).map(function (n) { return n.detail; })) : ''); }).join(' ') + (rest.length ? ' <span class="rn-caption zy-line">' + esc(rest.map(function (n) { return n.detail; }).join(zh ? '、' : ', ')) + '</span>' : '');
    }
    if (/zy-gap/.test(at.join())) { todo += '<span class="rn-caption zy-line zy-gaps">' + t('名字里画了线的地方是空格，平时看不出来。', 'The underlined parts of the name are spaces, which are easy to miss.') + '</span>'; }
    return '<li data-row="' + r.i + '"><span class="rn-numeric zy-issue__name">' + at[0] + (r.movie ? ' + ' + at[1] : '') + '</span><span class="zy-issue__dir">' + at[2] + '</span><span class="zy-issue__kind">' + kind + '</span><span class="zy-issue__todo">' + todo + '</span><span class="zy-issue__acts">' + mini('copy:' + r.i, W.copy + t('路径', ' Path'), 'copy') + mini('reveal:' + r.i, W.reveal, 'reveal') + '</span></li>';
  }
  function chips() {
    var T = S.tally, n = {}, order = [];
    var put = function (k, v) { if (!n[k]) { n[k] = 0; order.push(k); } n[k] += v; };
    if (view === 'problems') { [T.failed_by, T.before_by].forEach(function (o) { Object.keys(o).forEach(function (k) { if (k !== 'coming') { put(k, o[k]); } }); }); }
    else if (view === 'skips') { if (T.skipped) { put(S.plan.which, T.skipped); } if (coming()) { put('coming', coming()); } }
    else if (view === 'stays') { Object.keys(T.stay_by).forEach(function (k) { put(k, T.stay_by[k]); }); if (T.failed) { put('failed', T.failed); } }
    else if (view === 'hints') { Object.keys(T.hint_by).forEach(function (k) { put(k, T.hint_by[k]); }); }
    else { if (T.keep) { put('keep', T.keep); } if (T.minor) { put('minor', T.minor); } if (T.spoiled) { put('earlier_spoiled', T.spoiled); } Object.keys(T.keep_by).forEach(function (k) { put(k, T.keep_by[k]); }); }
    var name = function (k) { return view === 'problems' ? problem(k)[0] : view === 'skips' ? skip(k)[0] : view === 'stays' ? stay(k)[0] : view === 'hints' ? hint(k)[0] : k === 'keep' ? t('建议留原片', 'Keep the original') : k === 'minor' ? t('只少了小记录', 'Only small notes') : loss(k)[0]; };
    return order.map(function (k) { return '<li><button type="button" class="rn-chip" data-act="chip:' + esc(k) + '" aria-pressed="' + (P.kinds.indexOf(k) >= 0) + '">' + ic('ok') + name(k) + ' ' + num(n[k]) + '</button></li>'; }).join('');
  }
  function listView() {
    var skips = view === 'skips', stays = view === 'stays', bad = view === 'problems', tips = view === 'hints', done = S.stage !== 'review', busy = /^(working|resume)$/.test(S.stage);
    var worn = !bad && P.kinds[0] === 'earlier_spoiled', title = skips ? t('跳过的 ' + photos(skippedAll()), photos(skippedAll()) + ' skipped') : stays ? (S.tally.vanished ? t('没移走的和说不准的', 'Not moved, or not certain') : t('留下的原片', 'Originals that stayed')) : tips ? t('提示', 'Good to know') : worn ? t('以前那份坏了的', 'Damaged earlier files') : bad ? t('问题清单', 'Problems') : S.tally.keep ? (done ? t(photos(S.tally.keep) + '丢了一点东西', photos(S.tally.keep) + ' lost something') : t(photos(S.tally.keep) + '会丢一点东西', photos(S.tally.keep) + ' will lose something')) : t('少了什么', 'What is missing');
    var head = skips ? [t('文件', 'File'), t('在哪个文件夹', 'Folder'), t('为什么跳过', 'Why skipped'), t('之后', 'Later')] : stays ? [t('原片', 'Original'), t('在哪个文件夹', 'Folder'), S.tally.vanished ? t('怎么回事', 'What happened') : t('为什么留下', 'Why it stayed'), t('说明', 'Explanation')] : bad ? [t('文件', 'File'), t('在哪个文件夹', 'Folder'), t('怎么回事', 'What happened'), t('怎么办', 'What to do')] : [t('原片', 'Original'), t('在哪个文件夹', 'Folder'), tips ? t('提示', 'Hint') : t('丢了什么', 'What is lost'), t('说明', 'Explanation')];
    var review = S.stage === 'review';
    return '<div class="zy-stage zy-stage--wide"><div class="zy-tools"><div class="zy-tools__head">' + btn('outline', review || busy ? t('回去', 'Back') : t('回到结果', 'Back to the Result'), act('back'), 'left') + '<h1 class="rn-title-compact" tabindex="-1">' + title + '</h1><span class="rn-caption" id="count" role="status"></span></div>' +
      '<div class="zy-tools__bulk">' + btn('outline', W.copy + t('这些路径', ' These Paths'), act('copyall'), 'copy') + (bad && movable() ? btn('outline', t('换个地方再试…', 'Try Another Place…'), act('dest'), 'folder') : '') + (bad && S.stage !== 'resume' ? review ? btn('primary', t('再查一遍', 'Look Again'), act('rescan'), 'retry') : btn('primary', '<span id="retry">' + t('只重试这些', 'Try These Again') + '</span>', act('retry') + ' id="retry-button"', 'retry') : '') + '</div>' +
      (bad && !review && S.plan.trash && !S.tally.vanished ? '<p class="rn-caption zy-tools__note" id="retry-note" hidden>' + (S.ended ? t('你点过“到此为止”：重试转好后，原片也留着。', 'You chose “Stop Here”: once these are converted, their originals stay too.') : t('这一批选了移走原片：重试转好、核对过以后，能移的原片也会' + W.toTrash + '。', 'This batch moves originals: once these are converted and checked, originals that can be moved go to the ' + W.trash + ' too.')) + (!S.ended && (S.tally.to_move || S.tally.not_in_photos) ? t('前面还没移的，能移的也会接着移。', ' So do those that were not moved yet, if they can be.') : '') + '</p>' : '') + '</div>' +
      (skips ? '<p class="rn-caption">' + t('这些都原样留在原处，没有动。', 'All of these stay exactly where they are.') + (coming() ? t('别的手机的动态照片现在还不能转，不是漏了。', ' Motion photos of other phones cannot be converted yet. They were not missed.') : '') + '</p>' : stays ? '<p class="rn-caption">' + t('选了移走，但这些没有移。拿不准的一律留下。', 'You chose to move originals, but not these. When in doubt, they stay.') + (S.tally.vanished ? t('写着' + doubts().map(function (k) { return '“' + stay(k)[0] + '”'; }).join('') + '的除外：说不准原来那个怎么样了。', ' Except those marked ' + doubts().map(function (k) { return '“' + stay(k)[0] + '”'; }).join(' or ') + ': it is not certain what became of them.') : '') + '</p>' : bad || worn ? '' : tips ? banner('secondary', t('这些不算丢了东西', 'These are not losses'), t('只是说一声。有没有丢东西、要不要留原片，看“丢了什么”那张清单。', 'They are for your information. Whether something is lost and the original should be kept is in the list of what is lost.')) : banner('warning', t('画面和那段视频都原样', 'Picture and clip are unchanged'), S.plan.trash ? t('新文件里放不下下面这几样东西。写着“建议留原片”的，原片一张都不移。', 'The new files have no place for the things below. Originals marked “Keep the original” are never moved.') + (S.ended ? t('你点过“到此为止”，别的没移的也都留着。', ' You chose “Stop Here”, so the others that have not moved stay too.') : S.tally.vanished ? t('有原片说不准怎么样了，别的也不再移。', ' It is not certain what became of an original, so no others move any more either.') : t('只少了小记录的，能移的会照你选的移走。', ' Those that lack only small notes move as you chose, if they can be moved.')) : t('新文件里放不下下面这几样东西。原片里都还在，写着“建议留原片”的，别删原片。', 'The new files have no place for the things below. They are all still in the originals, so keep those.'))) +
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
    call(which, { filter: filter(), from: from }).then(function (p) {
      var ul = $('#list'); if (me !== asked || view !== which || !p || !ul) { return; }
      if (!more) { $$('[data-row]', ul).forEach(function (n) { n.remove(); }); }
      ul.insertAdjacentHTML('beforeend', p.rows.map(item).join(''));
      P.page = p; P.more = from + p.rows.length;
      ul.hidden = !p.shown; $('#none').hidden = !!p.shown; $('#more').hidden = P.more >= p.shown;
      var n = function (x) { return zh ? num(x) + ' 个' : num(x); };
      if (which === 'problems') { p.all -= coming(); }
      $('#count').textContent = p.shown === p.all ? t('一共 ' + n(p.all), num(p.all) + ' in all') : t('显示 ' + n(p.shown) + '，一共 ' + n(p.all), num(p.shown) + ' of ' + num(p.all));
      if (which === 'problems') {
        var b = $('#retry-button'), r = p.retry, busy = /^(working|resume)$/.test(S.stage), rest = p.shown - r;
        if (b) { b.disabled = !r || busy; $('#retry').textContent = r ? t('只重试这 ' + n(r), r === 1 ? 'Try This One Again' : 'Try These ' + num(r) + ' Again') : t('只重试这些', 'Try These Again'); }
        var note = $('#retry-note'); if (note) { note.hidden = !r || busy; }
        $('#why').textContent = (S.tally.failed_by.missing ? t('照样没动过这些的原片。', 'Still Moves has not touched the originals of these. ') : t('这些的原片都还在，一个没动。', 'The originals of these are all still there, untouched. ')) + (busy ? t('转完以后可以重试。', 'You can try again when it is done.') : r ? (rest ? t('有 ' + n(rest) + '重试也转不了，不算在内。', num(rest) + ' cannot be helped by trying again and ' + plural(rest, 'is', 'are') + ' not counted.') : t('先照每一条写的办法处理，再重试。', 'Do what each one says, then try again.')) : p.shown ? t('这几个重试也转不了。', 'Trying again does not help with these.') : '');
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
    var usual = silent(d.usual.problem) ? t('正在看能不能放…', 'Looking whether that is possible…') : !d.usual.problem ? t('推荐。', 'Recommended. ') + named(d.usual.path) : t('那里不能新建文件夹，用不了。', 'No folder can be made there.');
    var fits = now && !bad && now.free != null && now.need > 0, ok = fits && now.free >= now.need;
    var body = '<div class="zy-group" role="radiogroup" aria-label="' + t('放在哪', 'Where to') + '">' +
      check('radio', 'where', !own, t('原文件夹旁边的新文件夹', 'A new folder next to the originals'), usual, 'data-act="usual"' + (d.usual.problem ? ' disabled' : '')) +
      check('radio', 'where', own, t('我自己选一个文件夹', 'A folder I choose'), t('比如移动硬盘。里面照样新建一个文件夹，不和别的混。', 'An external disk, for example. A new folder is made inside, so nothing gets mixed up.'), 'data-act="mine"') +
      '<div class="zy-pick"><div class="rn-well rn-numeric zy-path">' + (d.picked ? named(d.picked.problem ? d.picked.parent : d.picked.path) : t('还没选', 'Not chosen yet')) + '</div>' + btn('outline', t('选文件夹…', 'Choose…'), act('choose')) + '</div>' +
      (own && bad ? '<p class="rn-field__error zy-pick" role="' + (silent(bad) ? 'status' : 'alert') + '">' + ic(silent(bad) ? 'clock' : 'bad') + '<span>' + placeNo(now) + (silent(bad) ? '' : t('什么都没动。也可以换一个文件夹。', ' Nothing was changed. You can also choose another folder.')) + '</span></p>' : '') + '</div>' +
      (fits ? '<p class="zy-note" role="status">' + ic(ok ? 'ok' : 'warn', ok ? 'zy-row-icon--success' : 'zy-row-icon--warning') + '<span>' + t('大约要 ' + bytes(now.need) + '，选中的这块盘还剩 ' + bytes(now.free) + (ok ? '，放得下。' : '，可能不够。满了会自己停下，转好的都在。'), 'Needs about ' + bytes(now.need) + '; free on that disk: ' + bytes(now.free) + (ok ? '.' : '. That may not be enough. It stops when the disk is full and keeps what is done.')) + '</span></p>' : '') +
      '<p class="zy-note">' + ic('info') + '<span>' + t('子文件夹照原样排。这个地方以前转过的按内容认出来，不重复转。', 'Subfolders are kept. What was converted to this place before is recognised by its content.') + '</span></p>';
    var ready = now && !bad && !d.busy, goes = S.stage === 'stopped' || S.stage === 'finished';
    var yes = btn('primary', goes ? t('放这里，接着转', 'Put Them Here and Go On') : t('就放这里', 'Put Them Here'), act('place') + (ready ? '' : ' disabled')), no = btn('', t('取消', 'Cancel'), act('close'));
    return dialog(t('新文件放在哪', 'Where should new files go?'), '', body, MAC ? no + yes : yes + no);
  }
  function settingsDialog() {
    var s = S.settings;
    return dialog(t('设置', 'Settings'), t('改了立刻生效，不用保存。', 'Changes apply at once.'),
      '<div class="zy-group"><span class="zy-group__name">' + t('转完以后', 'Afterwards') + '</span>' + toggle('notify', s.notify, t('叫我一声（系统通知）', 'Tell me (notification)')) + '</div>' +
      seg('theme', s.theme, [['auto', t('跟着系统', 'Same as system')], ['day', t('日', 'Day')], ['night', t('夜', 'Night')]], t('翻面', 'Look')) + seg('lang', s.lang, [['auto', t('跟着系统', 'Same as system')], ['zh', '中文'], ['en', 'English']], t('文字', 'Language')) +
      '<p class="zy-note">' + ic('info') + '<span>' + t('转成什么、存到哪里，查完照片在那一屏选，会记住。原片移不移，每一批都要自己选。', 'What to convert and where to save is chosen after looking, and remembered. Whether originals move is asked for every batch.') + '</span></p>' +
      '<p class="zy-note">' + ic('shield') + '<span>' + t('不联网，不上传，不收集数据。这里没有要关的开关。', 'Offline. Nothing is uploaded or collected, so there is nothing to switch off.') + '</span></p>', closeButton());
  }
  /* 几百份许可，一段一段放，没滚到的先不排版 */
  function pieces() { return licences.split(/\n-{40}\n/).map(function (x) { return '<div>' + esc(x) + '</div>'; }).join(''); }
  function aboutDialog() {
    var r = function (a, b) { return '<li><span>' + a + '</span><span>' + b + '</span></li>'; };
    return dialog(MARK + W.app, t('三星动态照片和 iPhone 实况照片互相转。原片默认留着，只有你选了才' + W.toTrash + '。', 'Samsung motion photos and iPhone Live Photos, both ways. Originals stay unless you choose to move them to the ' + W.trash + '.'),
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
  /* 回收站放不放得下：打开对数框的时候现查。没查到就照实说；每移一张以前都另外再查，这里只是先告诉一声 */
  var room = null;
  function spaceText() {
    return ({
      enough: t('按现在的空位，回收站放得下。每移一张以前还会再查，放不下的留在原处。', ' The Recycle Bin has room for them now. This is checked again before each one; what does not fit stays.'),
      tight: t('<strong>回收站剩的地方可能不够放这一批，放不下的留在原处。</strong>', ' <strong>The Recycle Bin may not have room for all of them. What does not fit stays.</strong>'),
      off: t('<strong>有原片所在的盘设成了直接删除，不进回收站。那些原片留在原处。</strong>', ' <strong>A disk with originals is set to delete at once instead of using the Recycle Bin. Those originals stay.</strong>')
    })[room] || t('每移一张以前都会查回收站放不放得下，放不下的留在原处。', ' Before each one, the room in the Recycle Bin is checked. What does not fit stays.');
  }
  function askSpace() {
    var me = S.round; room = null;
    if (!MAC) { call('space').then(function (r) { if (dlg === 'confirm' && S.round === me) { room = r; drawDialog(); } }); }
  }
  /* 开始前对一次数：只有选了移走原片才有 */
  function confirmDialog() {
    var T = S.tally, sure = certain() ? { icon: 'shield', tone: 'accent', title: t('一定留下 ' + photos(certain()), photos(certain()) + (certain() === 1 ? ' always stays' : ' always stay')), meta: certainWhy() + t('。', '. ') + (T.keep ? t('会丢的是录音、景深或编辑记录这些，只有原片里有。', 'What is lost is sound, depth, edits or the like, which only the original has. ') : '') + (T.shared ? t('移走共用的 MOV 会伤到别的照片。', 'Moving a shared MOV would harm the other photo.') : '') } : null;
    var bad = trouble(), out = bad ? { icon: 'warn', tone: 'warning', title: t((T.before_by.broken ? '没拷完或有别的问题的 ' : '有问题的 ') + num(bad) + ' 个，这次不转', num(bad) + (T.before_by.broken ? ' incomplete or with another problem, ' : ' with a problem, ') + 'not converted'), meta: beforeText() + t('。留在原处，不动。', plural(bad, '. It stays where it is.', '. They stay where they are.')) } : null;
    if (!T.movable) {
      return dialog(t('这批的原片都会留下', 'All originals of this batch will stay'), t('没有能移走的，所以这次只转，原片都留着。', 'None of them can be moved, so this only converts and keeps the originals.'), list([sure, out]).replace('rn-list', 'rn-list f2-sum'),
        MAC ? btn('', t('取消', 'Cancel'), act('close')) + btn('primary', t('开始转，原片留着', 'Convert, Keep Originals'), act('gokeep')) : btn('primary', t('开始转，原片留着', 'Convert, Keep Originals'), act('gokeep')) + btn('', t('取消', 'Cancel'), act('close'))).replace('rn-dialog__actions', 'rn-dialog__actions f2-dialog-actions');
    }
    var body = list([
      { icon: 'trash', tone: 'warning', title: t('最多移走 ' + photos(T.movable), 'At most ' + photos(T.movable) + ' moved'), meta: t('全部转完以后，新文件从头到尾再核对一遍，对得上才移它的原片。照片和 MOV 一起移。', 'After everything is converted, each new file is read back and checked. Only then does its original move, photo and MOV together.') + (MAC ? '' : spaceText()) },
      sure, out,
      { icon: 'shield', tone: 'accent', title: t('没转成的、以前转过的也留下', 'Any that fail or were converted before stay too'), meta: t((skippedAll() ? '跳过的 ' + photos(skippedAll()) + '、' : '') + '不用转的，本来就不动。', (skippedAll() ? 'The ' + num(skippedAll()) + ' skipped and everything that needs no converting stay untouched.' : 'What needs no converting is not touched.')) }
    ]).replace('rn-list', 'rn-list f2-sum') + '<p class="zy-note">' + ic('info') + '<span>' + t('移走的先在' + W.trash + '里，能放回原处。你清空了，或者系统自动清理了，就找不回了。', 'They can be put back until the ' + W.trash + ' is emptied, by you or by the system.') + (S.bins === 'some' ? t('没有' + W.trash + '的盘上，原片留下。', ' On a disk without one, originals stay.') : '') + '</span></p>';
    var go = btn('primary', t('开始转，转好后移走', 'Convert, Then Move'), act('go')), stays = btn('outline', t('这次留着原片，只转', 'Convert, Keep Originals'), act('gokeep')), no = btn('', t('取消', 'Cancel'), act('close'));
    return dialog(t('转好以后，原片' + W.toTrash, 'Originals go to the ' + W.trash + ' when done'), t('这是唯一会动原片的一步，开始前对一次数。', 'The only step that touches your originals.'), body, MAC ? no + stays + go : go + stays + no).replace('rn-dialog__actions', 'rn-dialog__actions f2-dialog-actions');
  }
  var DIALOGS = { confirm: confirmDialog, dest: destDialog, settings: settingsDialog, about: aboutDialog, keys: keyList }, opener = null, agreed = 0;
  function open(name) {
    if (!dlg) { opener = focusName(document.activeElement); }
    dlg = name; agreed = S.round; if (name === 'confirm') { askSpace(); } drawDialog(true);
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
    return ({ empty: '', leaving: t('正在收尾', 'Finishing up'), opening: t('正在打开上次那批', 'Opening the last batch'), scanning: t('正在查', 'Looking'), review: T.total ? t('找到 ' + photos(T.from_samsung + T.from_iphone), photos(T.from_samsung + T.from_iphone) + ' found') : t('没有要转的', 'Nothing to convert'), working: ({ import: t('正在放进“照片” ', 'Adding to Photos '), move: t('正在移原片 ', 'Moving originals ') }[S.live.phase] || t('正在转 ', 'Converting ')) + pct() + '%', resume: t('上次没做完', 'Not finished last time'),
      stopped: ({ paused: T.total - T.done - T.failed ? t('已暂停 ', 'Paused at ') + tallyPct() + '%' : t('已暂停', 'Paused') + (step().n ? t('，', ', ') + restText(step().n, step().move) : ''), disk_full: t('磁盘满了', 'Disk full'), photos_denied: t('没能放进“照片”', 'Not added to Photos') })[S.stop] || t('先停下了', 'Stopped'), finished: T.failed ? t(photos(T.failed) + '没转成', photos(T.failed) + ' not converted') : trouble() || T.left || T.not_in_photos ? t('转好 ' + photos(T.done), photos(T.done) + ' converted') : t(T.done === 1 ? '转好了' : '都转好了', 'All done') })[S.stage];
  }
  function html() {
    if (drag) { return dragView(); }
    if (view !== 'main') { return listView(); }
    return ({ empty: emptyView, opening: openingView, leaving: leavingView, scanning: scanningView, review: reviewView, working: workingView, stopped: stoppedView, resume: resumeView, finished: finishedView })[S.stage]();
  }
  var frame = '', place = '', known = '';
  /* 停着的时候，“留下的原片”那张清单也会变：用户把不见的放回来了。连标题带每一行都要跟着改 */
  function news() {
    if (view !== 'stays' || S.stage === 'working') { return ''; }
    P.kinds = P.kinds.filter(function (k) { return k === 'failed' ? S.tally.failed : S.tally.stay_by[k]; });
    return JSON.stringify(S.tally.stay_by);
  }
  function draw() {
    if (!S) { return; }
    if (view !== 'main') { var T = S.tally, any = view === 'problems' ? T.failed + trouble() : view === 'skips' ? skippedAll() : view === 'stays' ? stayRows() : view === 'hints' ? T.hinted : T.keep + T.minor + T.spoiled; if (!any || /^(empty|scanning|opening|leaving)$/.test(S.stage)) { view = 'main'; } }
    var now = news(), x = html(), bones = x.replace(/(<span data-live="[^"]*">)[^<]*/g, '$1'), here = [!!drag, view, S.stage, S.stop].join();
    if (here === place && bones === frame) {
      var fresh = document.createElement('template'); fresh.innerHTML = x;
      $$('[data-live]', fresh.content).forEach(function (n) { var old = $('[data-live="' + n.dataset.live + '"]', main); if (old && old.textContent !== n.textContent) { old.textContent = n.textContent; } });
    } else {
      var moved = here !== place, was = main.contains(document.activeElement) ? focusName(document.activeElement) : '', top = main.scrollTop;
      if (!moved && view !== 'main' && now === known) { $('#chips').innerHTML = chips(); refocus(was, main); }
      else {
        main.innerHTML = x; main.scrollTop = moved ? 0 : top;
        if (view !== 'main') { $('#q').value = P.text; load(); }
        if (moved && !dlg) { if (!drag) { focusTitle(); $('#live').textContent = titleOf() || W.app; } } else if (!moved) { refocus(was, main); }
      }
      frame = bones; place = here; known = now;
    }
    loosen();
    var bar = $('[data-bar]', main); if (bar) { var p = S.stage === 'working' ? pct() : tallyPct(); bar.style.setProperty('--rn-value', p + '%'); bar.setAttribute('aria-valuenow', p); }
    drawBar();
  }
  /* 左边那栏比窗口高，就不钉住，跟着一起滚 */
  function loosen() { var st = $('.f2-review', main); if (st) { st.classList.toggle('f2-loose', $('.zy-hero', st).offsetHeight + 64 > main.clientHeight); } }
  addEventListener('resize', loosen);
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
    var T = S.tally, bad = T.failed + trouble() > 0, busy = /working|scanning|opening|leaving/.test(S.stage) || S.import.running;
    return ({ pick: !busy, files: !busy, start: S.stage === 'review' && T.total > 0, pause: /working|stopped|resume/.test(S.stage), reveal: S.stage !== 'review' && T.done > 0, copyall: view !== 'main', find: bad || view !== 'main', problems: bad })[c] !== false;
  }
  function command(c) {
    if (!S || !can(c)) { return; }
    if (dlg && !/^(flip|settings|about|keys|licences)$/.test(c)) { return; }
    if (c === 'pick') { run(MAC ? 'pick:both' : 'pick:folder'); } else if (c === 'files') { run('pick:files'); }
    else if (c === 'pause') { run(S.stage === 'working' ? 'pause' : 'start'); }
    else if (c === 'start') { run(S.dest && S.dest.problem === 'none' ? 'dest' : 'start'); }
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
  /* 现在还不能转的不算问题，它们在“跳过的”那张清单里 */
  function filter() {
    var kinds = P.kinds, T = S.tally;
    if (view === 'problems' && !kinds.length && coming()) { kinds = troubles().concat(Object.keys(T.failed_by)); }
    return { kinds: kinds, text: P.text };
  }
  function refilter() { $('#chips').innerHTML = chips(); load(); }
  function CHANGED() { return t('刚才选的变过了，没有开始。再看一眼，再点开始。', 'Something changed meanwhile, so nothing was started. Have another look, then start again.'); }
  /* 用户点的那一刻，这一批刚好变了：比如下落不明的那张放回来了。先让他看见，再点一次 */
  function SILENT() { return t('那个盘现在没有回应。看看网络、插头和电源，等一会儿再点。', 'That disk does not answer now. Check the network, the plug and the power, then try again in a while.'); }
  function AGAIN() { return t('这一批刚才变过了，没有开始。再看一眼，再点一次。', 'This batch has just changed, so nothing was started. Have another look, then click once more.'); }
  function choose(c) { return call('set_plan', { choice: c }); }
  /* 只按用户眼前这一版的选择开始：数和选择变过，就回来重新看一遍 */
  function goOn(moves, round) { call('start', { moves: !!moves, round: round || S.round }).catch(function (e) { if (e === 'confirm') { open('confirm'); return; } toast(e === 'changed' ? CHANGED() : e === 'place' ? t('那里写不进去，换个地方。', 'Nothing can be written there. Choose another place.') : e === 'away' ? t('放新文件的地方现在找不到，没有开始。', 'The place for new files cannot be found now, so nothing was started.') : e === 'crowded' ? t('别的文件夹一直没有回应，放新文件的地方还没能去看，没有开始。', 'Other folders do not answer, so the place for new files has not been looked at yet and nothing was started.') : e === 'waiting' ? t('放新文件的盘还没回应，没有开始。', 'The disk for new files has not answered yet, so nothing was started.') : e === 'photos' ? t('系统没让照样进“照片”，换个地方存，或者去系统设置里打开。', 'Photos does not let Still Moves in. Save somewhere else, or allow it in System Settings.') : t('开始不了：', 'Could not start: ') + esc(e), 'danger'); }); }
  /* 对话框马上打开，盘什么时候回应，就什么时候填上。连不上的过几秒再看一次 */
  function askDest() {
    var p = S.dest && S.dest.parent, wait = { problem: 'waiting' };
    dest = { usual: wait, picked: p ? { problem: 'waiting', parent: p } : null, mine: !!p, touched: !!p };
    open('dest');
    tryDest(dest, 'usual', null); if (p) { tryDest(dest, 'picked', p); }
  }
  function tryDest(d, which, parent) {
    var here = function () { return dlg === 'dest' && dest === d && (which === 'usual' || d.picked && d.picked.parent === parent); };
    call('try_dest', { parent: parent }).then(function (r) {
      if (!here() || !r) { return; }
      var was = JSON.stringify([d.usual, d.picked, d.mine]);
      d[which] = r; if (which === 'usual' && !d.touched) { d.mine = !!r.problem && !silent(r.problem); }
      if (was !== JSON.stringify([d.usual, d.picked, d.mine])) { drawDialog(); }
      if (/^(waiting|crowded|away)$/.test(r.problem)) { setTimeout(function () { if (here()) { tryDest(d, which, parent); } }, 3000); }
    });
  }
  function run(name) {
    var a = name.split(':'), x = a[1];
    switch (a[0]) {
      case 'pick': call('pick', { kind: x }); break;
      case 'cancel': call('cancel_scan'); break;
      case 'reset': view = 'main'; call('reset'); break;
      case 'rescan': view = 'main'; call('rescan'); break;
      case 'start': if (S.stage === 'review' && S.plan.trash) { open('confirm'); } else { goOn(); } break;
      case 'go': close(); goOn(true, agreed); break;
      case 'gokeep': close(); choose({ trash: false }).then(function (n) { goOn(false, n); }); break;
      case 'plan': choose(x === 'trash' ? { trash: a[2] === 'move' } : x === 'which' ? { which: a[2] } : { place: a[2] }); break;
      case 'album': choose({ album: !S.plan.album }); break;
      case 'defaults': choose({ which: 'both', place: 'folder', album: true, trash: false }); break;
      case 'keep': call('keep_files', { round: S.round }); break;
      case 'trash': call('open_trash').then(function (ok) { if (!ok) { toast(t('没能打开' + W.trash, 'Could not open the ' + W.trash), 'danger'); } }); break;
      case 'pause': acting = true; call('pause'); draw(); break;
      case 'here': var tried = S.stop === 'unnoted'; call('stop_here').then(function (ok) { if (ok === false && tried) { toast(t('还是没能记下，再腾一点地方。', 'It still could not be noted. Free some more space.'), 'danger'); } }); break;
      case 'rest': call('rest', { round: S.round }).then(function (ok) { if (ok === false) { toast(AGAIN(), 'warning'); } }); break;
      case 'problems': show('problems', x ? [x] : []); break;
      case 'losses': show('losses', [x || 'keep']); break;
      case 'skips': show('skips', x ? [x] : []); break;
      case 'stays': show('stays', x ? [x] : []); break;
      case 'hints': show('hints', x ? [x] : []); break;
      case 'back': back(); break;
      case 'chip': var i = P.kinds.indexOf(x); if (i < 0) { P.kinds.push(x); } else { P.kinds.splice(i, 1); } refilter(); refocus(name, main); break;
      case 'clear': P.kinds = []; P.text = ''; $('#q').value = ''; refilter(); $('#q').focus(); break;
      case 'more': load(true); break;
      case 'copy': call('copy_path', { i: +x }).then(function (ok) { toast(ok ? t('路径已' + W.copy, 'Path copied') : t('没能' + W.copy, 'Could not copy'), ok ? '' : 'danger'); }); break;
      case 'copyall': call('copy_paths', { list: view, filter: filter() }).then(function (n) { toast(n ? t(num(n) + ' 条路径已' + W.copy + '，一行一条', plural(n, '1 path copied', num(n) + ' paths copied, one per line')) : t('没能' + W.copy, 'Could not copy'), n ? '' : 'danger'); }); break;
      case 'reveal': call('reveal', { i: +x }).then(function (r) { if (r !== 'yes') { toast(r === 'waiting' ? SILENT() : r === 'gone' ? t('那个地方已经不在了，可能是盘拔掉了', 'That place is gone. The disk may be unplugged.') : t('那个地方还在，只是' + W.finder + '没能打开它。可以' + W.copy + '路径，自己去看', 'That place is still there, but ' + W.finder + ' could not open it. You can copy the path and look for yourself.'), 'danger'); } }); break;
      case 'new': call('reveal_new').then(function (r) { if (r !== 'yes') { toast(r === 'waiting' ? SILENT() : r === 'gone' ? t('新文件夹不在了，可能是盘拔掉了', 'The new folder is gone. The disk may be unplugged.') : t('新文件夹还在，只是' + W.finder + '没能打开它。可以自己去那里看', 'The new folder is still there, but ' + W.finder + ' could not open it. You can go there yourself.'), 'danger'); } }); break;
      case 'import': call('import', { round: S.round }); break;
      case 'link': call('open_link', { name: x }).then(function (ok) { if (!ok) { toast(x === 'mail' ? t('没找到邮件程序，地址写在上面，可以自己拷贝', 'No mail program was found. The address above can be copied.') : t('没能打开浏览器', 'Could not open the browser'), 'danger'); } }); break;
      case 'retry': var f = filter(); view = 'main'; call('retry', { filter: f, round: S.round }).then(function (n) { if (n === null) { toast(AGAIN(), 'warning'); } if (n === 0) { show('problems', f.kinds); toast(t('重新看过了，还是老样子', 'Looked again, but nothing has changed'), 'warning'); } }); break;
      case 'dest': askDest(); break;
      case 'usual': dest.mine = false; dest.touched = true; drawDialog(); break;
      case 'mine': dest.mine = true; dest.touched = true; drawDialog(); if (!dest.picked) { run('choose'); } break;
      case 'choose': call('pick_dest', { near: dest.picked ? dest.picked.parent : null }).then(function (p) { if (p && dlg === 'dest') { dest.picked = p; dest.mine = dest.touched = true; if (/^(waiting|crowded|away)$/.test(p.problem)) { tryDest(dest, 'picked', p.parent); } } if (dlg === 'dest') { drawDialog(); } }); break;
      case 'place': var stopped = S.stage === 'stopped', over = S.stage === 'finished'; dest.busy = true; drawDialog(); call('set_dest', { parent: dest.mine ? dest.picked.parent : null }).then(function (ok) { dest.busy = false; if (!ok) { if (dlg === 'dest') { tryDest(dest, dest.mine ? 'picked' : 'usual', dest.mine ? dest.picked.parent : null); drawDialog(); } return; } close(); if (stopped) { goOn(false, ok); } if (over) { view = 'main'; call('retry', { filter: { kinds: MOVE, text: '' }, round: ok }).then(function (n) { if (n === null) { toast(AGAIN(), 'warning'); } }); } }); break;
      case 'close': close(); break;
      case 'seg': var c = {}; c[x] = a[2]; set(c); break;
      case 'flip': set({ theme: root.dataset.theme === 'night' ? 'day' : 'night' }); break;
    }
  }

  /* ---------- 接线 ---------- */
  document.addEventListener('click', function (e) {
    var b = e.target.closest('.zy-menubar__btn'); if (b) { if (b.getAttribute('aria-expanded') === 'true') { closeMenus(); } else { openMenu(b, e.detail === 0); } return; }
    b = e.target.closest('[data-cmd]'); if (b) { if (b.getAttribute('aria-disabled') !== 'true') { closeMenus(); command(b.dataset.cmd); } return; }
    closeMenus();
    b = e.target.closest('[data-act]'); if (b && b.getAttribute('aria-disabled') === 'true') { toast(b.title, 'warning'); return; } if (b && !b.disabled) { if (b.tagName !== 'INPUT') { run(b.dataset.act); } return; }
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
    if (el.getAttribute && el.getAttribute('role') === 'radio' && /^Arrow/.test(e.key)) { e.preventDefault(); var g = $$('[role="radio"]:not([aria-disabled="true"])', el.parentNode), n = g[(g.indexOf(el) + (/Right|Down/.test(e.key) ? 1 : g.length - 1)) % g.length]; n.focus(); run(n.dataset.act); return; }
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
    /* 两条路送来的，先发的可能后到 */
    if (S && s.round < S.round) { return; }
    var other = S && S.zh !== s.zh, set_ = !S || JSON.stringify(S.settings) !== JSON.stringify(s.settings), moved = S && S.stage !== s.stage;
    S = s; if (s.stage !== 'working') { acting = false; }
    if (s.zh !== zh || other) { zh = s.zh; root.lang = zh ? 'zh-CN' : 'en'; W = names(); place = ''; }
    if (moved && /^(dest|confirm)$/.test(dlg)) { dlg = null; drawDialog(); }
    if (dlg === 'confirm' && s.round !== agreed) { close(); toast(CHANGED(), 'warning'); }
    paint(theme(s.settings.theme)); draw();
    if (set_ && dlg === 'settings' || dlg === 'confirm') { drawDialog(); }
  }
  listen('state', function (e) { take(e.payload); });
  listen('drag', function (e) { drag = e.payload; if (dlg && drag) { return; } draw(); });
  listen('menu', function (e) { command(e.payload); });
  call('state').then(function (s) { take(s); return document.fonts.ready; }).then(function () { call('ready'); });
})();

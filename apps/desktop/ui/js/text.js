/* 两种文字和两个系统的叫法。t(中文, English) 就地写在用到的地方，两句总在一起，不会只改一句。 */
'use strict';
var zh = document.documentElement.lang !== 'en', MAC = document.documentElement.dataset.os !== 'win';
function t(a, b) { return zh ? a : b; }
function esc(s) { return String(s).replace(/[&<>"']/g, function (c) { return '&#' + c.charCodeAt(0) + ';'; }); }
/* 文件名和路径：开头、结尾和连着的空格平时看不出来，画条线标出来。文字本身一个字不改，选中拷贝还是原样 */
function named(s) {
  var out = '', at = 0; s = String(s);
  s.replace(/[^\S\n]+/g, function (gap, i) {
    if (gap.length > 1 || !i || /[\/\\\n]/.test(s[i - 1]) || /^(\.[^.\/\\\n]*)?([\/\\\n]|$)/.test(s.slice(i + gap.length))) {
      out += esc(s.slice(at, i)) + '<span class="zy-gap" title="' + t('空格', 'Space') + '">' + gap + '</span>'; at = i + gap.length;
    }
  });
  return out + esc(s.slice(at));
}
function num(n) { return Number(n || 0).toLocaleString('en-US'); }
/* 一张、一对、一个：英文分单复数 */
function photos(n) { return zh ? num(n) + ' 张' : num(n) + (n === 1 ? ' photo' : ' photos'); }
function pairs(n) { return zh ? num(n) + ' 对' : num(n) + (n === 1 ? ' pair' : ' pairs'); }
function files(n) { return zh ? num(n) + ' 个文件' : num(n) + (n === 1 ? ' file' : ' files'); }
/* 英文里跟着数变的那几个词：1 个的时候用前面的 */
function plural(n, a, b) { return n === 1 ? a : b; }
/* 一样东西有几张，几样连着写也读得清 */
function each(name, n) { return zh ? name + ' ' + photos(n) : name + ' (' + photos(n) + ')'; }
function many(n, one) { return num(n) + ' ' + one + (n === 1 ? '' : 's'); }
/* 磁盘的数和访达、资源管理器显示的一致：Mac 按 1000 进位，Windows 按 1024 */
function bytes(n) {
  var k = MAC ? 1000 : 1024, u = ['KB', 'MB', 'GB', 'TB'], i = 0; n = Math.max(n || 0, 0) / k;
  while (n >= k && i < 3) { n /= k; i++; }
  return (n >= 100 || i === 0 ? Math.ceil(n) : n.toFixed(1).replace(/\.0$/, '')) + ' ' + u[i];
}
function span(ms) {
  var s = Math.max(1, Math.round(ms / 1000)), m = Math.floor(s / 60), h = Math.floor(m / 60); s %= 60; m %= 60;
  if (h) { return zh ? h + ' 小时' + (m ? ' ' + m + ' 分钟' : '') : h + ' h' + (m ? ' ' + m + ' min' : ''); }
  if (m) { return zh ? m + ' 分' + (s ? ' ' + s + ' 秒' : '钟') : m + ' min' + (s ? ' ' + s + ' s' : ''); }
  return zh ? s + ' 秒' : s + ' s';
}
/* 估出来的时间不装得很准 */
function rough(ms) {
  var m = Math.ceil(ms / 60000);
  if (ms < 55000) { return t('还要不到 1 分钟', 'less than a minute left'); }
  if (m < 60) { return zh ? '大约还要 ' + m + ' 分钟' : 'about ' + m + ' min left'; }
  m = Math.round(m / 60 * 2) / 2;
  return zh ? '大约还要 ' + m + ' 小时' : 'about ' + m + ' h left';
}
function names() {
  return {
    app: t('照样', 'Still Moves'),
    finder: MAC ? t('访达', 'Finder') : t('文件资源管理器', 'File Explorer'),
    copy: MAC ? t('拷贝', 'Copy') : t('复制', 'Copy'),
    reveal: MAC ? t('在访达中显示', 'Show in Finder') : t('在文件资源管理器中显示', 'Show in File Explorer'),
    trash: MAC ? t('废纸篓', 'Trash') : t('回收站', 'Recycle Bin'), toTrash: MAC ? t('移到废纸篓', 'Move to Trash') : t('移到回收站', 'Move to Recycle Bin'),
    settings: MAC ? t('设置…', 'Settings…') : t('设置', 'Settings'),
    start: MAC ? '⌘↩' : 'Ctrl+Enter', open: MAC ? '⌘O' : 'Ctrl+O', pause: MAC ? '⌘.' : t('空格', 'Space')
  };
}
/* 为什么没转：叫什么、颜色、怎么办 */
function problem(code) {
  return ({
    half: [t('少了另一半', 'Other half missing'), 'warning', t('把另一半放回同一个文件夹，再重试。', 'Put the other half back into the same folder, then try again.')],
    no_clip: [t('视频不在里面了', 'No clip inside'), '', t('照片是好的，里面那段视频早就没了，转不成会动的。当普通照片用就行。', 'The photo is fine, but its clip was lost earlier. Use it as an ordinary photo.')],
    broken: [t('文件不完整', 'Incomplete file'), 'danger', t('可能没拷完。从手机或备份里再拷一份，再重试。', 'Probably not copied completely. Copy it again from the phone or a backup, then try again.')],
    denied: [t('没权限', 'No permission'), 'danger', MAC ? t('不让读。在“系统设置 → 隐私与安全性 → 文件和文件夹”里打开照样，或者在访达里给自己读的权限，再重试。', 'It may not be read. Allow Still Moves in System Settings → Privacy & Security → Files and Folders, or give yourself permission in Finder, then try again.') : t('不让读。给自己读取的权限，再重试。', 'It may not be read. Give yourself permission, then try again.')],
    changed: [t('原片变了', 'Original changed'), 'warning', t('查过以后，这个文件又改动过。这次没转，再重试就按新的转。', 'It was changed after it was looked at, so it was left out. Try again to convert the new version.')],
    missing: [t('原片不在了', 'Original is gone'), 'warning', t('查过以后被移走或改名了。放回原处，再重试。', 'It was moved or renamed. Put it back, then try again.')],
    cloud: [t('还在云端', 'Still in the cloud'), 'warning', t('这台电脑上只有个影子。先把它下载下来，再重试。', 'Only a placeholder is on this computer. Download it first, then try again.')],
    busy: [t('正被占用', 'In use'), 'warning', t('别的程序正开着它。关掉以后再重试。', 'Another program has it open. Close that, then try again.')],
    too_long: [t('路径太长', 'Path too long'), 'warning', t('新文件的路径超过系统能接受的长度。换个浅一点的地方放，再重试。', 'The path of the new file is longer than the system accepts. Choose a place with a shorter path, then try again.')],
    dest_refused: [t('新文件夹不收', 'Refused by the new folder'), 'danger', t('放新文件的地方不收这一个。换个地方放，再重试。', 'The place for the new files refused this one. Choose another place, then try again.')],
    bad_ending: [t('Windows 打不开这个名字', 'Windows cannot open this name'), 'warning', t('它自己，或者它所在的文件夹，名字结尾是点或空格，这台 Windows 打不开它。没转，也没动。在原来那台设备上把结尾的点或空格去掉，再重新拖进来。', 'Its own name, or that of a folder it is in, ends with a dot or a space, and this Windows cannot open it. It was neither converted nor touched. Remove the dot or space on the device it came from, then drop it in again.')],
    unsupported: [t('不支持', 'Not supported'), '', t('这种还转不了，先放着。', 'This kind cannot be converted yet.')],
    coming: [t('现在还不能转', 'Not supported yet'), '', t('别的手机的动态照片，现在还不能转。原片没动。', 'A motion photo of another phone. These cannot be converted yet. The original is untouched.')],
    library: [t('这是图库', 'Photo library'), '', t('图库里面的文件不直接动。先从“照片”里把原片导出到一个文件夹，再拖进来。', 'Files inside a library are left alone. Export the originals from Photos to a folder first, then drop that.')],
    other: [t('没转成', 'Not converted'), 'danger', t('可以再重试一次。', 'You can try again.')]
  })[code] || [t('没转成', 'Not converted'), 'danger', t('可以再重试一次。', 'You can try again.')];
}
/* 提示：什么都没丢，但结果可能和想的不一样。意思和安卓版一致。不认识的叫“其他”，说明用核心的原文 */
function hint(code) {
  return ({
    android_mark_unusual: [t('安卓相册可能认不出', 'Android may miss it'), t('这张照片自带的说明信息写法少见，安卓的相册可能把转好的当成普通照片。照片和视频都在。', 'The photo’s own description has an unusual form, so Android’s media library may list the result as an ordinary photo. The picture and the video are both there.')],
    no_capture_time: [t('没有拍摄时间', 'No capture time'), t('这张照片里没有拍摄时间。', 'The photo has no capture time.')],
    time_from_samsung_data: [t('时间取自三星记录', 'Time from Samsung'), t('拍摄时间取自三星自己的记录。', 'The capture time comes from Samsung’s own record.')],
    hdr_index_corrected: [t('改正了 HDR 尺寸', 'HDR size corrected'), t('HDR 索引里一个错的尺寸已经改正。', 'A wrong size in the HDR index was corrected.')]
  })[code] || [t('其他', 'Other'), ''];
}
/* 新文件里没有的东西：叫什么、说明 */
function loss(code) {
  return ({
    samsung_sound: [t('录音', 'Sound recording'), t('照片带的那段录音不在新文件里。', 'The recording that came with the photo is not in the new file.')],
    samsung_depth: [t('景深', 'Depth'), t('景深信息不在新文件里，画面不变。', 'The depth information is not in the new file. The picture is the same.')],
    samsung_edit: [t('编辑记录', 'Edit history'), t('编辑记录不在新文件里，以后不能还原成编辑前的样子。', 'The edit history is not in the new file, so edits cannot be undone later.')],
    samsung_other: [t('三星的其他数据', 'Other Samsung data'), t('三星手机另外存的数据，新文件里放不下。', 'Data only Samsung phones use. The new file has no place for it.')],
    samsung_note: [t('手机的小记录', 'Small phone notes'), t('手机自己用的小记录，不影响画面。', 'Small notes for the phone itself. The picture is the same.')],
    maker_note: [t('相机的内部记录', 'Camera notes'), t('相机自己的内部记录不在新文件里，画面不变。', 'The camera’s internal notes are not in the new file. The picture is the same.')],
    movie_track: [t('视频里的附加数据', 'Extra data in the clip'), t('视频里除了画面和声音以外的一段数据。画面和声音都在。', 'Data in the clip besides picture and sound. Picture and sound are both there.')],
    movie_location: [t('视频里的位置', 'Location in the clip'), t('视频里记的拍摄位置不在新文件里。照片自己记了位置的，不受影响。', 'The place recorded in the clip is not in the new file. A place recorded in the photo itself stays.')],
    movie_time: [t('视频里的时间', 'Time in the clip'), t('视频里记的拍摄时间不在新文件里。照片自己记了时间的，不受影响。', 'The time recorded in the clip is not in the new file. A time recorded in the photo itself stays.')],
    movie_device: [t('视频里的手机型号', 'Phone model in the clip'), t('视频里记的手机型号和系统版本不在新文件里。照片自己记了型号的，不受影响。', 'The phone and system version recorded in the clip are not in the new file. A model recorded in the photo itself stays.')],
    movie_lens: [t('视频里的镜头信息', 'Lens in the clip'), t('视频里记的镜头型号和焦距不在新文件里。', 'The lens and focal length recorded in the clip are not in the new file.')],
    movie_tag: [t('视频的标签', 'Clip tags'), t('视频里的一项标签不在新文件里。', 'A tag in the clip is not in the new file.')],
    movie_layout: [t('视频的内部排法', 'Clip layout'), t('只是文件内部的排法，画面和声音都在。', 'Only the inner order of the file. Picture and sound are both there.')],
    hdr_index: [t('HDR 的登记', 'HDR record'), t('原片里 HDR 那一层登记的大小对不上。画面照原样搬了。', 'The recorded size of the HDR layer did not match. The picture was copied as it is.')],
    earlier_spoiled: [t('以前那份坏了', 'Earlier file is damaged'), t('新文件夹里以前转好的这个文件，内容已经不对了，可能是拷贝中断或盘有问题。没动它，另存了一份好的。确认以后可以自己删掉：', 'This earlier result in the new folder no longer has the right content, perhaps from a broken copy or a failing disk. It was left alone and a good one was made next to it. You can delete it yourself:')],
    file_date: [t('文件日期', 'File date'), t('新文件的日期没能写成原片的日期，拍摄时间还在照片里。', 'The new file’s date could not be set. The time it was taken is still in the photo.')]
  })[code] || [t('其他附加数据', 'Other attached data'), t('新文件里没有这一项，原片里还在。', 'Not in the new file. It is still in the original.')];
}
/* 为什么跳过：叫什么、之后怎么办 */
function skip(code) {
  return ({
    iphone: [t('已经是 iPhone 的', 'Already for iPhone'), t('不用管。', 'Nothing to do.')],
    samsung: [t('已经是三星的', 'Already for Samsung'), t('不用管。', 'Nothing to do.')],
    coming: [t('现在还不能转', 'Not supported yet'), t('以后支持了，再拖进来转。', 'Drop it in again once it is supported.')]
  })[code] || [t('跳过', 'Skipped'), t('原样不动。', 'Left as it is.')];
}
/* 选了移走，这张原片为什么还留着：叫什么、颜色、说明。single：这一张只有一个文件，没有另外的 MOV */
function stay(code, single) {
  var bin = MAC ? t('废纸篓', 'Trash') : t('回收站', 'Recycle Bin'), place = single ? t('它还在原处。', 'It is where it was.') : t('照片和 MOV 都在原处。', 'Photo and MOV are both where they were.');
  return ({
    lost: [t('新文件少了东西', 'New file lost something'), '', t('录音、景深这些新文件里放不下，只有原片里有，所以留着。', 'Sound, depth or the like exist only in the original, so it stays.')],
    known: [t('以前转过', 'Converted before'), '', t('这次只是认出来，没有重新转，也就没有当场核对，原片先留着。', 'It was only recognised this time, not converted and checked, so the original stays.')],
    photos_before: [t('以前就进过“照片”', 'In Photos before'), '', t('是以前放进图库的，这次没有再放，说不准还在不在，原片先留着。', 'Photos got it earlier. Whether it is still there is not known, so the original stays.')],
    shared: [t('和别的照片共用', 'Shared with another photo'), '', t('同一个 MOV 不止一张照片在用，移走会伤到别的，所以留着。', 'More than one photo uses the same MOV, so nothing was moved.')],
    unsure: [t('说不准进没进图库', 'Photos may not have it'), 'warning', t('放到一半程序断了。到“照片”里看一眼再说。', 'The program ended in the middle. Have a look in Photos first.')],
    not_in_photos: [t('没进图库', 'Not in Photos'), 'warning', t('图库还没收下新文件，原片不移。', 'Photos has not taken the new file, so the original stays.')],
    waiting: [t('还没轮到', 'Not its turn yet'), '', t('接着来的时候再核对、再移。', 'It is checked and moved when you go on.')],
    stopped: [t('你停在了前面', 'You stopped before'), '', t('停下的时候还没轮到，照旧留着。', 'Its turn had not come when you stopped.')],
    failed: [t('没转成', 'Not converted'), 'danger', t('没有新文件，所以没有去移原片。', 'There is no new file, so the original was not moved.')],
    changed: [t('查过以后改动过', 'Changed since'), 'warning', t('大小或日期和查的时候不一样了，不敢移。', 'Size or date is not what it was when it was looked at.')],
    gone: [t('已经不在原处', 'No longer there'), 'warning', single ? t('轮到它的时候，它已经不在那里了。不是照样移的。', 'When its turn came, it was not there any more. Still Moves did not move it.') : t('轮到它的时候，照片或 MOV 已经不在那里了。没有去动剩下的。', 'When its turn came, the photo or its MOV was not there any more. Nothing was done to the rest.')],
    unread: [t('新文件核对不上', 'New file not confirmed'), 'danger', t('移以前又看了一遍，新文件和转好时不一样，或者已经找不到了，所以没移。1.1.1 和以前的版本，当时读不出来的也会写成这样。原片千万留着。', 'Before the move, the new file was not what it had been, or was not there any more. So this did not move. Up to version 1.1.1 this was also said when the file could not be read at that moment. Do keep the original.')],
    no_trash: [t('那块盘没有' + bin, 'No ' + bin + ' there'), '', t('网络盘和有些外接盘没有' + bin + '。照样不会直接删，所以留着。', 'Network disks and some outer disks have none. Still Moves never deletes instead, so it stays.')],
    refused: [t('系统没让移', 'The system refused'), 'warning', t('可能正被占用，或者没有权限。', 'It may be in use or protected. ') + place],
    split: [t('照片和 MOV 分开了', 'Photo and MOV apart'), 'danger', t('一个在' + bin + '里，另一个还在原处。趁' + bin + '还没清空，把那一个放回来。还在原处的是：', 'One is in the ' + bin + ', the other is still in place. Put back the one in the ' + bin + ' before that is emptied. Still in place:')],
    bin_off: [t(bin + '没开，或者看不清', bin + ' is off or unclear'), '', t('这块盘设成了直接删除，或者读不出' + bin + '是怎么设的。移过去可能就真的删了，所以留着。', 'This disk is set to delete at once, or how its ' + bin + ' is set could not be read. Moving might delete it for good, so it stays.')],
    bin_full: [t(bin + '放不下', 'No room in the ' + bin), '', t('这张太大，或者' + bin + '快满了。硬放的话，系统会把它或最早放进去的东西直接删掉，所以留着。想移，先清理' + bin + '，或者把它的上限调大。', 'It is too large, or the ' + bin + ' is nearly full. The system would then delete it or the oldest things in there for good, so it stays. To move it yourself, make room in the ' + bin + ' or raise its size limit.')],
    path_long: [t('路径太长', 'Path too long'), '', t('连文件夹带名字太长了（260 个字符起），' + bin + '收不了。', 'With its folders, the name is too long for the ' + bin + ' (260 characters or more). ') + place + t('想移的话，把文件夹的名字改短，再自己移。', ' To move it yourself, shorten the folder names first.')],
    back: [t('后来看到在原处', 'Found in place later'), '', t('移的时候断过，有一阵说不准它在哪。后来看过，' + (single ? '它' : '照片和 MOV 都') + '在原处，内容和转的时候一样，所以留着，不再移。', 'The move was interrupted, and for a while it was not certain where ' + (single ? 'it was. When Still Moves looked again, it was in its place,' : 'photo and MOV were. When Still Moves looked again, both were in their place,') + ' with the same content as when converted. So ' + (single ? 'it stays and is' : 'they stay and are') + ' not moved any more.')],
    unclear: [t('移到一半断过，留下了', 'Interrupted, so it stays'), '', t('移的时候断过。后来看过，' + (single ? '它' : '照片和 MOV 都') + '在原处，分不清是当时没移成，还是你后来放回来的，所以留着，不再移。想移的话，自己移到' + bin + '。', 'The move was interrupted. When Still Moves looked again, ' + (single ? 'it was in its place. It may never have moved, or you may have put it back; that cannot be told. So it stays and is' : 'photo and MOV were both in their place. They may never have moved, or you may have put them back; that cannot be told. So they stay and are') + ' not moved any more. If you want ' + (single ? 'it' : 'them') + ' gone, move ' + (single ? 'it' : 'them') + ' to the ' + bin + ' yourself.')],
    vanished: [t('下落不明', 'Not accounted for'), 'danger', t('让系统移走的时候，它从原处不见了，但没法确认在' + bin + '里。到' + bin + '里找找看；如果它在外接盘上，先把盘接上。不见的是：', 'It disappeared from its place while the system was moving it, but could not be confirmed in the ' + bin + '. Look for it there; if it was on an external disk, connect that first. Missing:')],
    altered: [t('原处的文件变了', 'Different file there'), 'danger', t('开始移以后，原处的文件已经不是原来那个：可能被改过，也可能被换了。现在这个没有动。要是被换了，到' + bin + '里找找原来那个。变了的是：', 'Since the move began, the file in its place is not the same any more: it was edited, or replaced. What is there now was not touched. If it was replaced, look for the original in the ' + bin + '. Different now:')],
    unseen: [t('看不到还在不在', 'Could not be looked at'), 'danger', t('移到一半断了，后来它在的地方又看不了：盘没接上，文件夹被移走了，或者没有权限。所以说不准它在原处，还是在' + bin + '里。能看了以后，两处都找一找。看不了的是：', 'The move was interrupted, and then its place could not be looked at: the disk is not connected, the folder was moved, or access is denied. It may be in its place or in the ' + bin + '. Look in both once you can. Not looked at:')],
    swapped: [t('原处又有了 MOV', 'A MOV is there again'), 'warning', t('它的 MOV 移到' + bin + '以后，原处又有了一个，和移走的不完全一样，可能是你放回来的。照片和 MOV 要么都移，要么都不动，所以原处的这两个都留着。又有了的是：', 'After its MOV had moved to the ' + bin + ', there was one in its place again, not quite the same; you may have put it back. Photo and MOV move together or not at all, so both that are there stay. There again:')]
  })[code] || [t('留着', 'Kept'), '', t('没有移走。', 'It was not moved.')];
}

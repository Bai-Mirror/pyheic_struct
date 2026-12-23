/* 两种文字和两个系统的叫法。t(中文, English) 就地写在用到的地方，两句总在一起，不会只改一句。 */
'use strict';
var zh = document.documentElement.lang !== 'en', MAC = document.documentElement.dataset.os !== 'win';
function t(a, b) { return zh ? a : b; }
function esc(s) { return String(s).replace(/[&<>"']/g, function (c) { return '&#' + c.charCodeAt(0) + ';'; }); }
function num(n) { return Number(n || 0).toLocaleString('en-US'); }
/* 一张、一对、一个：英文分单复数 */
function photos(n) { return zh ? num(n) + ' 张' : num(n) + (n === 1 ? ' photo' : ' photos'); }
function pairs(n) { return zh ? num(n) + ' 对' : num(n) + (n === 1 ? ' pair' : ' pairs'); }
function files(n) { return zh ? num(n) + ' 个文件' : num(n) + (n === 1 ? ' file' : ' files'); }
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
    unsupported: [t('不支持', 'Not supported'), '', t('这种还转不了，先放着。', 'This kind cannot be converted yet.')],
    coming: [t('即将支持', 'Coming'), '', t('小米、华为、谷歌这些手机的动态照片还在准备，现在先不转。原片没动。', 'Motion photos from other phones, such as Xiaomi, Huawei and Google, are being prepared and left alone for now.')],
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

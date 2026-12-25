#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The window around `stillmoves-batch`. The page in `ui/` shows what [`app::App`] says and sends back clicks.
mod app;
#[cfg(test)]
mod disks;
mod gate;
mod leaving;
#[cfg(target_os = "macos")]
mod mac;
mod menu;
#[cfg(test)]
mod pages;
mod settings;
mod spot;
mod system;

use app::{App, Change, Choice, List, Snapshot, lock};
use leaving::Lock;
use settings::Settings;
use spot::{PATIENCE, Place, within};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;
use std::time::Duration;
use stillmoves_batch::{Filter, HintRow, LossRow, Page, Row, SkipRow, StayRow, reading};
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, RunEvent, State, Theme, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};

type S<'a> = State<'a, Arc<App>>;

#[tauri::command]
fn state(a: S) -> Snapshot {
    a.snapshot()
}

/// The page is drawn: show the window.
#[tauri::command]
fn ready(h: AppHandle) {
    if let Some(w) = h.get_webview_window("main") {
        let _ = w.show();
    }
}

struct Ask {
    /// `both`, `files` or `folder`. Windows has no dialog for both.
    kind: String,
    many: bool,
    button: String,
    near: Option<PathBuf>,
}

/// The system's own dialog, on the main thread as it has to be.
fn dialog(h: &AppHandle, ask: Ask) -> Option<Vec<PathBuf>> {
    let (tell, answer) = channel();
    #[cfg(target_os = "macos")]
    let run = move || {
        let _ = tell.send(mac::open(&mac::Ask {
            files: ask.kind != "folder",
            many: ask.many,
            button: &ask.button,
            near: ask.near.as_deref(),
        }));
    };
    #[cfg(not(target_os = "macos"))]
    let run = {
        let window = h.get_webview_window("main");
        move || {
            let mut d = rfd::FileDialog::new().set_title(&ask.button);
            if let Some(w) = &window {
                d = d.set_parent(w);
            }
            if let Some(n) = &ask.near {
                d = d.set_directory(n);
            }
            let r = match (&*ask.kind, ask.many) {
                ("files", _) => d
                    .add_filter("HEIC, JPG, MOV", &["heic", "heif", "jpg", "jpeg", "mov"])
                    .pick_files(),
                (_, true) => d.pick_folders(),
                _ => d.pick_folder().map(|p| vec![p]),
            };
            let _ = tell.send(r);
        }
    };
    h.run_on_main_thread(run).ok()?;
    answer.recv().ok()?
}

// Commands marked `async` run beside the main thread, which the dialogs need for themselves.
#[tauri::command(async)]
fn pick(a: S, kind: String) {
    let button = a.say("就查这些", "Look");
    let ask = Ask {
        kind,
        many: true,
        button,
        near: None,
    };
    if let Some(list) = dialog(&a.handle, ask) {
        a.begin(list);
    }
}

#[tauri::command]
fn cancel_scan(a: S) {
    a.cancel_scan();
}
#[tauri::command]
fn rescan(a: S) {
    a.rescan();
}
#[tauri::command(async)]
fn reset(a: S) {
    a.reset();
}

#[tauri::command(async)]
fn try_dest(a: S, parent: Option<PathBuf>) -> Place {
    a.place(parent)
}
#[tauri::command(async)]
fn pick_dest(a: S, near: Option<PathBuf>) -> Option<Place> {
    let button = a.say("放这里", "Put Them Here");
    let ask = Ask {
        kind: "folder".into(),
        many: false,
        button,
        near,
    };
    let list = dialog(&a.handle, ask)?;
    Some(a.place(Some(list.first()?.clone())))
}
#[tauri::command(async)]
fn set_dest(a: S, parent: Option<PathBuf>) -> Option<u64> {
    a.set_dest(parent)
}

#[tauri::command(async)]
fn set_plan(a: S, choice: Choice) -> u64 {
    a.set_plan(&choice)
}

#[tauri::command(async)]
fn space(a: S) -> Option<&'static str> {
    a.space()
}

#[tauri::command(async)]
fn start(a: S, moves: bool, round: u64) -> Result<(), String> {
    a.start(gate::Asked { moves, round })
}
#[tauri::command]
fn pause(a: S) {
    a.pause();
}
#[tauri::command(async)]
fn stop_here(a: S) -> bool {
    a.stop_here()
}
#[tauri::command(async)]
fn rest(a: S, round: u64) -> bool {
    a.rest(round)
}
#[tauri::command(async)]
fn retry(a: S, filter: Filter, round: u64) -> Option<u64> {
    a.retry(&filter, round)
}
#[tauri::command(async)]
fn problems(a: S, filter: Filter, from: usize) -> Option<Page<Row>> {
    a.problems(&filter, from)
}
#[tauri::command(async)]
fn losses(a: S, filter: Filter, from: usize) -> Option<Page<LossRow>> {
    a.losses(&filter, from)
}
#[tauri::command(async)]
fn hints(a: S, filter: Filter, from: usize) -> Option<Page<HintRow>> {
    a.hints(&filter, from)
}

#[tauri::command(async)]
fn skips(a: S, filter: Filter, from: usize) -> Option<Page<SkipRow>> {
    a.skips(&filter, from)
}
#[tauri::command(async)]
fn stays(a: S, filter: Filter, from: usize) -> Option<Page<StayRow>> {
    a.stays(&filter, from)
}

fn copy(text: String) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .is_ok()
}
#[tauri::command(async)]
fn copy_path(a: S, i: u32) -> bool {
    a.path_of(i)
        .is_some_and(|p| copy(stillmoves_batch::shown(&p)))
}
#[tauri::command(async)]
fn copy_paths(a: S, list: List, filter: Filter) -> u64 {
    let (n, text) = a.paths(list, &filter);
    if n > 0 && copy(text) { n } else { 0 }
}

/// What became of showing something.
#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Shown {
    Yes,
    /// It is not there, nor any folder that it was in.
    Gone,
    /// It is there, but the system did not open it.
    Failed,
    /// Its disk does not answer. It may still open later.
    Waiting,
}

/// Show a file where it is. If it is gone, the folder it was in.
fn show(h: &AppHandle, find: impl FnOnce() -> Option<PathBuf> + Send + 'static) -> Shown {
    let h = h.clone();
    let shown = within(PATIENCE, move || {
        let _reads = reading();
        show_now(&h, find())
    });
    shown.unwrap_or(Shown::Waiting)
}
fn show_now(h: &AppHandle, p: Option<PathBuf>) -> Shown {
    let _reads = reading();
    let there = p.iter().flat_map(|p| p.ancestors()).find(|p| p.exists());
    let Some(p) = there.map(PathBuf::from) else {
        return Shown::Gone;
    };
    #[cfg(target_os = "macos")]
    let done = {
        let (tell, answer) = channel();
        let run = move || {
            let _ = tell.send(mac::reveal(&[p]));
        };
        h.run_on_main_thread(run).is_ok() && answer.recv() == Ok(true)
    };
    // Explorer knows only the ordinary name, and must not be asked for one that it takes for another file
    #[cfg(not(target_os = "macos"))]
    let done = {
        let _ = h;
        !stillmoves_trash::ends_badly(&p)
            && tauri_plugin_opener::reveal_item_in_dir(stillmoves_trash::plain(&p)).is_ok()
    };
    if done { Shown::Yes } else { Shown::Failed }
}
#[tauri::command(async)]
fn reveal(a: S, i: u32) -> Shown {
    let p = a.path_of(i);
    show(&a.handle, move || p)
}
#[tauri::command(async)]
fn reveal_new(a: S) -> Shown {
    let me = a.inner().clone();
    show(&a.handle, move || me.new_folder())
}
/// The system's own window for it. Nothing in there is looked at.
#[tauri::command(async)]
fn open_trash() -> bool {
    #[cfg(target_os = "macos")]
    {
        mac::open_trash()
    }
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("explorer.exe");
        c.arg("shell:RecycleBinFolder").spawn().is_ok()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}
/// The only addresses this program can open. The page says which one, never where it leads.
fn link(name: &str) -> Option<&'static str> {
    Some(match name {
        "mail" => "mailto:stillmoves@nymiro.moe",
        "issues" => "https://github.com/Bai-Mirror/pyheic_struct/issues",
        "privacy" => "https://stillmoves.nymiro.moe/privacy.html",
        _ => return None,
    })
}
/// Hands it to the system's browser or mail program; nothing is loaded here.
#[tauri::command(async)]
fn open_link(name: String) -> bool {
    let Some(address) = link(&name) else {
        return false;
    };
    #[cfg(target_os = "macos")]
    {
        mac::browse(address)
    }
    #[cfg(not(target_os = "macos"))]
    {
        tauri_plugin_opener::open_url(address, None::<&str>).is_ok()
    }
}

#[tauri::command(async)]
fn import(a: S, round: u64) {
    a.import(round);
}
#[tauri::command(async)]
fn keep_files(a: S, round: u64) {
    a.keep_files(round);
}

#[tauri::command(async)]
fn set_settings(a: S, change: Change) {
    let (s, lang) = {
        let mut s = lock(&a.settings);
        let was = s.chinese();
        if let Some(v) = change.notify {
            s.notify = v;
        }
        if let Some(v) = change
            .theme
            .filter(|v| ["auto", "day", "night"].contains(&&**v))
        {
            s.theme = v;
        }
        if let Some(v) = change.lang.filter(|v| ["auto", "zh", "en"].contains(&&**v)) {
            s.lang = v;
        }
        (s.clone(), s.chinese() != was)
    };
    s.save(&a.dir);
    if lang {
        a.relang();
    }
    if let Some(w) = a.handle.get_webview_window("main") {
        let _ = w.set_theme(theme(&s));
        if lang {
            let _ = w.set_title(title(&s));
        }
    }
    #[cfg(target_os = "macos")]
    if lang {
        let h = a.handle.clone();
        let _ = a.handle.run_on_main_thread(move || {
            let _ = menu::build(&h, s.chinese());
        });
    }
    a.told();
}

fn theme(s: &Settings) -> Option<Theme> {
    match &*s.theme {
        "day" => Some(Theme::Light),
        "night" => Some(Theme::Dark),
        _ => None,
    }
}
fn title(s: &Settings) -> &'static str {
    if s.chinese() { "照样" } else { "Still Moves" }
}

fn window(h: &AppHandle, s: &Settings) -> tauri::Result<()> {
    let first = serde_json::json!({
        "theme": s.theme, "lang": if s.chinese() { "zh" } else { "en" },
        "os": if cfg!(target_os = "macos") { "mac" } else { "win" },
    });
    // Set before the first paint, so that the window never flashes in the wrong colours, and before the page's own
    // scripts, which look only once. WebView2 runs this when the document is still empty; it then waits for <html>,
    // which is there before any script of the page.
    let script = format!(
        "(function(f){{function put(){{var d=document.documentElement;if(!d){{return false}}\
         d.dataset.os=f.os;d.lang=f.lang==='zh'?'zh-CN':'en';\
         d.dataset.theme=f.theme==='auto'?(matchMedia('(prefers-color-scheme: dark)').matches?'night':'day'):f.theme;\
         return true}}\
         if(!put()){{new MutationObserver(function(_,o){{if(put()){{o.disconnect()}}}}).observe(document,{{childList:true}})}}}})({first})"
    );
    // 0 by 0: 1.0.0 on Windows left that behind if it was closed while minimized
    let usual = Settings::default();
    let size = if s.width > 0.0 { s } else { &usual };
    let b = WebviewWindowBuilder::new(h, "main", WebviewUrl::App("index.html".into()))
        .title(title(s))
        .inner_size(
            size.width.clamp(640.0, 4000.0),
            size.height.clamp(480.0, 3000.0),
        )
        .min_inner_size(640.0, 480.0)
        .center()
        .visible(false)
        .theme(theme(s))
        .initialization_script(script)
        // nothing in this program leads anywhere else
        .on_navigation(|u| {
            u.scheme() == "tauri"
                || u.host_str() == Some("tauri.localhost")
                || u.as_str() == "about:blank"
        });
    #[cfg(target_os = "macos")]
    let b = b
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(20.0, 28.0));
    // The usual size is taller than what many laptops have to offer, and Windows would let the lower end disappear
    // behind the taskbar. 1.0.0 also remembered the size of a maximized window as if it were a loose one.
    #[cfg(not(target_os = "macos"))]
    let b = b.prevent_overflow();
    b.build()?;
    Ok(())
}

/// The window opens like this next time.
fn keep_size(a: &App) {
    if let Some(w) = a.handle.get_webview_window("main") {
        let scale = w.scale_factor().unwrap_or(1.0);
        // Windows: 0 by 0 while minimized, and maximized it is larger than a loose window can be
        let own = cfg!(target_os = "macos")
            || matches!((w.is_minimized(), w.is_maximized()), (Ok(false), Ok(false)));
        if let (Ok(size), Ok(false), true) = (w.inner_size(), w.is_fullscreen(), own) {
            let size = size.to_logical::<f64>(scale);
            let mut s = lock(&a.settings);
            if (s.width, s.height) != (size.width, size.height) {
                (s.width, s.height) = (size.width, size.height);
                s.save(&a.dir);
            }
        }
    }
}

fn events(a: &Arc<App>, e: &WindowEvent) {
    match e {
        WindowEvent::DragDrop(DragDropEvent::Enter { paths, .. }) => {
            a.dragged(paths.clone());
        }
        WindowEvent::DragDrop(DragDropEvent::Leave) => {
            a.dragged(vec![]);
        }
        WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
            a.dragged(vec![]);
            a.begin(paths.clone());
        }
        WindowEvent::Focused(f) => {
            a.focused.store(*f, Ordering::SeqCst);
            if *f {
                a.back();
            } else {
                // The installer of the next version ends this program, and then no request to close arrives. Its window
                // was in front by then.
                keep_size(a);
            }
        }
        WindowEvent::CloseRequested { api, .. } => {
            keep_size(a);
            // ends by itself once the files in progress are finished, or once a disk answers
            if !a.leave() || a.hide() {
                api.prevent_close();
            } else {
                not_the_one(&a.handle);
            }
        }
        _ => {}
    }
}

/// There is no window any more to bring to the front: whoever opens the program now is not sent here.
fn not_the_one(_h: &AppHandle) {
    #[cfg(not(target_os = "macos"))]
    tauri_plugin_single_instance::destroy(_h);
}

/// The last thing this program does. What still waits for a disk may keep it in memory, but not the next one out.
fn gone(h: &AppHandle) {
    not_the_one(h);
    if let Some(l) = h.try_state::<Lock>() {
        l.give_away(Duration::from_secs(1));
    }
}

fn main() {
    let b = tauri::Builder::default();
    #[cfg(not(target_os = "macos"))]
    let b = b
        .plugin(tauri_plugin_single_instance::init(|h, _, _| {
            if let Some(w) = h.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_notification::init());
    let app = b
        .invoke_handler(tauri::generate_handler![
            state,
            pick,
            cancel_scan,
            reset,
            rescan,
            try_dest,
            pick_dest,
            set_dest,
            set_plan,
            space,
            start,
            pause,
            stop_here,
            rest,
            retry,
            problems,
            losses,
            hints,
            skips,
            stays,
            copy_path,
            copy_paths,
            reveal,
            reveal_new,
            import,
            keep_files,
            open_trash,
            open_link,
            set_settings,
            ready
        ])
        .on_menu_event(|h, e| match e.id().as_ref() {
            "quit" => {
                let a = h.state::<Arc<App>>();
                if a.leave() {
                    a.end();
                }
            }
            id => {
                // its menus are there even without a window
                #[cfg(target_os = "macos")]
                h.state::<Arc<App>>().show_again();
                let _ = h.emit("menu", id);
            }
        })
        .on_window_event(|w, e| events(&w.state::<Arc<App>>(), e))
        .setup(|t| {
            let h = t.handle().clone();
            let dir = match std::env::var_os("STILLMOVES_STATE_DIR") {
                Some(d) => d.into(),
                None => h.path().app_local_data_dir()?,
            };
            std::fs::create_dir_all(&dir)?;
            let s = Settings::load(&dir);
            // much longer than `gone` takes
            let Some(mine) = Lock::take(&dir, Duration::from_secs(3))? else {
                leaving::say_still_there(s.chinese());
                std::process::exit(0);
            };
            t.manage(mine);
            #[cfg(target_os = "macos")]
            menu::build(&h, s.chinese())?;
            t.manage(App::new(h.clone(), dir, s.clone()));
            h.state::<Arc<App>>().open();
            window(&h, &s)?;
            h.state::<Arc<App>>().told();
            h.state::<Arc<App>>().watch();
            Ok(())
        })
        .build(tauri::generate_context!());
    match app {
        Ok(a) => a.run(|h, e| {
            match e {
                RunEvent::ExitRequested {
                    api, code: None, ..
                } if !h.state::<Arc<App>>().leave() => api.prevent_exit(),
                // on the Mac the system may end it without asking
                RunEvent::ExitRequested { .. } | RunEvent::Exit => gone(h),
                #[cfg(target_os = "macos")]
                RunEvent::Reopen { .. } => h.state::<Arc<App>>().show_again(),
                _ => {}
            }
        }),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::link;

    /// The lines of this program from one mark to the next, without remarks and without spaces.
    fn between(file: &str, from: &str, to: &str) -> String {
        let (code, _) = file.split_once("\n#[cfg(test)]\nmod tests {").unwrap();
        let (_, rest) = code.split_once(from).expect(from);
        let (part, _) = rest.split_once(to).expect(to);
        let lines = part.lines().filter(|l| !l.trim_start().starts_with("//"));
        lines.flat_map(str::split_whitespace).collect()
    }

    /// No test can bring a real window to the front, or start the program. So these look at how that is written.
    #[test]
    fn the_window_looks_again_when_it_comes_to_the_front() {
        let main = include_str!("main.rs");
        let front = between(
            main,
            "WindowEvent::Focused(f) =>",
            "WindowEvent::CloseRequested",
        );
        assert!(front.contains("if*f{a.back();}"), "{front}");
        let app = include_str!("app.rs");
        let back = between(app, "pub fn back(", "\n    }\n");
        assert!(
            back.contains("beside(&lock(&self.looking).clone(),move||me.look_again());"),
            "{back}"
        );
    }
    #[test]
    fn the_program_begins_without_looking_at_originals() {
        let main = include_str!("main.rs");
        let setup = between(main, ".setup(|t| {", ".build(");
        assert!(setup.contains(".open();window(&h,&s)?;"), "{setup}");
        let app = include_str!("app.rs");
        let new = between(app, "pub fn new(", "\n    }\n");
        assert!(new.contains("letstage=begins(&dir);"), "{new}");
        let open = between(app, "pub fn open(", "\n    }\n");
        assert!(
            open.contains("beside(&lock(&self.looking).clone(),move||{last_time("),
            "{open}"
        );
    }

    /// Nobody has to click before the page finds out that a disk is there again.
    #[test]
    fn what_cannot_be_used_is_looked_at_again() {
        let main = include_str!("main.rs");
        let setup = between(main, ".setup(|t| {", ".build(");
        assert!(setup.contains(".watch();Ok(())"), "{setup}");
        let watch = between(include_str!("app.rs"), "pub fn watch(", "\n    }\n");
        let all = "ifletSome(ask)=me.shown_spot(){me.spots.again(&ask,Duration::from_secs(3),me.teller());}";
        assert!(watch.contains(all), "{watch}");
        // and what is waited for, until it is over
        let said = "letwaits=me.held(stage).is_some();ifwaits||waited{me.told();}waited=waits;";
        assert!(watch.contains(said), "{watch}");
        // and what could not be cleaned
        let left = "ifn.is_multiple_of(5)&&letSome(job)=left_over(&me.stage){me.sweep(&job);}";
        assert!(watch.contains(left), "{watch}");
        let sweep = between(include_str!("app.rs"), "    fn sweep(", "\n    }\n");
        let told = "ifjob.sweep()&&!stale(){me.told();}";
        assert!(sweep.contains(told), "{sweep}");
    }

    /// Every way out makes room for the next program, and that one never ends without a word.
    #[test]
    fn the_next_program_gets_its_turn_or_an_answer() {
        let main = include_str!("main.rs");
        let close = between(main, "WindowEvent::CloseRequested", "fn not_the_one(");
        assert!(
            close.contains(
                "if!a.leave()||a.hide(){api.prevent_close();}else{not_the_one(&a.handle);}"
            ),
            "{close}"
        );
        let gone = between(main, "fn gone(", "fn main()");
        // the other way round, somebody could still be sent here meanwhile
        assert!(
            gone.contains("not_the_one(h);ifletSome(l)=h.try_state::<Lock>(){l.give_away("),
            "{gone}"
        );
        let end = between(main, "Ok(a) => a.run(", "Err(e) =>");
        assert!(
            end.contains("RunEvent::ExitRequested{..}|RunEvent::Exit=>gone(h),"),
            "{end}"
        );
        let setup = between(main, ".setup(|t| {", ".build(");
        assert!(
            setup.contains(
                "else{leaving::say_still_there(s.chinese());std::process::exit(0);};t.manage(mine);"
            ),
            "{setup}"
        );
        // the Mac: every way out that is not the system's own waits for the disks, and opening it brings the window back
        assert!(
            end.contains("RunEvent::Reopen{..}=>h.state::<Arc<App>>().show_again(),"),
            "{end}"
        );
        let menu = between(main, ".on_menu_event(", ".on_window_event(");
        assert!(menu.contains("ifa.leave(){a.end();}"), "{menu}");
        let app = include_str!("app.rs");
        let closing = between(app, "fn leave_if_closing(", "\n    }\n");
        assert!(closing.contains("ifc{self.end();}"), "{closing}");
        let leave = between(app, "pub fn leave(", "\n    }\n");
        assert!(
            leave.contains("Stage::Scanning(_)=>(false,true),"),
            "{leave}"
        );
        for (file, f, end) in [
            (include_str!("spot.rs"), "fn writable(", "\n}\n"),
            (include_str!("settings.rs"), "pub fn save(", "\n    }\n"),
        ] {
            assert!(
                between(file, f, end).contains("stillmoves_batch::pen()"),
                "{f}"
            );
        }
    }

    /// Only a window can be put away. While a disk does not answer it has to be, or the Mac does not open the program
    /// again; and then nobody waits for that disk any more.
    #[test]
    fn a_mac_waits_for_disks_without_a_window() {
        let app = include_str!("app.rs");
        let holds = |f: &str, all: &[&str]| {
            let code = between(app, f, "\n    }\n");
            for part in all {
                assert!(code.contains(part), "{part} in {code}");
            }
            code
        };
        let hide = "pub fn hide(self: &Arc<Self>) -> bool {\n        if ";
        let code = holds(
            hide,
            &[
                "if!put_down(Duration::from_secs(1)){",
                "ifat_it().0==0{returnfalse;}self.hidden.store(true,",
                "ifletStage::Scanning(before)=&*g{*g=back(before.clone());}",
                // who still looks must not keep the next look from beginning
                "if!matches!(&*g,Stage::Opening){*lock(&self.looking)=Arc::default();}",
                "let_=w.hide();",
                "ifletStage::Leaving(before)=&*g{*g=(**before).clone();}",
            ],
        );
        assert!(code.ends_with("self.wait_to_end();true"), "{code}");
        assert_eq!(code.matches("returnfalse;").count(), 1, "{code}");
        holds(
            "pub fn end(self: &Arc<Self>) {\n        let me",
            &["if!me.hide(){me.handle.exit(0);}"],
        );
        holds(
            "pub fn show_again(",
            &[
                "if!self.hidden.swap(false,Ordering::SeqCst){return;}",
                "pick_up();",
                "me.open();",
                "let_=self.handle.show();",
                "let_=w.reload();",
                "let_=w.show();",
            ],
        );
        // what a scan finds after that is out of date
        holds(
            "pub fn begin(",
            &[
                "Stage::Scanning(b)if!stale()=>b.clone(),_=>return,",
                "if!stale(){*g=s;me.changed();}",
                "ifstale(){return;}*lock(&me.progress)=",
                "ifstale(){return;}*lock(&me.bins)=there;",
            ],
        );
    }

    #[test]
    fn only_three_addresses() {
        assert_eq!(link("mail"), Some("mailto:stillmoves@nymiro.moe"));
        for n in ["issues", "privacy"] {
            assert!(link(n).is_some_and(|l| l.starts_with("https://")));
        }
        for n in [
            "",
            "Mail",
            "https://example.com",
            "file:///etc/passwd",
            "javascript:1",
        ] {
            assert_eq!(link(n), None);
        }
    }
}

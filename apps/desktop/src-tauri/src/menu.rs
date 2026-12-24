//! The Mac's menu bar. Windows has its menu inside the window, drawn by the page.
use crate::app::App;
use stillmoves_batch::Tally;

#[cfg(not(target_os = "macos"))]
pub fn update(_: &App, _: &str, _: &Tally) {}

#[cfg(target_os = "macos")]
pub use mac::{build, update};

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::app::lock;
    use std::sync::Mutex;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem as Known, Submenu};
    use tauri::{AppHandle, Wry};

    /// Items that are grey when they would do nothing, and what they were told last.
    static ITEMS: Mutex<Vec<(MenuItem<Wry>, bool)>> = Mutex::new(Vec::new());
    static LAST: Mutex<Option<(bool, bool)>> = Mutex::new(None);

    pub fn build(h: &AppHandle, zh: bool) -> tauri::Result<()> {
        let t = |z: &'static str, e: &'static str| if zh { z } else { e };
        let item = |id: &str, text: &str, key: &str| {
            MenuItem::with_id(h, id, text, true, Some(key).filter(|k| !k.is_empty()))
        };
        let line = || Known::separator(h);
        let name = t("照样", "Still Moves");
        let start = item("start", t("开始转", "Start"), "Cmd+Enter")?;
        let pause = item("pause", t("暂停", "Pause"), "Cmd+.")?;
        let new = item(
            "reveal",
            t("在访达中显示新文件", "Show New Files in Finder"),
            "Cmd+Shift+R",
        )?;
        let list = item("problems", t("问题清单", "Problems"), "Cmd+L")?;
        let find = item("find", t("查找…", "Find…"), "Cmd+F")?;
        let add = item(
            "pick",
            t("添加照片或文件夹…", "Add Photos or Folders…"),
            "Cmd+O",
        )?;
        let window = Submenu::with_items(
            h,
            t("窗口", "Window"),
            true,
            &[
                &Known::minimize(h, Some(t("最小化", "Minimize")))?,
                &Known::maximize(h, Some(t("缩放", "Zoom")))?,
            ],
        )?;
        let help = Submenu::with_items(
            h,
            t("帮助", "Help"),
            true,
            &[
                &item("keys", t("键盘快捷键", "Keyboard Shortcuts"), "")?,
                &item("licences", t("开源许可", "Open Source Licences"), "")?,
            ],
        )?;
        let menu = Menu::with_items(
            h,
            &[
                &Submenu::with_items(
                    h,
                    name,
                    true,
                    &[
                        &item("about", &format!("{}{name}", t("关于", "About ")), "")?,
                        &line()?,
                        &item("settings", t("设置…", "Settings…"), "Cmd+,")?,
                        &line()?,
                        &Known::services(h, Some(t("服务", "Services")))?,
                        &line()?,
                        &Known::hide(h, Some(&format!("{}{name}", t("隐藏", "Hide "))))?,
                        &Known::hide_others(h, Some(t("隐藏其他", "Hide Others")))?,
                        &Known::show_all(h, Some(t("全部显示", "Show All")))?,
                        &line()?,
                        // not the system's own: that would end the program without finishing the current file
                        &item("quit", &format!("{}{name}", t("退出", "Quit ")), "Cmd+Q")?,
                    ],
                )?,
                &Submenu::with_items(
                    h,
                    t("文件", "File"),
                    true,
                    &[
                        &add,
                        &line()?,
                        &start,
                        &pause,
                        &line()?,
                        &new,
                        &Known::close_window(h, Some(t("关闭窗口", "Close Window")))?,
                    ],
                )?,
                &Submenu::with_items(
                    h,
                    t("编辑", "Edit"),
                    true,
                    &[
                        &Known::undo(h, Some(t("撤销", "Undo")))?,
                        &Known::redo(h, Some(t("重做", "Redo")))?,
                        &line()?,
                        &Known::cut(h, Some(t("剪切", "Cut")))?,
                        &Known::copy(h, Some(t("拷贝", "Copy")))?,
                        &Known::paste(h, Some(t("粘贴", "Paste")))?,
                        &Known::select_all(h, Some(t("全选", "Select All")))?,
                        &line()?,
                        &find,
                    ],
                )?,
                &Submenu::with_items(
                    h,
                    t("显示", "View"),
                    true,
                    &[
                        &list,
                        &item("flip", t("翻面", "Switch Day and Night"), "Cmd+Shift+D")?,
                        &line()?,
                        &Known::fullscreen(h, Some(t("进入全屏幕", "Enter Full Screen")))?,
                    ],
                )?,
                &window,
                &help,
            ],
        )?;
        h.set_menu(menu)?;
        let _ = window.set_as_windows_menu_for_nsapp();
        let _ = help.set_as_help_menu_for_nsapp();
        *lock(&ITEMS) = [start, pause, new, list, find, add]
            .map(|i| (i, true))
            .into();
        *lock(&LAST) = None;
        Ok(())
    }

    pub fn update(a: &App, stage: &str, t: &Tally) {
        // those of other makers are in the list of what was skipped
        let coming = t.before_by.get("coming").copied().unwrap_or(0);
        let trouble = t.failed + t.before > coming;
        let go = stage == "review" && t.total > 0;
        let want = [
            go,
            matches!(stage, "working" | "stopped" | "resume"),
            t.done > 0 && stage != "review",
            trouble,
            trouble,
            !matches!(stage, "working" | "scanning" | "opening" | "leaving"),
        ];
        // Changing an item waits for the main thread, which may be in here itself: never do it under a lock.
        let mut change = Vec::new();
        let mut pause = None;
        {
            let mut g = lock(&ITEMS);
            for ((item, was), on) in g.iter_mut().zip(want) {
                if *was != on {
                    *was = on;
                    change.push((item.clone(), on));
                }
            }
            // one item, two meanings
            let now = Some((matches!(stage, "stopped" | "resume"), a.zh()));
            let mut last = lock(&LAST);
            if *last != now {
                *last = now;
                pause = g.get(1).map(|i| i.0.clone()).zip(now);
            }
        }
        for (item, on) in change {
            let _ = item.set_enabled(on);
        }
        if let Some((item, now)) = pause {
            let _ = item.set_text(match now {
                (true, true) => "接着转",
                (true, false) => "Go On",
                (false, true) => "暂停",
                (false, false) => "Pause",
            });
        }
    }
}

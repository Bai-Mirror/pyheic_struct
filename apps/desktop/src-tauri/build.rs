fn main() {
    // Every command has to be named here and allowed in capabilities/main.json; nothing else can be called.
    let commands = tauri_build::AppManifest::new().commands(&[
        "state",
        "pick",
        "cancel_scan",
        "reset",
        "rescan",
        "try_dest",
        "pick_dest",
        "set_dest",
        "set_plan",
        "space",
        "start",
        "pause",
        "stop_here",
        "rest",
        "retry",
        "problems",
        "losses",
        "hints",
        "skips",
        "stays",
        "copy_path",
        "copy_paths",
        "reveal",
        "reveal_new",
        "import",
        "keep_files",
        "open_trash",
        "open_link",
        "set_settings",
        "ready",
    ]);
    let r = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands));
    if let Err(e) = r {
        println!("cargo:warning={e:#}");
        std::process::exit(1);
    }
}

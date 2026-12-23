//! What the user chose. A small file; if it cannot be read, the defaults apply.
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Ask where new files go before every batch.
    pub ask_dest: bool,
    pub notify: bool,
    /// macOS: hand results to Photos without being asked.
    pub import: bool,
    /// `auto`, `day` or `night`.
    pub theme: String,
    /// `auto`, `zh` or `en`.
    pub lang: String,
    pub width: f64,
    pub height: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ask_dest: false,
            notify: true,
            import: false,
            theme: "auto".into(),
            lang: "auto".into(),
            width: 1080.0,
            height: 720.0,
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let text = std::fs::read(dir.join("settings.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let Ok(text) = serde_json::to_vec_pretty(self) else {
            return;
        };
        // a crash halfway must not lose the old ones
        let temp = dir.join("settings.new");
        if std::fs::write(&temp, text).is_ok() {
            let _ = std::fs::rename(temp, dir.join("settings.json"));
        }
    }
    pub fn chinese(&self) -> bool {
        match &*self.lang {
            "zh" => true,
            "en" => false,
            _ => system_chinese(),
        }
    }
}

#[cfg(target_os = "macos")]
fn system_chinese() -> bool {
    // what the system picked from the languages in the bundle, also if set for this program alone
    let list = objc2_foundation::NSLocale::preferredLanguages();
    list.firstObject()
        .is_some_and(|l| l.to_string().starts_with("zh"))
}

#[cfg(not(target_os = "macos"))]
fn system_chinese() -> bool {
    sys_locale::get_locale().is_some_and(|l| l.starts_with("zh"))
}

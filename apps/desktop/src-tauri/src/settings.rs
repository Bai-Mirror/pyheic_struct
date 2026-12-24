//! What the user chose. A small file; if it cannot be read, the defaults apply.
use serde::{Deserialize, Serialize};
use std::path::Path;
use stillmoves_batch::{Where, Which};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The three choices of the last batch. Whether originals were moved is not among them, on purpose: such a
    /// choice must not come back by itself months later.
    pub which: Which,
    pub place: Where,
    /// In Photos, into an album of their own.
    pub album: bool,
    pub notify: bool,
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
            which: Which::Both,
            place: Where::Folder,
            album: true,
            notify: true,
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
        Self::read(&text)
    }
    fn read(text: &[u8]) -> Self {
        let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(text) else {
            return Self::default();
        };
        if let Some(o) = v.as_object_mut() {
            // 1.0 had a switch for what is a place now
            if o.remove("import") == Some(true.into()) && !o.contains_key("place") {
                o.insert("place".into(), "library".into());
            }
            // a word this version does not know costs that one choice, not all of them
            for (k, known) in [
                ("which", &["iphone", "samsung", "both"][..]),
                ("place", &["folder", "beside", "library"][..]),
            ] {
                let ok = |v: &serde_json::Value| v.as_str().is_some_and(|s| known.contains(&s));
                if o.get(k).is_some_and(|v| !ok(v)) {
                    o.remove(k);
                }
            }
        }
        serde_json::from_value(v).unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) {
        let Ok(_pen) = stillmoves_batch::pen() else {
            return;
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_1_0_still_count() {
        let old = r#"{"ask_dest":true,"notify":false,"import":true,"theme":"night","lang":"en","width":900.0,"height":700.0}"#;
        let s = Settings::read(old.as_bytes());
        assert_eq!((s.notify, &*s.theme, &*s.lang), (false, "night", "en"));
        assert_eq!((s.width, s.which, s.album), (900.0, Which::Both, true));
        // the old switch and the new choice are one thing
        assert_eq!(s.place, Where::Library);
        let s = Settings::read(
            old.replace("\"import\":true", "\"import\":false")
                .as_bytes(),
        );
        assert_eq!(s.place, Where::Folder);
    }

    #[test]
    fn a_later_choice_beats_the_old_switch() {
        let s = Settings::read(br#"{"import":true,"place":"beside","which":"iphone"}"#);
        assert_eq!((s.place, s.which), (Where::Beside, Which::Iphone));
        let s = Settings::read(br#"{"place":"moon","which":"samsung","notify":false}"#);
        assert_eq!((s.place, s.which), (Where::Folder, Which::Samsung));
        assert!(!s.notify);
        assert_eq!(Settings::read(b"half a fi"), Settings::default());
    }

    #[test]
    fn moving_originals_is_not_remembered() {
        let text = serde_json::to_string(&Settings::default()).unwrap_or_default();
        assert!(text.contains("\"place\":\"folder\""), "{text}");
        assert!(
            !text.contains("trash") && !text.contains("import"),
            "{text}"
        );
    }
}

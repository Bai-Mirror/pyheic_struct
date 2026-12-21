//! What a conversion could not carry over. Callers use this to decide whether the original may be deleted.

/// One thing the result does not contain, or something the user should know. `code` is stable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub code: &'static str,
    pub detail: String,
    /// The original should be kept: this cannot be recovered from the result.
    pub important: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Lost in the result.
    pub dropped: Vec<Notice>,
    /// Nothing was lost, but the result may surprise.
    pub hints: Vec<Notice>,
}

impl Report {
    /// Is it reasonable to offer deleting the original?
    pub fn lossless_enough(&self) -> bool {
        !self.dropped.iter().any(|d| d.important)
    }
    pub(crate) fn drop(&mut self, code: &'static str, detail: impl Into<String>, important: bool) {
        self.dropped.push(Notice {
            code,
            detail: detail.into(),
            important,
        });
    }
    pub(crate) fn hint(&mut self, code: &'static str, detail: impl Into<String>) {
        self.hints.push(Notice {
            code,
            detail: detail.into(),
            important: false,
        });
    }
    /// The blocks of Samsung's trailer: name, size, and the value if it is short. Whatever is not known to be
    /// trivial counts as important. `time_kept`: the time stamp was understood or is not the only one.
    pub(crate) fn samsung_entries(&mut self, list: &[(String, u64, Vec<u8>)], time_kept: bool) {
        // Samsung writes an edit record for photos that were never edited, too. Only a record that says so and
        // says nothing else counts.
        let untouched =
            |v: &[u8]| crate::json::only_says(v, "isNotReEdit", &["originalPath", "sepVersion"]);
        let mut records = list.iter().filter(|e| e.0 == EDIT).peekable();
        let never_edited = records.peek().is_some() && records.all(|e| untouched(&e.2));
        for (name, size, value) in list {
            let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
            let (code, important) = match name.as_str() {
                "Image_UTC_Data" => ("samsung_note", !time_kept),
                "MCC_Data" | "Watermark_Info" | "Color_Display_P3" | "Camera_Capture_Mode_Info" => {
                    ("samsung_note", false)
                }
                EDIT => ("samsung_edit", !untouched(value)),
                // may lead Samsung's editor to the original of an edited photo
                "Original_Path_Hash_Key" => ("samsung_edit", !never_edited),
                _ if has(&["Sound", "Voice", "Audio"]) => ("samsung_sound", true),
                _ if has(&["Depth", "DualShot", "SingleShot", "Bokeh", "Focus"]) => {
                    ("samsung_depth", true)
                }
                _ if has(&["Re_Edit"]) => ("samsung_edit", true),
                _ => ("samsung_other", true),
            };
            self.drop(code, format!("{name} ({size} bytes)"), important);
        }
    }
}

const EDIT: &str = "PhotoEditor_Re_Edit_Data";

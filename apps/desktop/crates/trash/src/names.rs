//! Names of files on Windows, as numbers of 16 bits. No calls to the system, so that it can be tested everywhere.

#[cfg(any(windows, test))]
fn small(c: u16) -> u16 {
    u8::try_from(c).map_or(c, |c| c.to_ascii_lowercase().into())
}

/// Without the `\\?\` in front, which the shell does not take: `\\?\C:\a` is `C:\a`, and `\\?\UNC\server\a` is
/// `\\server\a`. Anything else stays as it is.
#[cfg(any(windows, test))]
pub fn plain(name: &[u16]) -> Vec<u16> {
    let after = |start: &str| {
        let start: Vec<u16> = start.encode_utf16().collect();
        let (head, rest) = name.split_at_checked(start.len())?;
        let same = head.iter().zip(&start).all(|(a, b)| small(*a) == small(*b));
        same.then_some(rest)
    };
    if let Some(rest) = after(r"\\?\UNC\") {
        return r"\\".encode_utf16().chain(rest.iter().copied()).collect();
    }
    let short = after(r"\\?\").filter(|rest| on_drive(rest));
    short.unwrap_or(name).to_vec()
}

/// `X:\…`. Only these can have a recycle bin; network names have none.
#[cfg(any(windows, test))]
pub fn on_drive(name: &[u16]) -> bool {
    let mut c = name.iter().map(|c| char::from_u32(u32::from(*c)));
    let mut next = || c.next().flatten();
    next().is_some_and(|c| c.is_ascii_alphabetic()) && next() == Some(':') && next() == Some('\\')
}

/// Does the name of the file, or of a folder on the way there, end with a dot or a space? Windows drops those from
/// an ordinary name without a word, and then opens another file, if there is one with the shorter name.
pub fn ends_badly(name: &[u16]) -> bool {
    let [dot, space] = [u16::from(b'.'), u16::from(b' ')];
    name.split(|c| [0, u16::from(b'\\'), u16::from(b'/')].contains(c))
        // "." and ".." are no names
        .filter(|part| *part != [dot] && *part != [dot, dot])
        .any(|part| part.last().is_some_and(|c| *c == dot || *c == space))
}

/// The shell takes no more than this, with the zero at the end, whatever Windows itself is set to.
#[cfg(any(windows, test))]
const MAX_PATH: usize = 260;

/// Longer than the shell can move? About the ordinary name, see [`plain`]. Of names on a drive only, since the
/// others stay for another reason.
#[cfg(any(windows, test))]
pub fn too_long(name: &[u16]) -> bool {
    let name = plain(name);
    on_drive(&name) && name.iter().take_while(|c| **c != 0).count() >= MAX_PATH
}

/// Exactly `X:\`, perhaps with zeros behind it. A disk that is shown as a folder of another one begins elsewhere.
#[cfg(any(windows, test))]
pub fn is_drive(root: &[u16]) -> bool {
    on_drive(root) && root.get(3).is_none_or(|c| *c == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn long_names_become_ordinary_ones() {
        for (from, to) in [
            (r"\\?\C:\旅行\a.heic", r"C:\旅行\a.heic"),
            (r"C:\a.heic", r"C:\a.heic"),
            (r"\\?\UNC\server\share\a.heic", r"\\server\share\a.heic"),
            (r"\\?\unc\server\share\a.heic", r"\\server\share\a.heic"),
            (r"\\server\share\a.heic", r"\\server\share\a.heic"),
            // no letter: must not turn into a name that depends on the current folder
            (r"\\?\Volume{1}\a.heic", r"\\?\Volume{1}\a.heic"),
            (r"\\?\", r"\\?\"),
            ("", ""),
        ] {
            assert_eq!(String::from_utf16(&plain(&w(from))).unwrap(), to);
        }
    }

    #[test]
    fn only_drives_can_have_a_bin() {
        assert!(on_drive(&plain(&w(r"\\?\d:\a.heic"))));
        for no in [
            r"\\?\UNC\server\share\a.heic",
            r"\\server\share\a.heic",
            r"\\?\Volume{1}\a.heic",
            r"UNC\server\share\a.heic",
            r"C:a.heic",
            r"a.heic",
            "",
        ] {
            assert!(!on_drive(&plain(&w(no))), "{no}");
        }
    }

    #[test]
    fn a_dot_or_a_space_at_the_end() {
        for yes in [
            r"C:\旅行\a.heic.",
            r"C:\旅行\a.heic ",
            r"C:\旅行.\a.heic",
            r"C:\旅行 \1\a.heic",
            r"C:\...\a.heic",
            r"C:\旅行.\",
            r"\\?\C:\旅行.\a.heic",
            r"\\?\UNC\server\share\a.heic. .",
            "C:/旅行./a.heic",
            "C:\\a.heic.\0",
        ] {
            assert!(ends_badly(&w(yes)), "{yes:?}");
        }
        for no in [
            r"C:\旅行\a.heic",
            r"C:\",
            r"C:\ a\.b\a b.c.heic",
            r"C:\1\..\.\a.heic",
            r"\\?\C:\a.heic",
            r"\\server\share\a.heic",
            // the wide space and full stop of Chinese are letters like any other
            "C:\\旅行。\\a\u{3000}",
            "C:\\a.heic\0",
            "",
        ] {
            assert!(!ends_badly(&w(no)), "{no:?}");
        }
    }

    #[test]
    fn from_260_on_the_shell_gives_up() {
        // counted as Windows does: this sign needs two numbers
        let long = |start: &str, n: usize| {
            let mut v = w(&format!("{start}😀"));
            v.resize(n - 5, 'x' as u16);
            v.extend(w(".heic"));
            v
        };
        assert!(!too_long(&long(r"C:\", 259)) && too_long(&long(r"C:\", 260)));
        // what is in front of it does not count, nor does the zero at the end
        assert!(!too_long(&long(r"\\?\C:\", 263)) && too_long(&long(r"\\?\C:\", 264)));
        let zero = |mut v: Vec<u16>| {
            v.push(0);
            v
        };
        assert!(!too_long(&zero(long(r"C:\", 259))) && too_long(&zero(long(r"C:\", 260))));
        for no in [
            r"\\server\share\",
            r"\\?\UNC\server\share\",
            r"\\?\Volume{1}\",
        ] {
            assert!(!too_long(&long(no, 400)), "{no}");
        }
    }

    #[test]
    fn a_disk_inside_a_folder_is_not_a_drive() {
        assert!(is_drive(&w(r"C:\")) && is_drive(&w("d:\\\0\0\0")));
        for no in [
            r"C:\Photos\",
            r"C:\mnt\disk\",
            r"\\server\share\",
            r"\\?\Volume{1}\",
            "C:",
            "",
        ] {
            assert!(!is_drive(&w(no)), "{no}");
        }
    }
}

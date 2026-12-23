//! For the iOS simulator only: import every pair in Documents/in the way the Mac program does.
#![allow(clippy::unwrap_used)]
#[cfg(target_os = "ios")]
fn main() {
    let dir = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join("Documents/in");
    let mut pairs = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let m = e.path();
        if m.extension().is_some_and(|x| x == "MOV") {
            let p = ["HEIC", "JPG"]
                .map(|x| m.with_extension(x))
                .into_iter()
                .find(|p| p.is_file());
            pairs.push((p.unwrap(), m));
        }
    }
    println!("allowed {}", stillmoves_photos::allowed());
    let list: Vec<_> = pairs.iter().map(|(a, b)| (&**a, &**b)).collect();
    println!("added {} {:?}", list.len(), stillmoves_photos::add(&list));
}
#[cfg(not(target_os = "ios"))]
fn main() {}

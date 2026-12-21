#![forbid(unsafe_code)]
use motion_core::{
    Container, Error, Saved, ToIphone, ToSamsung, inspect_file, inspect_video_file, json,
    remove_leftovers, to_iphone_file, to_samsung_file,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const HELP: &str = "\
stillmoves: motion photos between Samsung and iPhone, without re-encoding

  stillmoves inspect FILE...
  stillmoves to-iphone PHOTO [--still OUT.HEIC] [--video OUT.MOV] [--content-id UUID] [--still-time US]
  stillmoves to-samsung STILL MOVIE [-o OUT.heic] [--allow-mismatch] [--still-time US]
  stillmoves clean FOLDER          delete temporary files that interrupted conversions left there

--json prints one JSON object per line. Existing files are never replaced.
Look at \"dropped\" before deleting an original: it lists what the result does not contain.
\"keep_original\" is true if something on that list cannot be recovered.
Exit code: 0 done, 1 a file failed, 2 wrong usage.
Default outputs, next to the photo: NAME_iphone.HEIC + NAME_iphone.MOV, or NAME_samsung.heic";

struct Args {
    files: Vec<PathBuf>,
    json: bool,
    allow_mismatch: bool,
    still: Option<PathBuf>,
    video: Option<PathBuf>,
    out: Option<PathBuf>,
    content_id: Option<String>,
    still_time_us: Option<u64>,
}

fn parse(list: impl Iterator<Item = OsString>) -> Result<Args, String> {
    let mut a = Args {
        files: Vec::new(),
        json: false,
        allow_mismatch: false,
        still: None,
        video: None,
        out: None,
        content_id: None,
        still_time_us: None,
    };
    let mut list = list;
    let mut plain = false;
    while let Some(x) = list.next() {
        let name = x.to_string_lossy().into_owned();
        if plain || !name.starts_with('-') || name == "-" {
            a.files.push(x.into());
            continue;
        }
        let mut value = || list.next().ok_or(format!("{name} needs a value"));
        match name.as_str() {
            "--" => plain = true,
            "--json" => a.json = true,
            "--allow-mismatch" => a.allow_mismatch = true,
            "--still" => a.still = Some(value()?.into()),
            "--video" => a.video = Some(value()?.into()),
            "-o" | "--out" => a.out = Some(value()?.into()),
            "--content-id" => a.content_id = Some(value()?.to_string_lossy().into_owned()),
            "--still-time" => {
                let v = value()?;
                let v = v.to_string_lossy().parse();
                a.still_time_us = Some(v.map_err(|_| "--still-time takes microseconds")?);
            }
            _ => return Err(format!("unknown option {name}")),
        }
    }
    Ok(a)
}

fn beside(photo: &Path, end: &str) -> PathBuf {
    let mut n = photo.file_stem().unwrap_or_default().to_os_string();
    n.push(end);
    photo.with_file_name(n)
}

fn report(as_json: bool, file: &Path, r: Result<(String, String), Error>) -> bool {
    let name = file.to_string_lossy();
    let ok = r.is_ok();
    match (as_json, r) {
        (true, Ok((_, j))) => println!("{{\"ok\":true,\"file\":{},{j}}}", json::string(&name)),
        (true, Err(e)) => println!(
            "{{\"ok\":false,\"file\":{},\"error\":{}}}",
            json::string(&name),
            json::error(&e)
        ),
        (false, Ok((t, _))) => println!("{name}: {t}"),
        (false, Err(e)) => eprintln!("{name}: {e} [{}]", e.code()),
    }
    ok
}

fn inspect(path: &Path) -> Result<(String, String), Error> {
    let i = inspect_file(path)?;
    if i.container == Container::Movie {
        let v = inspect_video_file(path)?;
        let text = format!(
            "movie, {} ms, identifier {}",
            v.duration_us / 1000,
            v.content_id.as_deref().unwrap_or("none")
        );
        return Ok((text, format!("\"movie\":{}", v.to_json())));
    }
    let mut t = i.kind.name().to_string();
    for m in [&i.make, &i.model].into_iter().flatten() {
        t += &format!(", {m}");
    }
    if let Some(v) = i.video {
        t += &format!(", clip {} bytes at {}", v.length, v.offset);
    }
    if let Some(s) = i.still_time_us {
        t += &format!(", still at {} ms", s / 1000);
    }
    if let Some(c) = &i.content_id {
        t += &format!(", identifier {c}");
    }
    if let Some(e) = &i.issue {
        t += &format!(" ({e}) [{}]", e.code());
    }
    Ok((t, format!("\"photo\":{}", i.to_json())))
}

fn told(s: &Saved, files: &str) -> String {
    let mut t = format!("{} {files}", s.outcome.name().replace('_', " "));
    for d in &s.report.dropped {
        let keep = if d.important {
            ", keep the original"
        } else {
            ""
        };
        t += &format!("\n  not carried over: {} [{}{keep}]", d.detail, d.code);
    }
    for h in &s.report.hints {
        t += &format!("\n  note: {} [{}]", h.detail, h.code);
    }
    t
}

fn to_iphone(a: &Args, photo: &Path) -> Result<(String, String), Error> {
    let jpeg = inspect_file(photo)?.container == Container::Jpeg;
    let end = if jpeg { "_iphone.JPG" } else { "_iphone.HEIC" };
    let still = a.still.clone().unwrap_or_else(|| beside(photo, end));
    let video = a
        .video
        .clone()
        .unwrap_or_else(|| beside(photo, "_iphone.MOV"));
    let o = ToIphone {
        content_id: a.content_id.clone(),
        still_time_us: a.still_time_us,
    };
    let w = to_iphone_file(photo, &still, &video, &o)?;
    let (s, v) = (still.to_string_lossy(), video.to_string_lossy());
    Ok((
        told(&w, &format!("{s} and {v}")),
        format!(
            "\"still\":{},\"video\":{},{}",
            json::string(&s),
            json::string(&v),
            w.json_fields()
        ),
    ))
}

fn to_samsung(a: &Args, still: &Path, video: &Path) -> Result<(String, String), Error> {
    let jpeg = inspect_file(still)?.container == Container::Jpeg;
    let end = if jpeg {
        "_samsung.jpg"
    } else {
        "_samsung.heic"
    };
    let out = a.out.clone().unwrap_or_else(|| beside(still, end));
    let o = ToSamsung {
        allow_mismatch: a.allow_mismatch,
        still_time_us: a.still_time_us,
    };
    let w = to_samsung_file(still, video, &out, &o)?;
    let n = out.to_string_lossy();
    Ok((
        told(&w, &n),
        format!("\"out\":{},{}", json::string(&n), w.json_fields()),
    ))
}

fn main() -> ExitCode {
    let mut list = std::env::args_os().skip(1);
    let command = list.next().unwrap_or_default();
    let command = command.to_string_lossy();
    if matches!(&*command, "" | "-h" | "--help" | "help") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if matches!(&*command, "-V" | "--version") {
        println!("stillmoves {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let usage = |m: &str| {
        eprintln!("{m}\n\n{HELP}");
        ExitCode::from(2)
    };
    let a = match parse(list) {
        Ok(a) => a,
        Err(m) => return usage(&m),
    };
    let ok = match (&*command, a.files.as_slice()) {
        ("inspect", [_, ..]) => {
            // report every file, even after a failure
            let r: Vec<bool> = a
                .files
                .iter()
                .map(|f| report(a.json, f, inspect(f)))
                .collect();
            r.iter().all(|x| *x)
        }
        ("to-iphone", [photo]) => report(a.json, photo, to_iphone(&a, photo)),
        ("to-samsung", [still, video]) => report(a.json, still, to_samsung(&a, still, video)),
        ("clean", [folder]) => {
            // no conversion takes an hour
            let r = remove_leftovers(folder, Duration::from_secs(3600));
            report(
                a.json,
                folder,
                r.map(|n| (format!("deleted {n}"), format!("\"deleted\":{n}"))),
            )
        }
        ("inspect" | "to-iphone" | "to-samsung" | "clean", _) => {
            return usage("wrong number of files");
        }
        _ => return usage("unknown command"),
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

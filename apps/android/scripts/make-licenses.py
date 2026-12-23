#!/usr/bin/env python3
"""Writes app/src/main/assets/licenses.txt: the licence texts of everything compiled into the app. For the Rust crates they are read
from the sources cargo downloaded; `cargo tree` picks only what is built for the two Android targets. Run it where cargo is
(nothing is compiled). It fails, and writes nothing, if any text is missing. Our own notice is the repository's LICENSE."""
import glob, os, re, subprocess, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ours = open(os.path.join(root, "..", "..", "LICENSE")).read().strip()
env = dict(os.environ, PATH=os.path.expanduser("~/.cargo/bin") + ":" + os.environ["PATH"])
tree = subprocess.run(["cargo", "tree", "--locked", "--manifest-path", os.path.join(root, "jni", "Cargo.toml"), "--target", "aarch64-linux-android",
                       "--target", "x86_64-linux-android", "--prefix", "none", "--format", "{p}"], capture_output=True, text=True, env=env, check=True).stdout
pkgs = sorted(set(re.findall(r"^(\S+) v(\S+)", tree, re.M)))
registries = glob.glob(os.path.expanduser("~/.cargo/registry/src/*"))
SEE_APACHE = "(Apache License 2.0: the full text is at the end of this page.)"
apache, out, missing = None, [], []
for name, ver in pkgs:
    if name == "stillmoves-jni":
        continue
    if name in ("motion-core", "motion-ffi"):
        out.append((name, ver, "MIT", ours)); continue
    d = next((p for r in registries for p in [os.path.join(r, f"{name}-{ver}")] if os.path.isdir(p)), None)
    if d is None:
        sys.exit(f"source of {name} {ver} not found; run cargo build first")
    found = re.search(r'^license\s*=\s*"([^"]+)"', open(os.path.join(d, "Cargo.toml")).read(), re.M)
    if not found:
        sys.exit(f"{name} {ver} declares no licence")
    lic = found.group(1)
    texts = []
    for f in sorted(os.listdir(d)):
        if not re.match(r"(?i)(un)?licen[cs]e|copying|copyright|notice", f) or not os.path.isfile(os.path.join(d, f)):
            continue
        t = open(os.path.join(d, f), errors="replace").read().strip()
        if "END OF TERMS AND CONDITIONS" in t and "LLVM Exception" not in t and t.lstrip().startswith("Apache License"):
            apache = apache or t
            texts.append(SEE_APACHE)
        else:
            texts.append(t)
    whole = "\n".join(texts)
    mit = "Permission is hereby granted" in whole
    # a licence offered as a choice is covered by the Apache text; otherwise the crate's own text must be there
    if not (mit or SEE_APACHE in texts):
        if "Apache-2.0" in lic:
            texts.append(SEE_APACHE)
        else:
            missing.append(f"{name} {ver} ({lic})")
    if "Unicode-3.0" in lic and "UNICODE LICENSE" not in whole.upper():
        missing.append(f"{name} {ver} (Unicode-3.0)")
    out.append((name, ver, lic, "\n\n".join(dict.fromkeys(texts))))
# Rust's standard library is part of every one of these libraries; its texts come from the toolchain that builds them.
def toolchain(*args):
    return subprocess.run(["rustc", *args], capture_output=True, text=True, env=env, check=True).stdout.strip()
docs = os.path.join(toolchain("--print", "sysroot"), "share", "doc", "rust", "licenses")
try:
    mit_text = open(os.path.join(docs, "MIT.txt")).read()
    llvm = open(os.path.join(docs, "LLVM-exception.txt")).read().strip()
except OSError as e:
    sys.exit(f"the toolchain's licence texts are missing: {e}")
body = mit_text[mit_text.index("Permission is hereby granted"):].strip()
version = toolchain("--version").split()[1]
out.append(("rust-std", version, "MIT OR Apache-2.0", "Copyright (c) The Rust Project contributors\n\n" + body + "\n\n" + SEE_APACHE))
out.append(("compiler-builtins", version, "MIT AND Apache-2.0 WITH LLVM-exception",
            "Copyright (c) The Rust Project contributors; parts from the LLVM project\n\n" + body + "\n\n" + SEE_APACHE + "\n\n" + llvm))
if apache is None:
    missing.append("the Apache License 2.0 itself")
if missing:
    sys.exit("licence texts missing: " + ", ".join(missing))
with open(os.path.join(root, "app", "src", "main", "assets", "licenses.txt"), "w") as f:
    f.write("Rust crates compiled into libstillmoves_jni.so\n\n")
    for name, ver, lic, text in out:
        f.write(f"==== {name} {ver} ({lic}) ====\n{text}\n\n")
    f.write("==== AndroidX, Jetpack Compose, Kotlin and kotlinx.coroutines (Apache-2.0) ====\n")
    f.write("Copyright The Android Open Source Project; JetBrains s.r.o. and Kotlin contributors.\n" + SEE_APACHE + "\n\n")
    f.write("==== Apache License 2.0 ====\n" + apache + "\n")
print("crates:", len(out))

//! Writes the plugin's Windows resources: the game builds it supports, which FiveM checks before
//! it will load it, and the details a right click on the file shows.
//!
//! They are written here, in the resource compiler's own output format, so that building the
//! plugin needs nothing beyond Rust and a linker.

use std::{env, fs, path::PathBuf, process::Command};

const RT_VERSION: u16 = 16;
const US_ENGLISH: u16 = 0x0409;
const UTF16: u16 = 1200;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=builds.txt");
    if env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }

    let mut res = Res::new();
    let builds = fs::read_to_string("builds.txt").expect("builds.txt is readable");
    for line in builds.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let build = line.parse().expect("builds.txt holds one build per line");
        // asi-five calls FindResource(module, L"FX_ASI_BUILD", MAKEINTRESOURCE(build)), which
        // makes the build the resource's type and FX_ASI_BUILD its name.
        res.add(Id::Number(build), Id::Name("FX_ASI_BUILD"), 0, &[0]);
    }
    res.add(
        Id::Number(RT_VERSION),
        Id::Number(1),
        US_ENGLISH,
        &version_info(),
    );

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let mut linked = out.join("plugin.res");
    fs::write(&linked, res.0).expect("OUT_DIR is writable");

    // Microsoft's linker takes the file as it is. GNU's wants it wrapped in an object first.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let object = out.join("plugin.o");
        let windres = env::var_os("WINDRES").unwrap_or("x86_64-w64-mingw32-windres".into());
        let ok = Command::new(&windres)
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(&linked)
            .arg("-o")
            .arg(&object)
            .status()
            .is_ok_and(|status| status.success());
        assert!(ok, "{} could not convert the resources", windres.display());
        linked = object;
    }
    println!("cargo::rustc-link-arg-cdylib={}", linked.display());
}

/// A resource's type or name.
enum Id {
    Number(u16),
    Name(&'static str),
}

/// A `.res` file being written.
struct Res(Vec<u8>);

impl Res {
    fn new() -> Self {
        let mut res = Self(Vec::new());
        // Every 32-bit .res file starts with an empty entry, which is how it is recognised.
        res.add(Id::Number(0), Id::Number(0), 0, &[]);
        res
    }

    fn add(&mut self, kind: Id, name: Id, language: u16, data: &[u8]) {
        let mut ids = Vec::new();
        for id in [kind, name] {
            match id {
                Id::Number(n) => ids.extend([0xFFFF, n]),
                Id::Name(s) => ids.extend(wide(s)),
            }
        }
        let mut ids = bytes(&ids);
        pad(&mut ids);

        let out = &mut self.0;
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((8 + ids.len() as u32 + 16).to_le_bytes());
        out.extend(ids);
        out.extend([0; 4]); // data version
        out.extend([0; 2]); // memory flags, unused since 16-bit Windows
        out.extend(language.to_le_bytes());
        out.extend([0; 8]); // version and characteristics
        out.extend(data);
        pad(out);
    }
}

/// The `VS_VERSIONINFO` tree.
fn version_info() -> Vec<u8> {
    let part = |name: &str| -> u32 {
        let value = env::var(format!("CARGO_PKG_VERSION_{name}")).expect("cargo sets the version");
        value.parse().expect("the version is numeric")
    };
    let (major, minor, patch) = (part("MAJOR"), part("MINOR"), part("PATCH"));
    let version = format!("{major}.{minor}.{patch}.0");

    let mut fixed = Vec::new();
    for word in [
        0xFEEF_04BD, // signature
        0x0001_0000, // structure version
        major << 16 | minor,
        patch << 16,
        major << 16 | minor,
        patch << 16,
        0x3F,    // which flags are valid
        0,       // none of them set
        0x40004, // Windows NT
        2,       // a DLL
        0,
        0,
        0,
    ] {
        fixed.extend(u32::to_le_bytes(word));
    }

    let strings: Vec<_> = [
        ("CompanyName", "MatiDeZeta"),
        (
            "FileDescription",
            "gtaw-oldhud - draws GTA World's old HUD in FiveM",
        ),
        ("FileVersion", &version),
        ("InternalName", "gtaw-oldhud"),
        (
            "LegalCopyright",
            "Copyright (c) 2026 MatiDeZeta. MIT licensed.",
        ),
        ("OriginalFilename", "gtaw-oldhud.asi"),
        ("ProductName", "gtaw-oldhud"),
        ("ProductVersion", &version),
        (
            "Comments",
            "Source and releases: https://github.com/MatiDeZeta/gtaw-oldhud",
        ),
    ]
    .into_iter()
    .map(|(key, value)| {
        let value = wide(value);
        node(key, 1, value.len(), &bytes(&value), &[])
    })
    .collect();

    let table = node("040904B0", 1, 0, &[], &strings);
    let translation = node("Translation", 0, 4, &bytes(&[US_ENGLISH, UTF16]), &[]);
    node(
        "VS_VERSION_INFO",
        0,
        fixed.len(),
        &fixed,
        &[
            node("StringFileInfo", 1, 0, &[], &[table]),
            node("VarFileInfo", 1, 0, &[], &[translation]),
        ],
    )
}

/// One node of that tree: its length, its value's length, whether that is text, its name, its
/// value and its children, each starting on a four-byte boundary.
fn node(key: &str, text: u16, value_len: usize, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = bytes(&[0, value_len as u16, text]);
    out.extend(bytes(&wide(key)));
    for part in std::iter::once(value).chain(children.iter().map(Vec::as_slice)) {
        if !part.is_empty() {
            pad(&mut out);
            out.extend(part);
        }
    }
    let len = out.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn bytes(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

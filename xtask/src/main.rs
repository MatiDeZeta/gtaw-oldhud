//! Builds `gtaw-oldhud.asi` and checks that FiveM will load what came out.
//!
//! ```text
//! cargo xtask build            build it, copy it here and verify it
//! cargo xtask reproduce        build it again somewhere else and compare the two, byte for byte
//! cargo xtask verify [file]    only verify
//! ```

mod pe;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const PLUGIN: &str = "gtaw-oldhud.asi";

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the workspace");
    let plugin = root.join(PLUGIN);

    let done = match args[..] {
        ["build"] => build(root, &plugin),
        ["reproduce"] => reproduce(root, &plugin),
        ["verify"] => verify(root, &plugin),
        ["verify", file] => verify(root, Path::new(file)),
        _ => Err("usage: cargo xtask build | reproduce | verify [file]".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Releases are linked by Microsoft's linker. Anywhere else this cross-compiles with MinGW, which
/// is for trying a change out and not for shipping: it has no Control Flow Guard.
const TARGET: &str = if cfg!(windows) {
    "x86_64-pc-windows-msvc"
} else {
    "x86_64-pc-windows-gnu"
};

fn compile(root: &Path, target_dir: &Path) -> Result<PathBuf> {
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["build", "--release", "--locked", "--package", "gtaw-oldhud"])
        .args(["--target", TARGET, "--target-dir"])
        .arg(target_dir)
        .status()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if !status.success() {
        return Err("the build failed".into());
    }
    Ok(target_dir
        .join(TARGET)
        .join("release")
        .join("gtaw_oldhud.dll"))
}

fn build(root: &Path, plugin: &Path) -> Result {
    let dll = compile(root, &root.join("target"))?;
    fs::copy(&dll, plugin).map_err(|e| format!("could not write {}: {e}", plugin.display()))?;
    verify(root, plugin)
}

fn reproduce(root: &Path, plugin: &Path) -> Result {
    let first = read(plugin)?;
    let again = root.join("target").join("reproduce");
    // Left over from last time, it would be compared with itself.
    if again.exists() {
        fs::remove_dir_all(&again)
            .map_err(|e| format!("could not clear {}: {e}", again.display()))?;
    }
    let second = read(&compile(root, &again)?)?;
    if first != second {
        let at = first.iter().zip(&second).position(|(a, b)| a != b);
        return Err(format!(
            "the two builds differ: {} and {} bytes, first at {at:?}",
            first.len(),
            second.len()
        ));
    }
    println!("reproducible: two builds, {} identical bytes", first.len());
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))
}

/// The libraries the plugin may import. All of them are part of Windows.
const SYSTEM: [&str; 7] = [
    "kernel32.dll",
    "ntdll.dll",
    "ws2_32.dll",
    "bcryptprimitives.dll",
    "api-ms-win-core-synch-l1-2-0.dll",
    "userenv.dll",
    // The MinGW build's C runtime. It is part of Windows too, and the shipped build has none.
    "msvcrt.dll",
];

fn verify(root: &Path, plugin: &Path) -> Result {
    let data = read(plugin)?;
    let image = pe::Image::parse(&data).ok_or("not a 64-bit Windows image")?;
    println!("{} ({} bytes)", plugin.display(), data.len());

    let mut failed = 0;
    let mut check = |ok: bool, what: &str, detail: String| {
        failed += usize::from(!ok);
        let mark = if ok { "ok  " } else { "FAIL" };
        let detail = if detail.is_empty() {
            detail
        } else {
            format!(": {detail}")
        };
        println!("  {mark} {what}{detail}");
    };

    check(image.is_x64_dll, "a 64-bit x86 DLL", String::new());
    // The loader refuses managed code.
    check(!image.managed, "native code", String::new());
    let exports = image.exports.join(", ");
    check(
        matches!(exports.as_str(), "" | "DllMain"),
        "exports nothing but its entry point",
        exports,
    );
    let foreign: Vec<_> = image
        .imports
        .iter()
        .filter(|name| !SYSTEM.contains(&name.to_ascii_lowercase().as_str()))
        .collect();
    check(
        foreign.is_empty(),
        "imports only from Windows itself",
        if foreign.is_empty() {
            image.imports.join(", ")
        } else {
            format!("{foreign:?}")
        },
    );

    // Microsoft's linker leaves its own mark ahead of the header. Only its builds have these two.
    let msvc = data.windows(4).take(1024).any(|w| w == b"Rich");
    for (bit, name, expected) in [
        (0x0020, "high entropy ASLR", true),
        (0x0040, "ASLR", true),
        (0x0100, "non-executable data", true),
        (0x4000, "Control Flow Guard", msvc),
    ] {
        if expected {
            check(image.flags & bit != 0, name, String::new());
        }
    }
    if msvc {
        check(image.cet, "CET shadow stacks", String::new());
        check(
            image.dependent_load_flags == 0x800,
            "imports resolved from System32 only",
            format!("{:#x}", image.dependent_load_flags),
        );
    }

    // Built anywhere, it has to be the same file, and it should not say who built it.
    let home = root.to_string_lossy();
    check(
        !contains(&data, home.as_bytes()),
        "no path from the machine that built it",
        String::new(),
    );

    let listed = fs::read_to_string(root.join("builds.txt")).map_err(|e| e.to_string())?;
    let mut wanted: Vec<u32> = listed
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    wanted.sort_unstable();
    let mut stamped: Vec<u32> = image
        .resources
        .iter()
        .filter(|(_, name)| *name == pe::Id::Name("FX_ASI_BUILD".into()))
        .filter_map(|(kind, _)| match kind {
            pe::Id::Number(n) => Some(*n),
            pe::Id::Name(_) => None,
        })
        .collect();
    stamped.sort_unstable();
    check(
        !wanted.is_empty() && stamped == wanted,
        "stamped for every game build in builds.txt",
        format!("{stamped:?}"),
    );
    check(
        image
            .resources
            .contains(&(pe::Id::Number(16), pe::Id::Number(1))),
        "version details",
        String::new(),
    );

    match failed {
        0 => Ok(()),
        n => Err(format!("{n} checks failed")),
    }
}

fn contains(data: &[u8], what: &[u8]) -> bool {
    !what.is_empty() && data.windows(what.len()).any(|w| w == what)
}

/// Promises the README makes about the repository itself, kept by the test suite.
#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &str) -> String {
        fs::read_to_string(Path::new("..").join(path)).unwrap()
    }

    #[test]
    fn there_are_no_third_party_crates() {
        // A package that is not part of this workspace has a line saying where it came from.
        let lock = text("Cargo.lock");
        let sources: Vec<_> = lock.lines().filter(|l| l.starts_with("source")).collect();
        assert!(sources.is_empty(), "{sources:?}");
    }

    #[test]
    fn every_action_is_pinned_to_a_commit() {
        let mut seen = 0;
        for file in fs::read_dir("../.github/workflows").unwrap() {
            let path = file.unwrap().path();
            let workflow = fs::read_to_string(&path).unwrap();
            for line in workflow.lines() {
                let Some((_, action)) = line.split_once("uses:") else {
                    continue;
                };
                let (action, version) = action.split_once('#').unwrap_or((action, ""));
                let commit = action
                    .trim()
                    .rsplit_once('@')
                    .map_or("", |(_, commit)| commit);
                assert!(
                    commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
                    "{}: {line}",
                    path.display()
                );
                assert!(version.trim().starts_with('v'), "say which version: {line}");
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn the_version_is_the_same_everywhere() {
        let version = env!("CARGO_PKG_VERSION");
        let changelog = text("CHANGELOG.md");
        let latest = changelog.lines().find(|l| l.starts_with("## ")).unwrap();
        assert_eq!(latest, format!("## v{version}"));
        assert!(text("README.md").contains(&format!("badge/version-{version}-")));
    }
}

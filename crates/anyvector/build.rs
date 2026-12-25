#[allow(dead_code)]
#[path = "../vector-core/version.rs"]
mod version;

fn main() {
    println!("cargo:rerun-if-changed=assets/anyvector.ico");
    // Git says where it keeps its files: a worktree has no `.git` folder and a source archive has no git at all, and
    // cargo rebuilds the program every time when a file it is told to watch is missing.
    for name in ["HEAD", "refs/heads"] {
        if let Some(path) = git(&["rev-parse", "--git-path", name]).filter(|p| std::path::Path::new(p).exists()) {
            println!("cargo:rerun-if-changed={path}");
        }
    }

    // Source ID (About box): the commit the program was built from.
    let source_id = git(&["rev-parse", "--short=10", "HEAD"]).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=ANYVECTOR_SOURCE_ID={source_id}");
    // Release (About box): the month the program was built, e.g. "November 2026".
    println!("cargo:rustc-env=ANYVECTOR_RELEASE={}", release_month());

    // Windows' release program brings the part of the C runtime along that isn't in Windows itself. Otherwise it needs
    // VCRUNTIME140.dll, which a PC without the "Visual C++ Redistributable" doesn't have, and doesn't start.
    let is = |name: &str, value: &str| std::env::var(name).as_deref() == Ok(value);
    if is("CARGO_CFG_TARGET_ENV", "msvc") && is("PROFILE", "release") {
        for arg in ["/NODEFAULTLIB:msvcrt.lib", "/NODEFAULTLIB:vcruntime.lib", "/NODEFAULTLIB:libucrt.lib", "/DEFAULTLIB:libcmt.lib", "/DEFAULTLIB:libvcruntime.lib", "/DEFAULTLIB:ucrt.lib"] {
            println!("cargo:rustc-link-arg-bins={arg}");
        }
    }
    // Groups in groups are drawn and saved one inside the other: as much stack for that as Linux gives (Windows: 1 MB).
    if is("CARGO_CFG_TARGET_ENV", "msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../Cargo.toml");
        println!("cargo:rerun-if-changed=../vector-core/version.rs");
        let toml = std::fs::read_to_string("../../Cargo.toml").expect("the workspace's Cargo.toml");
        let v = version::version_on(&toml, "windows");
        let number = v.split('.').fold(0, |n, part| n << 16 | part.parse::<u64>().unwrap_or(0)) << 16;
        let mut res = winresource::WindowsResource::new();
        res.set_version_info(winresource::VersionInfo::FILEVERSION, number);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, number);
        res.set("FileVersion", &v);
        res.set("ProductVersion", &v);
        res.set_icon("assets/anyvector.ico");
        res.set("ProductName", "AnyVector");
        res.set("FileDescription", "AnyVector - vector graphics editor");
        res.set("CompanyName", "AnyVector Team");
        res.set("LegalCopyright", "Copyright (c) 2026 AnyVector Team");
        if let Err(e) = res.compile() {
            // a release without its icon would look like another program in Explorer
            assert!(std::env::var("PROFILE").as_deref() != Ok("release"), "could not embed the program's icon and version: {e}");
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
}

/// What a git command prints, if it works.
fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// "Month YYYY" of today's date (UTC).
fn release_month() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // civil-from-days (Howard Hinnant)
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("{} {y}", MONTHS[(m - 1) as usize])
}

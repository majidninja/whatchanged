//! Runs the real binary against a small fake system under `--root`, with
//! every source given something to find. This checks the whole path from
//! the command line to the printed timeline, without touching the real
//! machine's logs.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A fresh directory under cargo's per-test scratch space.
fn fresh(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn file(root: &Path, path: &str, contents: impl AsRef<[u8]>) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, contents).unwrap();
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_whatchanged"))
        .arg("--root")
        .arg(root)
        .args(args)
        .env("TZ", "UTC")
        .output()
        .unwrap()
}

const DPKG_LOG: &str = "\
2024-05-01 08:00:01 startup archives unpack
2024-05-01 09:12:30 upgrade mesa:amd64 24.1-1 24.2-1
2024-05-01 09:12:31 status half-configured mesa:amd64 24.2-1
2024-05-01 09:13:02 configure mesa:amd64 24.2-1 <none>
2024-05-02 10:00:00 install htop:amd64 <none> 3.3.0-1
";

const APT_HISTORY: &str = "
Start-Date: 2024-05-01  09:12:20
Commandline: apt upgrade
Requested-By: alice (1000)
Upgrade: mesa:amd64 (24.1-1, 24.2-1)
End-Date: 2024-05-01  09:13:05
";

const PACMAN_LOG: &str = "\
[2024-05-03T09:12:00+0000] [PACMAN] Running 'pacman -Syu'
[2024-05-03T09:12:31+0000] [ALPM] upgraded linux (6.12.4.arch1-1 -> 6.12.5.arch1-1)
[2024-05-03T09:12:40+0000] [ALPM] transaction completed
";

const DNF_LOG: &str = "\
2024-05-04T09:12:30+0000 SUBDEBUG Upgrade: mesa-dri-drivers-24.2-1.fc40.x86_64
2024-05-04T09:12:40+0000 SUBDEBUG Upgraded: mesa-dri-drivers-24.1-3.fc40.x86_64
";

/// A fake machine with something for every source. Log entries are from
/// May 2024; files created here get the current time as their mtime.
fn full_tree(root: &Path) {
    file(root, "var/log/dpkg.log", DPKG_LOG);
    file(root, "var/log/apt/history.log", APT_HISTORY);
    // A compressed rotated log, as logrotate leaves them:
    // "2024-04-02 08:00:00 install oldpkg:amd64 <none> 1.0-1\n" as gzip.
    let old_dpkg: &[u8] = &[
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0x33, 0x32, 0x30, 0x32, 0xd1,
        0x35, 0x00, 0x22, 0x23, 0x05, 0x03, 0x0b, 0x2b, 0x03, 0x03, 0x20, 0x52, 0xc8, 0xcc, 0x2b,
        0x2e, 0x49, 0xcc, 0xc9, 0x51, 0xc8, 0xcf, 0x49, 0x29, 0xc8, 0x4e, 0xb7, 0x4a, 0xcc, 0x4d,
        0x31, 0x33, 0x51, 0xb0, 0xc9, 0xcb, 0xcf, 0x4b, 0xb5, 0x53, 0x30, 0xd4, 0x33, 0xd0, 0x35,
        0xe4, 0x02, 0x00, 0x85, 0x55, 0x97, 0xd5, 0x36, 0x00, 0x00, 0x00,
    ];
    fs::write(root.join("var/log/dpkg.log.2.gz"), old_dpkg).unwrap();
    file(root, "var/log/pacman.log", PACMAN_LOG);
    file(root, "var/log/dnf.rpm.log", DNF_LOG);

    let branch = root.join("var/lib/flatpak/app/org.example.Editor/x86_64/stable");
    fs::create_dir_all(&branch).unwrap();
    symlink("abc123", branch.join("active")).unwrap();
    file(root, "var/lib/snapd/snaps/hello_42.snap", "");

    file(root, "usr/lib/modules/6.12.5-test/modules.dep", "");
    file(root, "boot/vmlinuz-6.12.5-test", "");

    file(root, "etc/pipewire/pipewire.conf", "x");
    file(root, "home/alice/.config/foo/foo.conf", "x");

    file(root, "etc/profile.d/proxy.sh", "export X=1");
    file(root, "home/alice/.bashrc", "alias ll='ls -l'");

    file(root, "etc/systemd/system/backup.service", "[Unit]");
    fs::create_dir_all(root.join("etc/systemd/system/multi-user.target.wants")).unwrap();
    symlink(
        "/etc/systemd/system/backup.service",
        root.join("etc/systemd/system/multi-user.target.wants/backup.service"),
    )
    .unwrap();

    file(root, "etc/crontab", "0 3 * * * root /backup");

    // Boots and a shutdown in May 2024 (see src/sources/boot.rs tests).
    fs::create_dir_all(root.join("var/lib/wtmpdb")).unwrap();
    fs::write(
        root.join("var/lib/wtmpdb/wtmp.db"),
        include_bytes!("data/wtmp.db"),
    )
    .unwrap();
}

#[test]
fn every_source_shows_up() {
    let root = fresh("full");
    full_tree(&root);
    let out = run(&root, &["--since", "2024-01-01"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {stderr}");

    for want in [
        "mesa 24.1-1 -> 24.2-1",
        "(apt upgrade, by alice)",
        "installed oldpkg 1.0-1",
        "htop",
        "(pacman -Syu)",
        "mesa-dri-drivers",
        "org.example.Editor",
        "hello",
        "6.12.5-test",
        "/etc/pipewire/pipewire.conf",
        "foo.conf",
        "/etc/profile.d/proxy.sh",
        ".bashrc",
        "backup.service",
        "/etc/crontab",
        "08:00  boot    booted 6.12.4-test",
        "22:10  boot    shut down",
        "22:11  boot    booted 6.12.5-test",
    ] {
        assert!(stdout.contains(want), "missing {want:?} in:\n{stdout}");
    }
    // Times in the timeline are in $TZ, which we set to UTC.
    assert!(
        stdout.contains("2024-05-01\n  08:00  boot") && stdout.contains("\n  09:12  pkg"),
        "{stdout}"
    );
    // Every kind of event is there.
    for kind in ["pkg", "kernel", "boot", "config", "env", "service", "cron"] {
        let tag = format!("  {kind:<7} ");
        assert!(stdout.contains(&tag), "no {kind} line in:\n{stdout}");
    }
}

#[test]
fn only_and_until_narrow_the_timeline() {
    let root = fresh("narrow");
    full_tree(&root);
    let out = run(
        &root,
        &[
            "--since",
            "2024-05-01",
            "--until",
            "2024-05-02",
            "--only",
            "pkg",
        ],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(stdout.contains("mesa 24.1-1 -> 24.2-1"), "{stdout}");
    for not in ["htop", "pacman", "/etc/crontab", ".bashrc", "hello"] {
        assert!(!stdout.contains(not), "unexpected {not:?} in:\n{stdout}");
    }
}

#[test]
fn empty_root_says_nothing_changed_and_what_it_skipped() {
    let root = fresh("empty");
    let out = run(&root, &["--since", "2024-01-01"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {stderr}");
    assert!(
        stdout.starts_with("Nothing changed since 2024-01-01"),
        "{stdout}"
    );
    assert!(stderr.contains("Skipped:"), "{stderr}");
}

#[test]
fn odd_and_large_logs_do_not_crash() {
    let root = fresh("odd");
    let mut log = Vec::new();
    // Garbage, invalid UTF-8, a very long line, half lines, then one good line.
    log.extend_from_slice(b"\xff\xfe not text at all\n");
    log.extend(std::iter::repeat_n(b'x', 1_000_000));
    log.extend_from_slice(b"\n2024-05-01 09:12\n2024-05-01 99:99:99 upgrade a:amd64 1 2\n");
    for i in 0..50_000 {
        log.extend_from_slice(
            format!("2023-01-01 00:00:00 status installed p{i}:amd64 1\n").as_bytes(),
        );
    }
    log.extend_from_slice(b"2024-05-01 09:12:30 upgrade mesa:amd64 24.1-1 24.2-1\n");
    file(&root, "var/log/dpkg.log", &log);
    file(
        &root,
        "var/log/pacman.log",
        b"[broken\n[2024-13-45T99:00:00+0000] [ALPM] upgraded\n",
    );
    file(
        &root,
        "var/log/apt/history.log",
        "Start-Date: nonsense\nCommandline:\n",
    );

    let out = run(&root, &["--since", "2024-01-01", "--only", "pkg"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("mesa 24.1-1 -> 24.2-1"), "{stdout}");
}

#[test]
fn bad_arguments_exit_2() {
    let root = fresh("args");
    for args in [
        &["--since", "someday"][..],
        &["--only", "nope"],
        &["--since", "2024-05-02", "--until", "2024-05-01"],
        &["--frobnicate"],
    ] {
        let out = run(&root, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("--help"));
    }
    let out = run(&root.join("missing"), &[]);
    assert_eq!(out.status.code(), Some(2));
}

/// A pipe nobody reads from any more, like the one to `head` after it
/// has seen enough lines.
fn closed_pipe() -> std::io::PipeWriter {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    writer
}

#[test]
fn a_closed_pipe_is_not_a_crash() {
    let root = fresh("pipe");
    let full = fresh("pipe-full");
    full_tree(&full);
    // `| head` on a timeline, on the "Nothing changed" line and on --help.
    for (root, args) in [
        (&full, &["--since", "2024-01-01"][..]),
        (&root, &["--since", "2024-01-01"]),
        (&root, &["--help"]),
        (&root, &["--version"]),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_whatchanged"));
        cmd.arg("--root").arg(root).args(args).env("TZ", "UTC");
        let out = cmd.stdout(closed_pipe()).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
        // `2>&1 | head`: the notes go to the closed pipe too.
        cmd.stdout(closed_pipe()).stderr(closed_pipe());
        assert!(cmd.output().unwrap().status.success(), "{args:?}");
    }
    let code = Command::new(env!("CARGO_BIN_EXE_whatchanged"))
        .arg("--frobnicate")
        .stderr(closed_pipe())
        .output()
        .unwrap()
        .status
        .code();
    assert_eq!(code, Some(2));
}

#[test]
fn output_that_cannot_be_written_is_an_error() {
    let full_disk = fs::File::options().write(true).open("/dev/full").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_whatchanged"))
        .arg("--help")
        .stdout(full_disk)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with("whatchanged: can't write the output"),
        "{stderr}"
    );
}

/// Paths on Linux are bytes: a `--root` in Latin-1 must work, and other
/// arguments that aren't UTF-8 are an ordinary usage error, not a panic.
#[test]
fn arguments_that_are_not_utf8() {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::OsStrExt;
    let dir = fresh("not-utf8");
    let root = dir.join(OsStr::from_bytes(b"caf\xe9"));
    file(&root, "var/log/dpkg.log", DPKG_LOG);
    let run = |args: &[OsString]| {
        Command::new(env!("CARGO_BIN_EXE_whatchanged"))
            .args(args)
            .env("TZ", "UTC")
            .output()
            .unwrap()
    };
    let tail = ["--since=2024-05-01", "--only=pkg"].map(OsString::from);
    let mut equals = OsString::from("--root=");
    equals.push(&root);
    for form in [vec!["--root".into(), root.clone().into()], vec![equals]] {
        let out = run(&[&form[..], &tail].concat());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert!(stdout.contains("mesa 24.1-1 -> 24.2-1"), "{out:?}");
    }
    for (bad, message) in [
        (
            &b"--since=\xe9"[..],
            "--since: '\u{fffd}' is not valid UTF-8",
        ),
        (b"caf\xe9", "unknown argument 'caf\u{fffd}'"),
        (b"--caf\xe9=1", "unknown argument '--caf\u{fffd}=1'"),
    ] {
        let out = run(&[OsStr::from_bytes(bad).to_os_string()]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains(message), "{stderr}");
    }
}

/// `--help`, the README and the man page must each mention every option
/// and every source name, so none of them goes stale.
#[test]
fn docs_cover_every_option_and_source() {
    let root = fresh("docs");
    let help = run(&root, &["--help"]);
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = fs::read_to_string(dir.join("README.md")).unwrap();
    // In man pages a dash is written `\-`.
    let man = fs::read_to_string(dir.join("doc/whatchanged.1"))
        .unwrap()
        .replace("\\-", "-")
        .replace("\\fR", "")
        .replace("\\fB", "");
    let words = [
        "--since",
        "--until",
        "--only",
        "--root",
        "--help",
        "--version",
        "-s",
        "-u",
        "pkg",
        "flatpak",
        "snap",
        "kernel",
        "boot",
        "config",
        "shell",
        "env",
        "service",
        "cron",
        "yesterday",
        "30m",
        "1w",
    ];
    for (name, text) in [
        ("--help", &help),
        ("README.md", &readme),
        ("man page", &man),
    ] {
        for word in words {
            assert!(text.contains(word), "{name} doesn't mention {word}");
        }
    }
    // The man page carries the version in its header.
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        man.contains(&format!("whatchanged {version}")),
        "man page version"
    );
}

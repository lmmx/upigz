//! The `upigz` command.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// A directory of this test's own, removed at its end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("upigz-cli-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(miniz_oxide::deflate::compress_to_vec(raw, 6));
    gz.extend(crc32fast::hash(raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

fn upigz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_upigz"))
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn raw() -> Vec<u8> {
    (0..400_000u32)
        .flat_map(|i| format!("{}\n", i.wrapping_mul(2_654_435_761)).into_bytes())
        .collect()
}

#[test]
fn files_go_to_stdout_one_after_another() {
    let (dir, raw) = (Dir::new("stdout"), raw());
    let (a, b) = (
        dir.file("a.gz", &gzip(&raw)),
        dir.file("b.gz", &gzip(b"b\n")),
    );
    let want = [&raw[..], b"b\n"].concat();
    for options in [&[][..], &["-dck"], &["-p", "3"], &["-p3", "--chunk-kib=64"]] {
        let o = upigz().args(options).args([&a, &b]).output().unwrap();
        assert!(o.status.success() && o.stdout == want, "{options:?}");
        assert_eq!(stderr(&o), "");
    }
    assert!(a.exists() && b.exists());
}

#[test]
fn stdin_is_read_without_a_file() {
    for args in [&[][..], &["-"]] {
        let mut child = upigz()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&gzip(b"hello\n"))
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(o.status.success() && o.stdout == b"hello\n");
    }
}

#[test]
fn an_output_file_is_new_unless_forced() {
    let dir = Dir::new("output");
    let gz = dir.file("a.gz", &gzip(b"hello\n"));
    let out = dir.0.join("a");
    let run = |extra: &[&str]| {
        let mut c = upigz();
        c.arg(&gz).arg("-o").arg(&out).args(extra);
        c.output().unwrap()
    };
    assert!(run(&[]).status.success());
    assert_eq!(std::fs::read(&out).unwrap(), b"hello\n");
    std::fs::write(&out, "mine").unwrap();
    assert_eq!(run(&[]).status.code(), Some(1));
    assert_eq!(std::fs::read(&out).unwrap(), b"mine");
    assert!(run(&["-f"]).status.success());
    assert_eq!(std::fs::read(&out).unwrap(), b"hello\n");
}

#[test]
fn a_failed_decode_leaves_no_new_file_and_forcing_spares_the_input() {
    let dir = Dir::new("failed");
    let whole = gzip(&raw());
    let bad = dir.file("bad.gz", &whole[..whole.len() - 9]);
    let out = dir.0.join("out");
    let o = upigz().arg(&bad).arg("-o").arg(&out).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains("bad.gz: invalid gzip data"),
        "{}",
        stderr(&o)
    );
    assert!(!out.exists());

    let good = dir.file("good.gz", &whole);
    let o = upigz()
        .arg("-f")
        .arg(&good)
        .arg("-o")
        .arg(&good)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(std::fs::read(&good).unwrap() == whole);
}

#[test]
fn testing_writes_nothing() {
    let dir = Dir::new("test");
    let good = dir.file("good.gz", &gzip(b"hello\n"));
    let bad = dir.file("bad.gz", b"hello, this is not gzip\n");
    let o = upigz().arg("-t").arg(&good).output().unwrap();
    assert!(o.status.success() && o.stdout.is_empty());
    let o = upigz().arg("-t").args([&good, &bad]).output().unwrap();
    assert!(o.status.code() == Some(1) && o.stdout.is_empty());
    assert!(stderr(&o).contains("bad.gz"));
}

#[test]
fn help_version_and_misuse() {
    let o = upigz().arg("--version").output().unwrap();
    assert!(o.status.success());
    assert_eq!(
        o.stdout,
        format!("upigz {}\n", env!("CARGO_PKG_VERSION")).into_bytes()
    );
    let o = upigz().arg("-h").output().unwrap();
    assert!(o.status.success() && o.stdout.starts_with(b"Decompress"));
    for args in [
        &["--nope"][..],
        &["-z"],
        &["-p"],
        &["-p", "0"],
        &["-p", "many"],
        &["--force=1"],
        &["-t", "-o", "x"],
    ] {
        let o = upigz().args(args).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty() && !o.stderr.is_empty());
    }
}

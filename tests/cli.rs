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

/// -f replaces a file only by a complete one, and never an input, by whatever name it is given
#[test]
fn forcing_loses_nothing() {
    let dir = Dir::new("force");
    let whole = gzip(b"hello\n");
    let gz = dir.file("a.gz", &whole);
    let bad = dir.file("bad.gz", &whole[..whole.len() - 9]);
    let out = dir.file("out", b"mine");
    for input in [&bad, &dir.0.join("absent.gz")] {
        let mut c = upigz();
        let o = c.arg("-fo").arg(&out).arg(input).output().unwrap();
        assert_eq!(o.status.code(), Some(1));
        assert_eq!(std::fs::read(&out).unwrap(), b"mine");
    }
    let link = dir.0.join("hard.gz");
    std::fs::hard_link(&gz, &link).unwrap();
    let mut c = upigz();
    c.arg("-fo").arg(&link).arg(&gz).output().unwrap();
    assert!(std::fs::read(&gz).unwrap() == whole);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(std::fs::read(&link).unwrap() == whole);
        for path in [&gz, &link] {
            let mut c = upigz();
            c.stdin(std::fs::File::open(&gz).unwrap());
            let o = c.arg("-fo").arg(path).output().unwrap();
            assert_eq!(o.status.code(), Some(1));
            assert!(std::fs::read(&gz).unwrap() == whole);
        }
        // A link stays a link, and the file it names keeps its permissions
        let soft = dir.0.join("soft");
        std::os::unix::fs::symlink(&out, &soft).unwrap();
        std::fs::set_permissions(&out, PermissionsExt::from_mode(0o600)).unwrap();
        let mut c = upigz();
        assert!(c.arg("-fo").arg(&soft).arg(&gz).status().unwrap().success());
        assert!(soft.is_symlink());
        assert_eq!(std::fs::read(&out).unwrap(), b"hello\n");
        assert_eq!(out.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        let mut c = upigz();
        let o = c.args(["-fo", "/dev/null"]).arg(&gz).output().unwrap();
        assert!(o.status.success(), "{}", stderr(&o));
    }
    // Nothing else is left behind
    let names = std::fs::read_dir(&dir.0).unwrap();
    let left = names.filter(|n| {
        let name = n.as_ref().unwrap().file_name();
        name.to_string_lossy().contains(".upigz-")
    });
    assert_eq!(left.count(), 0);
}

#[cfg(unix)]
#[test]
fn fifo_input_and_broken_pipe_stdout() {
    use std::io::Read;
    let dir = Dir::new("pipe");
    let data = raw();
    let gz_bytes = gzip(&data);
    let gz = dir.file("big.gz", &gz_bytes);

    // Named FIFO input falls back safely without positional reads.
    let fifo = dir.0.join("in.fifo");
    let mk = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(mk.success());
    let child = upigz()
        .args(["-p", "4"])
        .arg(&fifo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let writer = std::thread::spawn(move || {
        let mut f = std::fs::File::create(&fifo).unwrap();
        f.write_all(&gz_bytes).unwrap();
    });
    let o = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(o.status.success() && stderr(&o).is_empty() && o.stdout == data);

    // BrokenPipe on stdout exits with status 1 and writes nothing to stderr.
    let mut child = upigz()
        .args(["-p", "4", "--chunk-kib", "16"])
        .arg(&gz)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = child.stdout.take().unwrap();
    let mut head = [0u8; 4096];
    out.read_exact(&mut head).unwrap();
    drop(out);
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).is_empty(), "{}", stderr(&o));
    assert_eq!(&head[..], &data[..4096]);
}

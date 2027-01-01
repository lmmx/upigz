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

fn member_raw(body: &[u8], raw: &[u8]) -> Vec<u8> {
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    gz.extend_from_slice(body);
    gz.extend_from_slice(&crc32fast::hash(raw).to_le_bytes());
    gz.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    gz
}

fn add_stored_block(body: &mut Vec<u8>, data: &[u8], bfinal: bool) {
    assert!(data.len() <= 65_535);
    body.push(u8::from(bfinal));
    let n = data.len() as u16;
    body.extend_from_slice(&n.to_le_bytes());
    body.extend_from_slice(&(!n).to_le_bytes());
    body.extend_from_slice(data);
}

#[test]
fn bounded_file_input_handles_long_blocks_stored_boundaries_and_concat_members() {
    use upigz::{Decoder, Input};
    let dir = Dir::new("bounded");

    // 1. Small member + >2 MiB single fixed-Huffman block (previously wrote wrong/partial output).
    let mut fixed_raw = vec![0u8; 2_200_000];
    let mut x = 0x1357_9bdfu32;
    for b in &mut fixed_raw {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *b = (x >> 24) as u8;
    }
    let mut body = Vec::new();
    let (mut bb, mut bc) = (3u64, 3u32); // BFINAL=1, BTYPE=01 (fixed)
    for &b in &fixed_raw {
        let (code, n) = if b < 144 {
            (0x30u32 + b as u32, 8)
        } else {
            (0x190u32 + (b - 144) as u32, 9)
        };
        let rev = code.reverse_bits() >> (32 - n);
        bb |= (rev as u64) << bc;
        bc += n;
        while bc >= 8 {
            body.push(bb as u8);
            bb >>= 8;
            bc -= 8;
        }
    }
    bc += 7; // EOB symbol 256 (0000000)
    while bc > 0 {
        body.push(bb as u8);
        bb >>= 8;
        bc = bc.saturating_sub(8);
    }
    let mut long_gz = gzip(b"hi\n");
    long_gz.extend(member_raw(&body, &fixed_raw));
    long_gz.extend(gzip(b"tail\n"));
    let long_path = dir.file("long.gz", &long_gz);
    let long_want = [b"hi\n".as_slice(), &fixed_raw, b"tail\n"].concat();

    for t in [1, 2, 4, 10] {
        let mut out = Vec::new();
        let n = Decoder::new()
            .threads(t)
            .decode_file_to(&long_path, &mut out)
            .unwrap();
        assert_eq!(n as usize, long_want.len(), "t={t}");
        assert!(out == long_want, "long fixed block mismatch t={t}");
    }

    // 2. Stored block spanning 256 KiB + 64 KiB boundary (previously read zeroed PAD bytes).
    let mut st_raw = Vec::new();
    let mut st_body = Vec::new();
    let rng_block = |len: usize, seed: &mut u32| -> Vec<u8> {
        (0..len)
            .map(|_| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (*seed >> 24) as u8
            })
            .collect()
    };
    for _ in 0..3 {
        let blk = rng_block(65_535, &mut x);
        add_stored_block(&mut st_body, &blk, false);
        st_raw.extend_from_slice(&blk);
    }
    let pad_blk = rng_block(65_518, &mut x);
    add_stored_block(&mut st_body, &pad_blk, false);
    st_raw.extend_from_slice(&pad_blk);
    assert_eq!(10 + st_body.len(), 262_153);
    let crossing = vec![0xABu8; 65_535];
    add_stored_block(&mut st_body, &crossing, false);
    st_raw.extend_from_slice(&crossing);
    for _ in 0..24 {
        let blk = rng_block(65_535, &mut x);
        add_stored_block(&mut st_body, &blk, false);
        st_raw.extend_from_slice(&blk);
    }
    add_stored_block(&mut st_body, b"END!", true);
    st_raw.extend_from_slice(b"END!");
    let st_gz = member_raw(&st_body, &st_raw);
    let st_path = dir.file("stored.gz", &st_gz);
    for (t, c) in [(2, 256 << 10), (4, 256 << 10), (10, 0), (4, 64 << 10)] {
        let mut out = Vec::new();
        let n = Decoder::new()
            .threads(t)
            .chunk_size(c)
            .decode_file_to(&st_path, &mut out)
            .unwrap();
        assert_eq!(n as usize, st_raw.len(), "t={t} c={c}");
        assert!(out == st_raw, "stored boundary mismatch t={t} c={c}");
    }

    // 3. Concatenated BGZF-size members and malformed parity.
    let mut bgzf = Vec::new();
    let mut bgzf_want = Vec::new();
    for i in 0..40u32 {
        let part: Vec<u8> = (0..40_000usize)
            .map(|j| ((j as u32 + i) % 251) as u8)
            .collect();
        bgzf.extend(gzip(&part));
        bgzf_want.extend_from_slice(&part);
    }
    let bgzf_path = dir.file("bgzf.gz", &bgzf);
    let mut out = Vec::new();
    assert_eq!(
        Decoder::new()
            .threads(4)
            .decode_file_to(&bgzf_path, &mut out)
            .unwrap() as usize,
        bgzf_want.len()
    );
    assert!(out == bgzf_want);

    let mut bad = bgzf.clone();
    let last = bad.len() - 8;
    bad[last] ^= 0xff;
    let bad_path = dir.file("bad.gz", &bad);
    let mem_err = Decoder::new()
        .threads(4)
        .decode_to(&Input::from(bad.as_slice()), std::io::sink())
        .unwrap_err();
    let file_err = Decoder::new()
        .threads(4)
        .decode_file_to(&bad_path, std::io::sink())
        .unwrap_err();
    assert_eq!(mem_err.to_string(), file_err.to_string());
}

#[test]
fn decode_file_to_recovers_after_writer_failure() {
    use std::io;
    use upigz::{Decoder, Error};

    struct FailAfter {
        left: usize,
    }
    impl Write for FailAfter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.left == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "custom fail"));
            }
            let n = buf.len().min(self.left);
            self.left -= n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let dir = Dir::new("writer_recovery");
    let data = raw();
    let gz = gzip(&data);
    let path = dir.file("big.gz", &gz);
    let mut dec = Decoder::new().threads(4).chunk_size(64 << 10);

    let err = dec
        .decode_file_to(&path, FailAfter { left: 4096 })
        .unwrap_err();
    match err {
        Error::Io(e) => assert_eq!(e.kind(), io::ErrorKind::WriteZero, "{e}"),
        other => panic!("expected Error::Io(WriteZero), got {other:?}"),
    }

    let mut out = Vec::new();
    let n = dec.decode_file_to(&path, &mut out).unwrap();
    assert_eq!(n as usize, data.len());
    assert!(out == data);
}

#[cfg(unix)]
#[test]
fn fifo_input_is_decoded_without_seeking() {
    let dir = Dir::new("fifo");
    let fifo = dir.0.join("in.fifo");
    let status = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(status.success());
    let data = raw();
    let gz = gzip(&data);
    let child = upigz()
        .args(["-p", "4"])
        .arg(&fifo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::fs::write(&fifo, &gz).unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(o.stdout == data);
}

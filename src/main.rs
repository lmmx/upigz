//! The `upigz` command: decompress gzip files to stdout or to a file.

use std::ffi::OsString;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use upigz::{Decoder, Error, Input};

const HELP: &str = "\
Decompress gzip files in parallel

Usage: upigz [OPTIONS] [FILE]...

With no FILE, or when FILE is -, read standard input. The output goes to standard
output, one file after another, and no input file is changed or removed.

Options:
  -o, --output PATH     write to PATH, which must not exist yet
  -f, --force           with -o, replace PATH, once the output is complete
  -t, --test            check the files and write nothing
  -p, --threads N       threads to decode on (default: one for each CPU)
      --chunk-kib N     compressed KiB for each thread at a time (default: automatic)
  -h, --help            print this
  -V, --version         print the version

Options -c, -d and -k are accepted and change nothing.
";

struct Args {
    files: Vec<OsString>,
    output: Option<OsString>,
    force: bool,
    test: bool,
    threads: usize,
    chunk_kib: usize,
}

enum Parsed {
    Run(Args),
    Print(String),
}

fn number(name: &str, v: &OsString) -> Result<usize, String> {
    match v.to_str().and_then(|v| v.parse().ok()) {
        Some(n) if n > 0 => Ok(n),
        _ => Err(format!(
            "{name} takes a whole number from 1 up, not {}",
            v.to_string_lossy()
        )),
    }
}

fn parse(mut argv: impl Iterator<Item = OsString>) -> Result<Parsed, String> {
    let mut a = Args {
        files: Vec::new(),
        output: None,
        force: false,
        test: false,
        threads: 0,
        chunk_kib: 0,
    };
    let mut options = true;
    while let Some(arg) = argv.next() {
        let text = arg.to_str().unwrap_or("");
        // (a name that isn't UTF-8 is a file, unless it looks like an option)
        if !options || arg == "-" || !arg.as_encoded_bytes().starts_with(b"-") {
            a.files.push(arg);
            continue;
        }
        if text == "--" {
            options = false;
            continue;
        }
        // --name=value, -pN and -tc are --name value, -p N and -t -c
        let (name, mut inline) = match text.strip_prefix("--") {
            Some(long) => match long.split_once('=') {
                Some((name, v)) => (format!("--{name}"), Some(OsString::from(v))),
                None => (text.to_string(), None),
            },
            None => (text.to_string(), None),
        };
        let mut names = vec![name.clone()];
        if !name.starts_with("--") && name.len() > 2 {
            names.clear();
            for (i, c) in name.char_indices().skip(1) {
                names.push(format!("-{c}"));
                let rest = &name[i + c.len_utf8()..];
                if matches!(c, 'p' | 'o') && !rest.is_empty() {
                    inline = Some(OsString::from(rest));
                    break;
                }
            }
        }
        for name in names {
            let mut value = || {
                inline
                    .take()
                    .or_else(|| argv.next())
                    .ok_or_else(|| format!("{name} needs a value"))
            };
            match name.as_str() {
                "-o" | "--output" => a.output = Some(value()?),
                "-p" | "--threads" => a.threads = number(&name, &value()?)?,
                "--chunk-kib" => a.chunk_kib = number(&name, &value()?)?,
                "-f" | "--force" => a.force = true,
                "-t" | "--test" => a.test = true,
                "-c" | "--stdout" | "-d" | "--decompress" | "-k" | "--keep" => {}
                "-h" | "--help" => return Ok(Parsed::Print(HELP.into())),
                "-V" | "--version" => {
                    return Ok(Parsed::Print(format!(
                        "upigz {}\n",
                        env!("CARGO_PKG_VERSION")
                    )))
                }
                _ => return Err(format!("unknown option {}", arg.to_string_lossy())),
            }
        }
        if inline.is_some() {
            return Err(format!("{name} takes no value"));
        }
    }
    if a.test && a.output.is_some() {
        return Err("-t writes nothing, so it can't be used with -o".into());
    }
    if a.chunk_kib > usize::MAX >> 10 {
        return Err("--chunk-kib is too large".into());
    }
    if a.files.is_empty() {
        a.files.push("-".into());
    }
    Ok(Parsed::Run(a))
}

/// Decode standard input, using the direct file path when stdin is a regular file.
fn decode_stdin(decoder: &mut Decoder, out: &mut dyn Write) -> Result<u64, Error> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        if let Ok(fd) = io::stdin().as_fd().try_clone_to_owned() {
            let file = File::from(fd);
            if file.metadata().is_ok_and(|m| m.is_file()) {
                return decoder.decode_from_file(file, out);
            }
        }
    }
    let input = Input::read(io::stdin().lock())?;
    decoder.decode_to(&input, out)
}

/// Decode every file to `out`. The error names the file it is about.
fn decode(a: &Args, out: &mut dyn Write) -> Result<(), (String, Error)> {
    let mut decoder = Decoder::new()
        .threads(a.threads)
        .chunk_size(a.chunk_kib << 10);
    for file in &a.files {
        let (name, res) = if file == "-" {
            (
                std::borrow::Cow::Borrowed("standard input"),
                decode_stdin(&mut decoder, &mut *out),
            )
        } else {
            (
                file.to_string_lossy(),
                decoder.decode_file_to(file, &mut *out),
            )
        };
        res.map_err(|e| (name.into_owned(), e))?;
    }
    Ok(())
}

/// Standard output without `Stdout`'s line buffer, which would search every chunk for a newline.
#[cfg(unix)]
fn stdout() -> io::Result<Box<dyn Write>> {
    use std::os::fd::AsFd;
    let fd = io::stdout().as_fd().try_clone_to_owned()?;
    Ok(Box::new(std::fs::File::from(fd)))
}

#[cfg(not(unix))]
fn stdout() -> io::Result<Box<dyn Write>> {
    Ok(Box::new(io::stdout().lock()))
}

fn run(a: &Args) -> Result<(), (String, Error)> {
    if a.test {
        return decode(a, &mut io::sink());
    }
    let Some(path) = &a.output else {
        let named = |e: io::Error| ("standard output".to_string(), Error::Io(e));
        let mut out = stdout().map_err(named)?;
        decode(a, &mut out)?;
        return out.flush().map_err(named);
    };
    let named = |e: io::Error| (path.to_string_lossy().into_owned(), Error::Io(e));
    let old = match std::fs::metadata(path) {
        Ok(old) if a.force => old,
        // Nothing to replace. (Without -f, `create_new` refuses a file that is there.)
        _ => {
            let out = create_new(path.as_ref()).map_err(named)?;
            return decode_whole(a, out, path.as_ref());
        }
    };
    if a.files.iter().any(|f| is_input(f, path, &old)) {
        let e = io::Error::new(io::ErrorKind::InvalidInput, "is also an input file");
        return Err(named(e));
    }
    if !old.is_file() {
        // A device or a pipe is written to, not replaced
        let mut out = OpenOptions::new().write(true).open(path).map_err(named)?;
        return decode(a, &mut out);
    }
    // The old file stays as it is until the new one, beside it, is complete. (A symbolic link stays
    // a link: what it names is replaced.)
    let path = std::fs::canonicalize(path).map_err(named)?;
    let mut new = path.clone().into_os_string();
    new.push(format!(".upigz-{}", std::process::id()));
    let new = PathBuf::from(new);
    let out = create_new(&new).map_err(named)?;
    // (from the start, so that a private file's new contents are never public)
    let kept = std::fs::set_permissions(&new, old.permissions());
    decode_whole(a, out, &new)?;
    kept.and_then(|()| std::fs::rename(&new, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&new);
            named(e)
        })
}

fn create_new(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Decode to the new file `out`, at `path`, and remove it if that fails.
fn decode_whole(a: &Args, mut out: File, path: &Path) -> Result<(), (String, Error)> {
    let done = decode(a, &mut out);
    if done.is_err() {
        drop(out);
        let _ = std::fs::remove_file(path);
    }
    done
}

/// Is the input `file` the file that is at `path`, by whatever name? Standard input can be told only
/// on Unix.
fn is_input(file: &OsString, path: &OsString, at_path: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::{fd::AsFd, unix::fs::MetadataExt};
        let input = if file == "-" {
            let stdin = io::stdin().as_fd().try_clone_to_owned();
            stdin.and_then(|fd| File::from(fd).metadata())
        } else {
            std::fs::metadata(file)
        };
        let _ = path;
        at_path.is_file()
            && input.is_ok_and(|i| (i.dev(), i.ino()) == (at_path.dev(), at_path.ino()))
    }
    #[cfg(not(unix))]
    {
        let named = |p| std::fs::canonicalize(p).ok();
        at_path.is_file() && file != "-" && named(file).is_some_and(|f| Some(f) == named(path))
    }
}

fn main() -> ExitCode {
    let args = match parse(std::env::args_os().skip(1)) {
        Ok(Parsed::Run(args)) => args,
        Ok(Parsed::Print(text)) => {
            return match io::stdout().write_all(text.as_bytes()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        Err(e) => {
            eprintln!("upigz: {e}\nTry upigz --help");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        // Whatever was reading the output has seen enough
        Err((_, Error::Io(e))) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::FAILURE,
        Err((name, e)) => {
            eprintln!("upigz: {name}: {e}");
            ExitCode::FAILURE
        }
    }
}

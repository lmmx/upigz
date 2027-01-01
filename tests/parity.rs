//! The public API against an independent decoder (miniz_oxide, with the CRC-32 and ISIZE checked here), on
//! valid and on damaged input.
//!
//!   cargo test
//!   UPIGZ_CASES=4000 UPIGZ_SEED=7 cargo test --profile checked random_input
//!
//! A decoder that hangs fails the test: a watchdog ends the process after a minute without progress.

use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use upigz::{Decoder, Error, Input};

const THREADS: [usize; 6] = [1, 2, 3, 4, 10, 20];

static PROGRESS: AtomicU64 = AtomicU64::new(0);

fn watchdog() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            let mut last = u64::MAX;
            loop {
                let now = PROGRESS.load(Ordering::Relaxed);
                if now == last {
                    eprintln!("HANG: no decode finished in a minute");
                    std::process::abort();
                }
                last = now;
                std::thread::sleep(Duration::from_secs(60));
            }
        });
    });
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

fn text(r: &mut Rng, n: usize) -> Vec<u8> {
    let words = [
        "entity",
        "label",
        "\"value\":",
        "Q42",
        "en-gb",
        "claims",
        "0123",
        "\n",
        ", ",
        "{",
        "}",
    ];
    let mut v = Vec::with_capacity(n + 16);
    while v.len() < n {
        v.extend_from_slice(words[r.below(words.len())].as_bytes());
        if r.below(4) == 0 {
            v.extend_from_slice(r.next().to_string().as_bytes());
        }
    }
    v.truncate(n);
    v
}

const FAKE: [u8; 21] = [
    0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, // a gzip header
    0, 4, 0, 0xfb, 0xff, b'd', b'a', b't', b'a', // a stored block
    1, 0,
];

/// Bytes of one kind or several: text, noise, runs, and noise holding false gzip headers.
fn payload(r: &mut Rng, n: usize) -> Vec<u8> {
    let mut v = Vec::new();
    while v.len() < n {
        let k = (1 + r.below(n / 2 + 1)).min(n - v.len());
        match r.below(5) {
            0 | 1 => v.extend(text(r, k)),
            2 => v.extend(r.bytes(k)),
            3 => {
                let period = 1 + r.below(9);
                let base = r.bytes(period);
                v.extend((0..k).map(|i| base[i % period]));
            }
            _ => {
                let at = v.len();
                v.extend(r.bytes(k));
                for i in (at..(at + k).saturating_sub(FAKE.len())).step_by(1500) {
                    v[i..i + FAKE.len()].copy_from_slice(&FAKE);
                }
            }
        }
    }
    v
}

fn member(raw: &[u8], level: u8) -> Vec<u8> {
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(compress_to_vec(raw, level));
    gz.extend(crc32fast::hash(raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

/// What a correct decoder makes of `gz` (plain 10-byte headers, as `member` writes them).
fn oracle(gz: &[u8]) -> Result<Vec<u8>, ()> {
    let mut out = Vec::new();
    let mut p = 0;
    if gz.is_empty() {
        return Err(());
    }
    while p < gz.len() {
        if gz.len() < p + 18 || gz[p..p + 4] != [0x1f, 0x8b, 8, 0] {
            return Err(());
        }
        p += 10;
        let base = out.len();
        let mut room = 1 << 20;
        let (used, n) = loop {
            let mut d = DecompressorOxide::new();
            out.resize(base + room, 0);
            let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
            let (st, used, n) = decompress(&mut d, &gz[p..], &mut out[base..], 0, flags);
            match st {
                TINFLStatus::Done => break (used, n),
                TINFLStatus::HasMoreOutput => room *= 4,
                _ => return Err(()),
            }
        };
        out.truncate(base + n);
        p += used;
        let Some(t) = gz.get(p..p + 8) else {
            return Err(());
        };
        let crc = u32::from_le_bytes(t[..4].try_into().unwrap());
        let len = u32::from_le_bytes(t[4..].try_into().unwrap());
        if crc != crc32fast::hash(&out[base..]) || len != n as u32 {
            return Err(());
        }
        p += 8;
    }
    Ok(out)
}

type Got = Result<Vec<u8>, String>;

/// One decode, in memory if `fresh`, or to a writer. A panic is an `Err` whose text is PANIC.
fn decode(fresh: bool, gz: &[u8], threads: usize, chunk: usize, with: &mut Decoder) -> Got {
    let input = Input::from(gz);
    assert_eq!(input.as_bytes(), gz);
    let set = std::mem::take(with).threads(threads).chunk_size(chunk);
    *with = set;
    let r = catch_unwind(AssertUnwindSafe(|| {
        if fresh {
            return with.decode(&input);
        }
        let mut out = Vec::new();
        let n = with.decode_to(&input, &mut out)?;
        assert_eq!(out.len() as u64, n);
        Ok(out)
    }));
    PROGRESS.fetch_add(1, Ordering::Relaxed);
    match r {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(Error::Invalid(e))) => Err(e.to_string()),
        Ok(Err(e)) => panic!("not an error of the input: {e}"),
        Err(_) => Err("PANIC".to_string()),
    }
}

/// At every thread count and in both modes: exact, or an error where the oracle says so.
fn check(what: &str, gz: &[u8], chunk: usize, with: &mut Decoder) -> bool {
    let want = oracle(gz);
    for t in THREADS {
        for fresh in [true, false] {
            let got = decode(fresh, gz, t, chunk, with);
            let at = format!("{what}, {t} threads, chunk {chunk}, fresh {fresh}");
            match (&want, &got) {
                (Ok(w), Ok(g)) => assert!(w == g, "{at}: wrong output"),
                (Err(()), Err(e)) => assert!(e != "PANIC", "{at}: a panic, not an error"),
                (Ok(_), Err(e)) => panic!("{at}: refused valid input: {e}"),
                (Err(()), Ok(_)) => panic!("{at}: accepted damaged input"),
            }
        }
    }
    want.is_ok()
}

fn cases() -> Vec<(&'static str, Vec<u8>)> {
    let mut r = Rng(0x5eed_0006);
    let noise = r.bytes(700_000);
    let words = text(&mut r, 1_500_000);
    let mut both = noise.clone();
    both.extend_from_slice(&words);
    let mut faked = r.bytes(400_000);
    for i in (0..faked.len() - FAKE.len()).step_by(4096) {
        faked[i..i + FAKE.len()].copy_from_slice(&FAKE);
    }
    let mut many = Vec::new();
    for i in 0..100 {
        let n = [0, 1, 17, 65_536, 1024, 49_152, 131_072][i % 7];
        let raw = payload(&mut r, n);
        many.extend(member(&raw, [6, 1, 0, 0, 1, 6, 9][i % 7]));
    }
    let mut large = member(b"", 6);
    for (level, n) in [(6, 600_000), (0, 300_000), (1, 500_000), (6, 1)] {
        large.extend(member(&payload(&mut r, n), level));
    }
    vec![
        ("stored", member(&noise, 0)),
        ("text", member(&words, 6)),
        ("text at level 1", member(&words, 1)),
        ("noise then text", member(&both, 6)),
        ("false gzip headers, stored", member(&faked, 0)),
        ("false gzip headers, level 6", member(&faked, 6)),
        ("a hundred members", many),
        ("large members", large),
        ("an empty member", member(b"", 6)),
    ]
}

#[test]
fn valid_input_is_exact() {
    watchdog();
    let mut decoder = Decoder::new();
    for (what, gz) in cases() {
        for chunk in [0, 16_384, 65_536, 262_144, 1 << 20] {
            assert!(
                check(what, &gz, chunk, &mut decoder),
                "{what}: the oracle refused it"
            );
        }
    }
}

#[test]
fn every_kind_of_damage_is_an_error() {
    watchdog();
    let mut decoder = Decoder::new();
    let mut damaged = 0;
    for (what, gz) in cases() {
        let n = gz.len();
        let mut bad: Vec<(String, Vec<u8>)> = Vec::new();
        for cut in [1, 4, 7, 8, 9, n / 3, n / 2, n - 11, n - 1] {
            if cut < n {
                bad.push((format!("{what}, cut by {cut}"), gz[..n - cut].to_vec()));
            }
        }
        for (name, back) in [
            ("CRC", 8),
            ("CRC's end", 5),
            ("ISIZE", 4),
            ("ISIZE's end", 1),
        ] {
            let mut b = gz.clone();
            b[n - back] ^= 0x10;
            bad.push((format!("{what}, wrong {name}"), b));
        }
        let mut b = gz.clone();
        b.extend([0xde, 0xad, 0xbe, 0xef]);
        bad.push((format!("{what}, bytes after the end"), b));
        for (what, b) in bad {
            for chunk in [0, 65_536] {
                damaged += usize::from(!check(&what, &b, chunk, &mut decoder));
            }
        }
    }
    let fixed = |bits: &[u8]| {
        let mut v = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        v.extend_from_slice(bits);
        v.extend([0; 16]);
        v
    };
    for (what, bits) in [
        ("block type 3", &[7u8, 0][..]),
        ("a distance before the start", &[3, 0x80, 0x20]),
        ("LEN and NLEN unlike", &[1, 4, 0, 4, 0]),
    ] {
        for chunk in [0, 65_536] {
            assert!(!check(what, &fixed(bits), chunk, &mut decoder), "{what}");
            damaged += 1;
        }
    }
    for chunk in [0, 65_536] {
        assert!(!check("nothing", b"", chunk, &mut decoder));
    }
    assert!(damaged > 100, "{damaged}");
}

/// DEFLATE's bits, lowest first.
#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    n: u32,
}

impl BitWriter {
    fn bits(&mut self, v: usize, n: u32) {
        for i in 0..n {
            if self.n % 8 == 0 {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= ((v >> i & 1) as u8) << (self.n % 8);
            self.n += 1;
        }
    }

    fn code(&mut self, v: usize, n: u32) {
        (0..n).rev().for_each(|i| self.bits(v >> i & 1, 1));
    }

    fn stored(&mut self, raw: &[u8]) {
        self.bits(0, 3);
        self.n = self.n.next_multiple_of(8);
        self.out.extend((raw.len() as u16).to_le_bytes());
        self.out.extend((!raw.len() as u16).to_le_bytes());
        self.out.extend(raw);
    }

    /// A match of 3 bytes from `dist` back, in a block of fixed codes.
    fn match3(&mut self, dist: usize) {
        self.code(1, 7);
        let (mut sym, mut base, mut extra) = (0, 1, 0);
        while base + (1 << extra) <= dist {
            base += 1 << extra;
            sym += 1;
            extra = (sym as u32 / 2).saturating_sub(1);
        }
        self.code(sym, 5);
        self.bits(dist - base, extra);
    }
}

/// `before` bytes of noise, `hello`, a match from `dist` back, then text. Bytes from before the
/// member's start are the end of `earlier`, or zeros, in the CRC and the output, so nothing but the
/// distance can be refused.
fn reaching_back(r: &mut Rng, earlier: &[u8], before: usize, dist: usize, after: usize) -> Vec<u8> {
    let mut raw = r.bytes(before);
    let mut w = BitWriter::default();
    if before > 0 {
        w.stored(&raw);
    }
    w.bits(1 << 1, 3);
    for c in *b"hello" {
        w.code(0x30 + c as usize, 8);
        raw.push(c);
    }
    w.match3(dist);
    for _ in 0..3 {
        let from = (earlier.len() + raw.len()).checked_sub(dist);
        raw.push(from.map_or(0, |i| {
            *earlier.get(i).unwrap_or_else(|| &raw[i - earlier.len()])
        }));
    }
    w.code(0, 7);
    w.stored(b"");
    let words = text(r, after);
    raw.extend(&words);
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(w.out);
    gz.extend(compress_to_vec(&words, 6));
    gz.extend(crc32fast::hash(&raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

#[test]
fn a_distance_before_the_start_is_an_error_even_if_the_crc_fits() {
    watchdog();
    let mut decoder = Decoder::new();
    let mut r = Rng(17);
    for before in [0, 100, 17_000, 32_000] {
        for (over, valid) in [(0, true), (1, false), (700, false)] {
            // alone, and behind another member, whose output it reaches
            for (earlier, after) in [(0, 2_000_000), (40_000, 20_000), (40_000, 2_000_000)] {
                let earlier = r.bytes(earlier);
                let mut gz = if earlier.is_empty() {
                    Vec::new()
                } else {
                    member(&earlier, 6)
                };
                gz.extend(reaching_back(
                    &mut r,
                    &earlier,
                    before,
                    before + 5 + over,
                    after,
                ));
                for chunk in [0, 16_384, 65_536] {
                    let what = format!(
                        "{} bytes, then {before}, then {over} too far",
                        earlier.len()
                    );
                    assert_eq!(
                        check(&what, &gz, chunk, &mut decoder),
                        valid,
                        "{what}: the oracle"
                    );
                }
            }
        }
    }
}

/// The canonical code of each symbol with a length: (code, bits).
fn canonical(lens: &[u8]) -> Vec<(usize, u32)> {
    let mut out = vec![(0, 0); lens.len()];
    let mut code = 0;
    for n in 1..16 {
        code <<= 1;
        for (o, _) in out.iter_mut().zip(lens).filter(|(_, &l)| l == n) {
            *o = (code, n as u32);
            code += 1;
        }
    }
    out
}

/// `before` bytes of noise, one block with these codes, then text. The block says `abcde` 50 times,
/// then, if `far` is a distance symbol from 0 to 3, a match of 3 bytes. The CRC and ISIZE fit.
fn with_codes(
    r: &mut Rng,
    before: usize,
    pre: &[u8; 19],
    lit: &[u8],
    dist: &[u8],
    far: Option<usize>,
) -> Vec<u8> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut raw = r.bytes(before);
    let mut w = BitWriter::default();
    for part in raw.chunks(65_535) {
        w.stored(part);
    }
    w.bits(2 << 1, 3);
    w.bits(lit.len() - 257, 5);
    w.bits(dist.len() - 1, 5);
    w.bits(15, 4);
    ORDER.iter().for_each(|&i| w.bits(pre[i] as usize, 3));
    let codes = canonical(pre);
    for &l in lit.iter().chain(dist) {
        w.code(codes[l as usize].0, codes[l as usize].1);
    }
    let codes = canonical(lit);
    for _ in 0..50 {
        for c in *b"abcde" {
            w.code(codes[c as usize].0, codes[c as usize].1);
            raw.push(c);
        }
    }
    if let Some(sym) = far {
        w.code(codes[257].0, codes[257].1);
        let d = canonical(dist)[sym];
        w.code(d.0, d.1);
        (0..3).for_each(|_| raw.push(raw[raw.len() - 1 - sym]));
    }
    w.code(codes[256].0, codes[256].1);
    w.stored(b"");
    let words = text(r, 400_000);
    raw.extend(&words);
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(w.out);
    gz.extend(compress_to_vec(&words, 6));
    gz.extend(crc32fast::hash(&raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

/// gzip and zlib refuse a code that leaves bit patterns without a symbol, but for a single code of
/// one bit, and no distance codes at all. (miniz_oxide allows any single code, so it is no oracle.)
#[test]
fn incomplete_codes_are_an_error_even_if_the_crc_fits() {
    watchdog();
    let mut decoder = Decoder::new();
    let mut r = Rng(23);
    let mut pre = [4u8; 19];
    pre[16..].fill(0);
    let mut pre_short = pre;
    pre_short[15] = 0;
    let mut lit = [0u8; 258];
    for s in [97, 98, 99, 100, 101, 102, 256, 257] {
        lit[s] = 3;
    }
    let mut lit_short = lit;
    lit_short[102] = 0;
    for before in [0, 300_000] {
        for (what, valid, pre, lit, dist, far) in [
            ("complete codes", true, &pre, &lit, &[1u8, 1][..], Some(1)),
            (
                "one distance code of one bit",
                true,
                &pre,
                &lit,
                &[1],
                Some(0),
            ),
            ("no distance codes", true, &pre, &lit, &[0], None),
            (
                "an incomplete literal code",
                false,
                &pre,
                &lit_short,
                &[1, 1],
                Some(1),
            ),
            (
                "an incomplete distance code",
                false,
                &pre,
                &lit,
                &[2, 2, 2],
                Some(1),
            ),
            (
                "one distance code of two bits",
                false,
                &pre,
                &lit,
                &[2],
                Some(0),
            ),
            (
                "an incomplete code length code",
                false,
                &pre_short,
                &lit,
                &[1, 1],
                Some(1),
            ),
        ] {
            let gz = with_codes(&mut r, before, pre, lit, dist, far);
            for chunk in [0, 65_536] {
                for t in THREADS {
                    for fresh in [true, false] {
                        let got = decode(fresh, &gz, t, chunk, &mut decoder);
                        let at = format!(
                            "{what} after {before} bytes, {t} threads, chunk {chunk}, fresh {fresh}"
                        );
                        match got {
                            Ok(out) => {
                                assert!(valid, "{at}: accepted");
                                assert_eq!(
                                    crc32fast::hash(&out).to_le_bytes(),
                                    gz[gz.len() - 8..][..4],
                                    "{at}"
                                );
                            }
                            Err(e) => assert!(!valid && e != "PANIC", "{at}: {e}"),
                        }
                    }
                }
            }
        }
    }
}

/// The kernel's fast loop refills up to twice a turn, and must leave room for both.
#[test]
fn a_file_cut_anywhere_is_an_error() {
    watchdog();
    let mut r = Rng(0x5eed_000c);
    let mut decoder = Decoder::new();
    for level in [1, 6, 9] {
        // two long literals and then a match, over and over: the turns that refill twice
        let mut raw = r.bytes(4_000);
        while raw.len() < 20_000 {
            let from = r.below(raw.len() - 8);
            raw.extend_from_within(from..from + 5 + r.below(3));
            raw.extend(r.bytes(2));
        }
        let gz = member(&raw, level);
        for cut in 1..gz.len().min(6000) {
            let gz = &gz[..gz.len() - cut];
            for (fresh, t, chunk) in [
                (true, 1, 0),
                (false, 1, 0),
                (true, 1, 65_536),
                (false, 2, 65_536),
            ] {
                let got = decode(fresh, gz, t, chunk, &mut decoder);
                assert!(
                    got.as_ref().is_err_and(|e| e != "PANIC"),
                    "level {level}, {cut} bytes cut, fresh {fresh}, t {t}, chunk {chunk}"
                );
            }
        }
    }
}

/// Random streams, whole and damaged.
#[test]
fn random_input() {
    watchdog();
    let var = |k: &str, d: u64| std::env::var(k).map_or(d, |v| v.parse().unwrap());
    let (n, mut r) = (
        var("UPIGZ_CASES", 150),
        Rng(var("UPIGZ_SEED", 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
    );
    let mut decoder = Decoder::new();
    let (mut valid, mut refused) = (0, 0);
    for i in 0..n {
        let mut gz = Vec::new();
        for _ in 0..1 + r.below(3) * r.below(2) {
            let len = r.below(400_000);
            gz.extend(member(&payload(&mut r, len), r.below(10) as u8));
        }
        match r.below(6) {
            0 | 1 => {}
            2 => gz.truncate(1 + r.below(gz.len())),
            3 => {
                for _ in 0..1 + r.below(3) {
                    let at = r.below(gz.len());
                    gz[at] ^= 1 << r.below(8);
                }
            }
            4 => {
                let at = r.below(gz.len());
                let to = (at + 1 + r.below(5000)).min(gz.len());
                let junk = r.bytes(to - at);
                gz[at..to].copy_from_slice(&junk);
            }
            _ => {
                let at = r.below(gz.len());
                let to = (at + 1 + r.below(300)).min(gz.len());
                gz.drain(at..to);
            }
        }
        let chunk = [0, 16_384, 32_768, 65_536, 262_144][r.below(5)];
        if gz.get(..4) != Some(&[0x1f, 0x8b, 8, 0]) || flagged(&gz) {
            continue; // (the oracle knows plain headers alone)
        }
        if check(&format!("case {i}"), &gz, chunk, &mut decoder) {
            valid += 1;
            continue;
        }
        refused += 1;
    }
    println!("{valid} valid, {refused} refused");
    assert!(valid > 0 && refused > 0);
}

/// Whether damage made a later member's header one with optional fields.
fn flagged(gz: &[u8]) -> bool {
    gz.windows(4)
        .any(|w| w[..3] == [0x1f, 0x8b, 8] && w[3] != 0)
}

/// Takes `left` bytes, then fails.
struct Full {
    left: usize,
}

impl Write for Full {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.len() > self.left {
            return Err(io::Error::other("full"));
        }
        self.left -= b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_writer_that_fails_gives_its_own_error_and_the_buffers_are_good_again() {
    watchdog();
    let mut r = Rng(11);
    let raw = payload(&mut r, 2_000_000);
    let gz = member(&raw, 6);
    let input = Input::from(&gz[..]);
    let mut decoder = Decoder::new();
    for chunk in [0, 65_536] {
        for t in THREADS {
            for left in [0, 1, 40_000, 700_000, 1_900_000] {
                decoder = decoder.threads(t).chunk_size(chunk);
                let got = decoder.decode_to(&input, Full { left });
                assert!(
                    matches!(&got, Err(Error::Io(e)) if e.to_string() == "full"),
                    "{t} threads, chunk {chunk}, room for {left}: {got:?}"
                );
                let after = decode(false, &gz, t, chunk, &mut decoder);
                assert!(
                    after.as_deref() == Ok(&raw[..]),
                    "{t} threads, chunk {chunk}, after room for {left}"
                );
            }
        }
    }
}

/// Panics once it has taken this many bytes.
struct Bomb(usize);

impl Write for Bomb {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        assert!(self.0 > b.len(), "the writer's own panic");
        self.0 -= b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_writer_that_panics_ends_the_decode() {
    watchdog();
    let gz = member(&text(&mut Rng(37), 3_000_000), 6);
    let input = Input::from(&gz[..]);
    for chunk in [0, 65_536] {
        for t in THREADS {
            let mut decoder = Decoder::new().threads(t).chunk_size(chunk);
            let r = catch_unwind(AssertUnwindSafe(|| {
                decoder.decode_to(&input, Bomb(900_000))
            }));
            assert!(r.is_err(), "{t} threads, chunk {chunk}");
            PROGRESS.fetch_add(1, Ordering::Relaxed);
            decode(false, &gz, t, chunk, &mut decoder).unwrap();
        }
    }
}

/// The same while the thread unwinds already, when its panics look no different.
#[test]
fn a_writer_that_panics_while_unwinding_ends_the_decode() {
    struct Late<'a>(&'a [u8]);
    impl Drop for Late<'_> {
        fn drop(&mut self) {
            let input = Input::from(self.0);
            let r = catch_unwind(AssertUnwindSafe(|| {
                Decoder::new()
                    .threads(3)
                    .chunk_size(16_384)
                    .decode_to(&input, Bomb(0))
            }));
            assert!(!matches!(r, Ok(Ok(_))));
        }
    }
    watchdog();
    let gz = member(&text(&mut Rng(0x5eed_000e), 900_000), 6);
    let unwound = catch_unwind(AssertUnwindSafe(|| {
        let _late = Late(&gz);
        panic!("on purpose");
    }));
    assert!(unwound.is_err());
}

/// A decode called while its thread unwinds is not the one that panicked.
#[test]
fn a_decode_while_unwinding_is_sound() {
    struct Late<'a>(&'a std::sync::Mutex<Option<Got>>, &'a [u8]);
    impl Drop for Late<'_> {
        fn drop(&mut self) {
            let gz = member(self.1, 6);
            let got = decode(false, &gz, 3, 16_384, &mut Decoder::new());
            *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
        }
    }
    watchdog();
    let raw = text(&mut Rng(0x5eed_000d), 300_000);
    let got = std::sync::Mutex::new(None);
    let unwound = catch_unwind(AssertUnwindSafe(|| {
        let _late = Late(&got, &raw);
        panic!("on purpose");
    }));
    assert!(unwound.is_err());
    let got = got.into_inner().unwrap_or_else(|e| e.into_inner());
    assert!(
        got == Some(Ok(raw)),
        "the decode took the caller's panic for its own"
    );
}

#[test]
fn one_decoder_serves_any_thread_count() {
    watchdog();
    let raw = text(&mut Rng(41), 3_000_000);
    let gz = member(&raw, 6);
    let mut decoder = Decoder::new();
    for (t, chunk) in [
        (10, 65_536),
        (1, 0),
        (2, 65_536),
        (4, 0),
        (1, 65_536),
        (20, 0),
        (1, 0),
        (3, 65_536),
    ] {
        assert!(decode(false, &gz, t, chunk, &mut decoder).as_deref() == Ok(&raw[..]));
    }
}

/// The settings left to the decoder, on files either side of each size at which they change, of one member
/// and of several.
#[test]
fn the_default_settings_are_exact() {
    watchdog();
    let mut r = Rng(43);
    let noise = r.bytes(6_600_000);
    let words = text(&mut r, 2_000_000);
    for size in [1, 1_900_000, 2_200_000, 6_100_000, 6_600_000] {
        let one = [&noise[..size], &words].concat();
        for (raw, gz) in [
            (one.clone(), member(&one, 1)),
            (
                [&one[..], &words].concat(),
                [member(&one, 1), member(&words, 6)].concat(),
            ),
        ] {
            assert!(upigz::decompress(&gz).unwrap() == raw, "{size}");
            for t in [0, 1, 4, 10, 20] {
                for fresh in [true, false] {
                    let got = decode(fresh, &gz, t, 0, &mut Decoder::new());
                    assert!(got.as_deref() == Ok(&raw[..]), "{size}, {t} threads");
                }
            }
        }
    }
}

#[test]
fn an_input_is_the_same_from_anywhere() {
    let raw = b"hello, hello, hello";
    let gz = member(raw, 6);
    let path = std::env::temp_dir().join(format!("upigz-test-{}.gz", std::process::id()));
    std::fs::write(&path, &gz).unwrap();
    let inputs = [
        Input::open(&path).unwrap(),
        Input::read(&gz[..]).unwrap(),
        Input::from(gz.clone()),
        Input::from(&gz[..]),
    ];
    std::fs::remove_file(&path).unwrap();
    for input in inputs {
        assert_eq!((input.len(), input.is_empty()), (gz.len(), false));
        assert_eq!(input.as_bytes(), gz);
        assert_eq!(Decoder::new().decode(&input).unwrap(), raw);
    }
    assert!(Input::from(Vec::new()).is_empty());
    assert!(Input::open(&path).is_err());
}

#[test]
fn a_long_file_is_the_same_read_on_several_threads() {
    // (stored, so that it is long enough)
    let raw: Vec<u8> = (0..2_600_000u32)
        .flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();
    let gz = member(&raw, 0);
    let path = std::env::temp_dir().join(format!("upigz-test-long-{}.gz", std::process::id()));
    std::fs::write(&path, &gz).unwrap();
    for threads in [0, 1, 2, 7, 20] {
        let mut decoder = Decoder::new().threads(threads);
        let input = decoder.open(&path).unwrap();
        assert!(input.as_bytes() == gz, "{threads} threads");
        assert!(decoder.decode(&input).unwrap() == raw, "{threads} threads");
    }
    std::fs::remove_file(&path).unwrap();
    let missing = Decoder::new().threads(4).open(&path).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

#[test]
fn errors_convert_and_say_what_they_are() {
    let e = upigz::decompress(b"not gzip, and long enough").unwrap_err();
    assert_eq!(e.to_string(), "invalid gzip data: bad gzip magic");
    let e = io::Error::from(e);
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    let e = io::Error::from(Error::from(io::Error::other("full")));
    assert_eq!(e.to_string(), "full");
}

#[test]
fn the_types_can_be_shared_and_sent() {
    fn both<T: Send + Sync + std::fmt::Debug>() {}
    both::<Decoder>();
    both::<Input>();
    both::<Error>();
}

/// Header look-alikes whose names never end, in a file long enough for the look for a second member. Reading
/// each to the end of the file would never be done.
#[test]
fn headers_that_never_end_take_no_time() {
    watchdog();
    const LEN: u16 = 0x5555;
    let raw = [
        vec![b'A'; 1 << 18],
        [0x1f, 0x8b, 8, 8, 1, 1, 1, 1, 2, 3].repeat(700_000),
    ]
    .concat();
    let blocks = raw.chunks_exact(LEN.into());
    let raw = &raw[..blocks.len() * usize::from(LEN)];
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    for (left, block) in (0..blocks.len()).rev().zip(blocks) {
        // (the padding bits are ones, so that no byte is zero)
        gz.push(0xf8 | u8::from(left == 0));
        gz.extend(LEN.to_le_bytes());
        gz.extend((!LEN).to_le_bytes());
        gz.extend(block);
    }
    gz.extend(crc32fast::hash(raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    let mut out = Vec::new();
    let mut decoder = Decoder::new().threads(10);
    decoder.decode_to(&gz.into(), &mut out).unwrap();
    assert!(out == raw);
}

#[test]
fn any_thread_count_is_taken() {
    let raw = b"hello".repeat(10_000);
    let input = member(&raw, 6).into();
    let mut decoder = Decoder::new().threads(usize::MAX);
    assert_eq!(decoder.decode(&input).unwrap(), raw);
    let mut out = Vec::new();
    decoder.decode_to(&input, &mut out).unwrap();
    assert_eq!(out, raw);
}

/// Build a gzip member with arbitrary RFC 1952 header flags and optional fields.
fn member_with_header(
    raw: &[u8],
    level: u8,
    ftext: bool,
    extra: Option<&[u8]>,
    fname: Option<&[u8]>,
    fcomment: Option<&[u8]>,
    fhcrc: bool,
) -> Vec<u8> {
    let mut flg = 0u8;
    if ftext {
        flg |= 1;
    }
    if fhcrc {
        flg |= 2;
    }
    if extra.is_some() {
        flg |= 4;
    }
    if fname.is_some() {
        flg |= 8;
    }
    if fcomment.is_some() {
        flg |= 16;
    }
    let mut gz = vec![0x1f, 0x8b, 8, flg, 1, 2, 3, 4, 0, 3];
    if let Some(ex) = extra {
        gz.extend((ex.len() as u16).to_le_bytes());
        gz.extend_from_slice(ex);
    }
    if let Some(name) = fname {
        gz.extend_from_slice(name);
        gz.push(0);
    }
    if let Some(comm) = fcomment {
        gz.extend_from_slice(comm);
        gz.push(0);
    }
    if fhcrc {
        let crc16 = (crc32fast::hash(&gz) & 0xffff) as u16;
        gz.extend(crc16.to_le_bytes());
    }
    gz.extend(compress_to_vec(raw, level));
    gz.extend(crc32fast::hash(raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

#[test]
fn all_gzip_header_flags_and_fhcrc_match_across_paths() {
    watchdog();
    let mut r = Rng(0x7001);
    let raw1 = text(&mut r, 40_000);
    let raw2 = payload(&mut r, 200_000);
    let routes = [
        (1, 0, true),
        (1, 0, false),
        (1, 16_384, true),
        (1, 16_384, false),
        (4, 0, true),
        (4, 0, false),
    ];
    let mut decoder = Decoder::new();

    // Valid flag combinations, single and concatenated members
    let valid_cases: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        (
            "ftext",
            member_with_header(&raw1, 6, true, None, None, None, false),
            raw1.clone(),
        ),
        (
            "fextra_empty",
            member_with_header(&raw1, 6, false, Some(b""), None, None, false),
            raw1.clone(),
        ),
        (
            "fextra_data",
            member_with_header(
                &raw1,
                6,
                false,
                Some(b"BC\x02\x00\x12\x34"),
                None,
                None,
                false,
            ),
            raw1.clone(),
        ),
        (
            "fname",
            member_with_header(&raw1, 6, false, None, Some(b"example.json"), None, false),
            raw1.clone(),
        ),
        (
            "fcomment",
            member_with_header(&raw1, 6, false, None, None, Some(b"comment text"), false),
            raw1.clone(),
        ),
        (
            "fhcrc",
            member_with_header(&raw1, 6, false, None, None, None, true),
            raw1.clone(),
        ),
        (
            "all_flags",
            member_with_header(
                &raw2,
                6,
                true,
                Some(b"extra-payload"),
                Some(b"all.bin"),
                Some(b"note"),
                true,
            ),
            raw2.clone(),
        ),
        (
            "concat_mixed_headers",
            [
                member_with_header(&raw1, 6, true, Some(b"x"), Some(b"a"), Some(b"c1"), true),
                member_with_header(b"", 6, false, None, Some(b"empty"), None, true),
                member_with_header(&raw2, 0, false, Some(b"yz"), None, Some(b"c3"), false),
            ]
            .concat(),
            [&raw1[..], &raw2[..]].concat(),
        ),
    ];
    for (name, gz, expected) in &valid_cases {
        for &(t, chunk, fresh) in &routes {
            let got = decode(fresh, gz, t, chunk, &mut decoder);
            assert_eq!(
                got.as_deref(),
                Ok(&expected[..]),
                "{name}: t={t} chunk={chunk} fresh={fresh}"
            );
        }
    }

    // Invalid header variants must fail identically across direct and parallel paths
    let mut bad_fhcrc =
        member_with_header(&raw1, 6, true, Some(b"ab"), Some(b"f"), Some(b"c"), true);
    // Flip a bit in FHCRC (right after header fields: 10 + 2 + 2 + 2 + 2 = 18)
    bad_fhcrc[18] ^= 0x01;
    let mut bad_cm = member(&raw1, 6);
    bad_cm[2] = 9;
    let mut bad_reserved_20 = member(&raw1, 6);
    bad_reserved_20[3] = 0x20;
    let mut bad_reserved_80 = member(&raw1, 6);
    bad_reserved_80[3] = 0x80;
    let trunc_fextra = vec![0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 3, 10, 0, 1, 2, 3];
    let unterm_fname = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3, b'a', b'b', b'c'];
    let unterm_fcomment = vec![0x1f, 0x8b, 8, 16, 0, 0, 0, 0, 0, 3, b'x', b'y'];
    let trunc_fhcrc = vec![0x1f, 0x8b, 8, 2, 0, 0, 0, 0, 0, 3, 0x12];

    for (name, gz) in [
        ("bad_fhcrc", bad_fhcrc),
        ("bad_cm", bad_cm),
        ("reserved_0x20", bad_reserved_20),
        ("reserved_0x80", bad_reserved_80),
        ("trunc_fextra", trunc_fextra),
        ("unterm_fname", unterm_fname),
        ("unterm_fcomment", unterm_fcomment),
        ("trunc_fhcrc", trunc_fhcrc),
    ] {
        for &(t, chunk, fresh) in &routes {
            let got = decode(fresh, &gz, t, chunk, &mut decoder);
            assert!(
                got.as_ref().is_err_and(|e| e != "PANIC"),
                "{name}: t={t} chunk={chunk} fresh={fresh}: expected error, got {got:?}"
            );
        }
    }
}

/// Emit a fixed-Huffman match of arbitrary `len` (3..=258) and `dist` (1..=32768).
fn write_fixed_match(w: &mut BitWriter, len: usize, dist: usize) {
    const LEN_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    let li = (0..29)
        .rev()
        .find(|&i| LEN_BASE[i] <= len && len < LEN_BASE[i] + (1 << LEN_EXTRA[i]))
        .expect("valid DEFLATE length");
    let sym = 257 + li;
    if sym <= 279 {
        w.code(sym - 256, 7);
    } else {
        w.code(0xc0 + (sym - 280), 8);
    }
    if LEN_EXTRA[li] > 0 {
        w.bits(len - LEN_BASE[li], LEN_EXTRA[li]);
    }
    let (mut dsym, mut base, mut extra) = (0usize, 1usize, 0u32);
    while base + (1 << extra) <= dist {
        base += 1 << extra;
        dsym += 1;
        extra = (dsym as u32 / 2).saturating_sub(1);
    }
    w.code(dsym, 5);
    if extra > 0 {
        w.bits(dist - base, extra);
    }
}

/// Exhaustively test overlap copy semantics across `dst = 1..=64` + `32768` and boundary lengths
/// `3..=258`, including matches crossing the `128 KiB` streaming rewind boundary and near EOF.
#[test]
fn direct_overlap_distances_and_rewind_boundaries() {
    watchdog();
    let mut r = Rng(0x8002);
    // Seed >= 32768 distinct-looking prefix bytes so every distance 1..=32768 is valid.
    let prefix = r.bytes(33_000);
    let mut raw = prefix.clone();
    let mut w = BitWriter::default();
    w.stored(&prefix);
    // Non-final fixed Huffman block with exhaustive overlap matrix across > 160 KiB (crossing rewind)
    w.bits(1 << 1, 3); // BFINAL=0, BTYPE=1
    let lengths = [
        3, 4, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 129, 257, 258,
    ];
    let mut distances: Vec<usize> = (1..=64).collect();
    distances.extend([65, 127, 128, 256, 257, 258, 1024, 32_767, 32_768]);
    for &dist in &distances {
        for &len in &lengths {
            // Mix a literal every few matches to exercise the 3-literal fast loop + match transition
            if (dist + len) % 5 == 0 {
                let lit = ((dist * 31 + len) & 0x7f) as u8;
                w.code(0x30 + lit as usize, 8);
                raw.push(lit);
            }
            write_fixed_match(&mut w, len, dist);
            for _ in 0..len {
                let b = raw[raw.len() - dist];
                raw.push(b);
            }
        }
    }
    w.code(0, 7); // EOB
                  // Final fixed block right at the tail (exercises SlowTail overlap copies near EOF)
    w.bits(1 | (1 << 1), 3); // BFINAL=1, BTYPE=1
    for &(dist, len) in &[
        (1, 35),
        (2, 19),
        (7, 40),
        (8, 33),
        (13, 65),
        (32, 97),
        (33, 100),
        (32_768, 258),
    ] {
        write_fixed_match(&mut w, len, dist);
        for _ in 0..len {
            let b = raw[raw.len() - dist];
            raw.push(b);
        }
    }
    w.code(0, 7); // EOB
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(w.out);
    gz.extend(crc32fast::hash(&raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());

    let mut decoder = Decoder::new();
    for chunk in [0, 16_384, 65_536] {
        assert!(check("overlap_matrix", &gz, chunk, &mut decoder));
    }
}

/// Exercise 15-bit Huffman subtables (literals, max-extra lengths, EOB, and 15-bit max-extra
/// distances up to 32768), max 65535-byte stored blocks, empty stored blocks, and misleading ISIZE hints.
#[test]
fn deep_15bit_subtable_codes_and_edge_block_types() {
    watchdog();
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut r = Rng(0x9003);
    // Start with a max-size 65535-byte stored block and an empty stored block
    let mut raw = r.bytes(65_535);
    let mut w = BitWriter::default();
    w.stored(&raw);
    w.stored(b"");

    // Craft a complete 15-bit literal/length code:
    // Lengths 1..=14 each get 1 symbol, length 15 gets 2 symbols -> sum(2^-l) = 1.
    // Assign length 15 to symbol 256 (EOB) and symbol 284 (len base 227 + 5 extra = up to 258),
    // length 14 to literal b'Z', length 13 to symbol 257 (len 3), and lengths 1..=12 to literals.
    let mut lit = [0u8; 286];
    for (idx, len) in (1u8..=12).enumerate() {
        lit[b'a' as usize + idx] = len;
    }
    lit[257] = 13; // subtable length
    lit[b'Z' as usize] = 14; // subtable literal
    lit[284] = 15; // subtable max-extra length (base 227 + 5 extra)
    lit[256] = 15; // subtable EOB

    // Craft a complete 15-bit distance code:
    // Lengths 1..=14 get 1 symbol each, length 15 gets 2 symbols (sym 28 and sym 29 -> up to dist 32768).
    let mut dist = [0u8; 30];
    for (i, d) in dist.iter_mut().enumerate().take(14) {
        *d = (i + 1) as u8;
    }
    dist[28] = 15; // subtable distance (base 16385 + 13 extra)
    dist[29] = 15; // subtable max distance (base 24577 + 13 extra = 32768)

    // Complete 4-bit precode covering code lengths 0..=15
    let mut pre = [4u8; 19];
    pre[16..].fill(0);

    w.bits(1 | (2 << 1), 3); // BFINAL=1, BTYPE=2 (dynamic)
    w.bits(lit.len() - 257, 5);
    w.bits(dist.len() - 1, 5);
    w.bits(15, 4);
    ORDER.iter().for_each(|&i| w.bits(pre[i] as usize, 3));
    let pre_codes = canonical(&pre);
    for &l in lit.iter().chain(dist.iter()) {
        w.code(pre_codes[l as usize].0, pre_codes[l as usize].1);
    }
    let lit_codes = canonical(&lit);
    let dist_codes = canonical(&dist);

    // Emit subtable literal 'Z', fast literals 'a'..'c', subtable length 258 at subtable distance 32768,
    // repeated enough times to run in both the fast loop (crossing 128 KiB rewind) and slow tail.
    for iter in 0..700 {
        w.code(lit_codes[b'Z' as usize].0, lit_codes[b'Z' as usize].1);
        raw.push(b'Z');
        for &c in b"abc" {
            w.code(lit_codes[c as usize].0, lit_codes[c as usize].1);
            raw.push(c);
        }
        // Match via 15-bit length sym 284 (227 + 31 = 258) and 15-bit dist sym 29 (24577 + 8191 = 32768)
        let extra_len = (iter % 32) as usize;
        let mlen = 227 + extra_len;
        let extra_dst = if iter % 2 == 0 { 8191 } else { 1234 };
        let mdst = 24_577 + extra_dst;
        w.code(lit_codes[284].0, lit_codes[284].1);
        w.bits(extra_len, 5);
        w.code(dist_codes[29].0, dist_codes[29].1);
        w.bits(extra_dst, 13);
        for _ in 0..mlen {
            let b = raw[raw.len() - mdst];
            raw.push(b);
        }
    }
    w.code(lit_codes[256].0, lit_codes[256].1); // 15-bit subtable EOB

    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(w.out);
    gz.extend(crc32fast::hash(&raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());

    let mut decoder = Decoder::new();
    for chunk in [0, 16_384] {
        assert!(check("deep_15bit_subtables", &gz, chunk, &mut decoder));
    }

    // Misleading ISIZE hint (huge bogus ISIZE on invalid trailer must return Invalid, never OOM/abort)
    let mut bogus_isize = member(b"short", 6);
    let n = bogus_isize.len();
    bogus_isize[n - 4..].copy_from_slice(&u32::MAX.to_le_bytes());
    for chunk in [0, 16_384] {
        assert!(!check("bogus_max_isize", &bogus_isize, chunk, &mut decoder));
    }
}

/// Reusing one `Decoder` across default direct (t=1, chunk=0), explicit chunk (t=1, chunk>0),
/// parallel (t>1), fresh/stream, and valid/invalid calls must stay exact with zero state bleed.
#[test]
fn explicit_chunk_size_and_decoder_reuse_parity() {
    watchdog();
    let mut r = Rng(0xa004);
    let raw_small = text(&mut r, 10_000);
    let raw_big = payload(&mut r, 350_000);
    let gz_small = member(&raw_small, 6);
    let gz_big = member(&raw_big, 6);
    let mut bad = gz_big.clone();
    let n = bad.len();
    bad[n - 6] ^= 0xff; // bad CRC

    let mut decoder = Decoder::new();
    type Step<'a> = (usize, usize, bool, &'a [u8], Option<&'a [u8]>);
    let plan: &[Step<'_>] = &[
        (1, 0, true, &gz_big, Some(&raw_big)),
        (1, 0, false, &bad, None),
        (1, 16_384, false, &gz_big, Some(&raw_big)),
        (4, 0, true, &gz_big, Some(&raw_big)),
        (1, 0, false, &gz_small, Some(&raw_small)),
        (1, 0, true, &bad, None),
        (1, 0, true, &gz_small, Some(&raw_small)),
        (4, 32_768, false, &gz_big, Some(&raw_big)),
        (1, 0, false, &gz_big, Some(&raw_big)),
    ];
    for (step, &(t, chunk, fresh, gz, expect)) in plan.iter().enumerate() {
        let got = decode(fresh, gz, t, chunk, &mut decoder);
        match expect {
            Some(want) => assert_eq!(
                got.as_deref(),
                Ok(want),
                "step {step}: t={t} chunk={chunk} fresh={fresh}"
            ),
            None => assert!(
                got.as_ref().is_err_and(|e| e != "PANIC"),
                "step {step}: t={t} chunk={chunk} fresh={fresh}: expected error"
            ),
        }
    }
}

/// Direct single-worker write coalescing under short writes, EINTR retries, failing writers
/// (mid-stream and final EOF flush), tiny inputs, sync-flushed streams, and concatenated members.
#[test]
fn direct_coalescing_short_writes_and_writer_errors() {
    use std::io::{self, ErrorKind, Write};
    watchdog();

    // Build a multi-member + sync-flushed payload crossing multiple 128 KiB stripes (~300 KiB)
    let mut r = Rng(0xb005);
    let mut raw = Vec::new();
    let mut gz = Vec::new();
    // 1. Tiny member (0 B), 1 B member, 100 B member
    for tiny in [&b""[..], &b"x"[..], &[b't'; 100][..]] {
        raw.extend_from_slice(tiny);
        gz.extend_from_slice(&member(tiny, 6));
    }
    // 2. Sync-flushed multi-block member (empty stored blocks between blocks)
    let mut w = BitWriter::default();
    let mut sync_raw = Vec::new();
    for _ in 0..400 {
        let seg = r.bytes(100);
        w.stored(&seg);
        w.stored(b"");
        sync_raw.extend_from_slice(&seg);
    }
    let tail_text = text(&mut r, 260_000);
    sync_raw.extend_from_slice(&tail_text);
    let mut sync_gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    sync_gz.extend_from_slice(&w.out);
    sync_gz.extend_from_slice(&compress_to_vec(&tail_text, 6));
    sync_gz.extend_from_slice(&crc32fast::hash(&sync_raw).to_le_bytes());
    sync_gz.extend_from_slice(&(sync_raw.len() as u32).to_le_bytes());
    raw.extend_from_slice(&sync_raw);
    gz.extend_from_slice(&sync_gz);

    let mut decoder = Decoder::new();
    // Parity across default direct (t=1, chunk=0), explicit chunk (t=1), and parallel (t=4)
    for chunk in [0, 16_384] {
        assert!(check("coalesced_mixed_members", &gz, chunk, &mut decoder));
    }

    // Short writer accepting at most `max_step` bytes per call with periodic Interrupted errors
    struct ShortWriter {
        out: Vec<u8>,
        max_step: usize,
        calls: usize,
    }
    impl Write for ShortWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            if self.calls % 5 == 0 {
                return Err(io::Error::from(ErrorKind::Interrupted));
            }
            let take = buf.len().min(self.max_step);
            self.out.extend_from_slice(&buf[..take]);
            Ok(take)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let input = Input::from(gz.clone());
    let mut dec = Decoder::new().threads(1);
    for max_step in [1usize, 7, 13, 4096] {
        let mut sw = ShortWriter {
            out: Vec::new(),
            max_step,
            calls: 0,
        };
        let n = dec.decode_to(&input, &mut sw).expect("short write decode");
        assert_eq!(n as usize, raw.len());
        assert_eq!(sw.out, raw, "short writer step={max_step}");
    }

    // Failing writer on write #1 (mid-stream stripe), write #2, and final EOF flush
    struct FailAtWriter {
        writes: usize,
        fail_at: usize,
        kind: ErrorKind,
    }
    impl Write for FailAtWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            if self.writes == self.fail_at {
                return Err(io::Error::new(self.kind, "injected writer failure"));
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    // First count exact number of sink writes for `gz`
    struct CountOnly(usize);
    impl Write for CountOnly {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 += 1;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counter = CountOnly(0);
    dec.decode_to(&input, &mut counter).unwrap();
    assert!(
        counter.0 >= 3,
        "expected >=3 coalesced writes, got {}",
        counter.0
    );

    for (fail_at, kind) in [
        (1, ErrorKind::BrokenPipe),
        (2, ErrorKind::PermissionDenied),
        (counter.0, ErrorKind::WriteZero),
    ] {
        let mut fw = FailAtWriter {
            writes: 0,
            fail_at,
            kind,
        };
        match dec.decode_to(&input, &mut fw) {
            Err(upigz::Error::Io(e)) => assert_eq!(e.kind(), kind, "fail_at={fail_at}"),
            other => panic!("fail_at={fail_at}: expected Error::Io({kind:?}), got {other:?}"),
        }
        // Decoder must recover cleanly for the next call after every writer failure
        let mut recovered = Vec::new();
        dec.decode_to(&input, &mut recovered).unwrap();
        assert_eq!(recovered, raw, "recovery after fail_at={fail_at}");
    }
}

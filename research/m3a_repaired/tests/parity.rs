//! The repaired M3a against an independent decoder (miniz_oxide, with the CRC-32 and ISIZE checked
//! here), and against the qualified M3a, on valid and on damaged input. Taken over from W6's suite.
//!
//!   cargo test
//!   M3A_CASES=4000 M3A_SEED=7 cargo test random_input
//!
//! A decoder that hangs fails the test: a watchdog ends the process after a minute without progress.

use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use upigz_integration_candidate::m3a;
use upigz_m3a_repaired::{decode_fresh, decode_stream, pad_input, Repairs, Scratch, Stats};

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

/// Each repair alone, all of them, and none (which is M3a)
const ALL: Repairs = Repairs {
    strict_codes: true,
    member_horizon: true,
    stored_after: Some(64 << 10),
};
const EACH: [Repairs; 5] = [
    Repairs::NONE,
    Repairs {
        strict_codes: true,
        ..Repairs::NONE
    },
    Repairs {
        member_horizon: true,
        ..Repairs::NONE
    },
    // (sooner than by default, so that small inputs reach it)
    Repairs {
        stored_after: Some(2000),
        ..Repairs::NONE
    },
    Repairs {
        stored_after: Some(2000),
        ..ALL
    },
];

/// One decode. A panic is an `Err` whose text is PANIC.
fn decode(
    rep: Repairs,
    fresh: bool,
    gz: &[u8],
    threads: usize,
    chunk: usize,
    scratch: &mut Scratch,
) -> Got {
    counted(rep, fresh, gz, threads, chunk, scratch).map(|x| x.0)
}

fn counted(
    rep: Repairs,
    fresh: bool,
    gz: &[u8],
    threads: usize,
    chunk: usize,
    scratch: &mut Scratch,
) -> Result<(Vec<u8>, Stats), String> {
    let padded = pad_input(gz);
    let r = catch_unwind(AssertUnwindSafe(|| {
        let (out, st) = if fresh {
            decode_fresh(&padded, gz.len(), threads, chunk, rep)?
        } else {
            let mut out = Vec::new();
            let st = decode_stream(
                &padded,
                gz.len(),
                threads,
                chunk,
                threads + 2,
                &mut out,
                scratch,
                rep,
            )?;
            (out, st)
        };
        assert_eq!(out.len() as u64, st.out_bytes);
        Ok((out, st))
    }));
    PROGRESS.fetch_add(1, Ordering::Relaxed);
    r.unwrap_or_else(|_| Err("PANIC")).map_err(str::to_string)
}

/// The qualified M3a: its output, and members, chunks found, kept and false starts
fn qualified(
    fresh: bool,
    gz: &[u8],
    threads: usize,
    chunk: usize,
) -> Result<(Vec<u8>, [usize; 4]), String> {
    let (padded, ring) = (pad_input(gz), m3a::RewindSize::R192K);
    let r = if fresh {
        m3a::decode_fresh_padded_composed_stats(&padded, gz.len(), threads, chunk, ring).map(
            |(out, s)| {
                (
                    out,
                    [s.members, s.chunks_found, s.chunks_kept, s.fp_recoveries],
                )
            },
        )
    } else {
        let mut out = Vec::new();
        let mut sc = m3a::M3aStreamScratch::default();
        m3a::decode_stream_padded_composed_with_scratch(
            &padded,
            gz.len(),
            threads,
            chunk,
            threads + 2,
            ring,
            &mut out,
            &mut sc,
        )
        .map(|s| {
            (
                out,
                [s.members, s.chunks_found, s.chunks_kept, s.fp_recoveries],
            )
        })
    };
    PROGRESS.fetch_add(1, Ordering::Relaxed);
    r.map_err(str::to_string)
}

/// At every thread count, in both modes and with each repair: exact, or an error where the oracle says so.
fn check(what: &str, gz: &[u8], chunk: usize, scratch: &mut Scratch) -> bool {
    let want = oracle(gz);
    // (without the horizon, many members take minutes)
    let many = gz.windows(4).filter(|w| **w == [0x1f, 0x8b, 8, 0]).count() > 10;
    for (i, t) in THREADS.into_iter().enumerate() {
        for fresh in [true, false] {
            for rep in [ALL, EACH[(i + usize::from(fresh)) % EACH.len()]] {
                let rep = Repairs {
                    member_horizon: rep.member_horizon || many,
                    ..rep
                };
                let got = decode(rep, fresh, gz, t, chunk, scratch);
                let at = format!("{what}, {t} threads, chunk {chunk}, fresh {fresh}, {rep:?}");
                match (&want, &got) {
                    (Ok(w), Ok(g)) => assert!(w == g, "{at}: wrong output"),
                    (Err(()), Err(e)) => assert!(e != "PANIC", "{at}: a panic, not an error"),
                    (Ok(_), Err(e)) => panic!("{at}: refused valid input: {e}"),
                    (Err(()), Ok(_)) => panic!("{at}: accepted damaged input"),
                }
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
    let mut scratch = Scratch::default();
    for (what, gz) in cases() {
        for chunk in [16_384, 65_536, 262_144, 1 << 20] {
            assert!(
                check(what, &gz, chunk, &mut scratch),
                "{what}: the oracle refused it"
            );
        }
    }
}

/// A file of one member with a dynamic block in every 64 KiB is cut just where M3a cuts it.
#[test]
fn an_ordinary_file_is_decoded_as_m3a_does() {
    let mut r = Rng(3);
    let gz = member(&text(&mut r, 3_000_000), 6);
    for t in THREADS {
        for chunk in [65_536, 262_144] {
            for fresh in [true, false] {
                let (out, was) = qualified(fresh, &gz, t, chunk).unwrap();
                for rep in [ALL, Repairs::NONE] {
                    let (now, st) =
                        counted(rep, fresh, &gz, t, chunk, &mut Scratch::default()).unwrap();
                    assert!(now == out);
                    assert_eq!(
                        [
                            st.members,
                            st.chunks_found,
                            st.chunks_kept,
                            st.fp_recoveries
                        ],
                        was
                    );
                    assert_eq!(st.stretches, 1);
                    assert!(st.chunks_kept > 1);
                }
            }
        }
    }
}

/// The work on a file of many members is in proportion to it: M3a looked for chunks in all of the rest
/// of the file for each member. These have two blocks each, so that it finds some.
#[test]
fn many_members_are_searched_once() {
    watchdog();
    let mut r = Rng(23);
    let (mut gz, mut raw) = (Vec::new(), Vec::new());
    for i in 0..300 {
        let one = text(&mut r, 60_000);
        let mut m = member(&one, 6);
        if i % 2 == 0 {
            // an empty stored block that isn't the last, then the member's one block
            m.splice(10..10, [0, 0, 0, 0xff, 0xff]);
        }
        gz.extend(m);
        raw.extend(one);
    }
    assert!(oracle(&gz).as_deref() == Ok(&raw[..]));
    for fresh in [true, false] {
        let (out, st) = counted(ALL, fresh, &gz, 4, 65_536, &mut Scratch::default()).unwrap();
        assert!(out == raw, "fresh {fresh}");
        assert_eq!(
            (st.members, st.stretches, st.chunks_found),
            (300, 300, 300),
            "fresh {fresh}"
        );
    }
}

/// Members much longer than those before them, and gzip files stored inside a member, whose headers
/// are taken for the next member's: the search is cut short, and goes on.
#[test]
fn a_member_longer_than_it_seemed_is_exact() {
    watchdog();
    let mut r = Rng(29);
    let mut inner = r.bytes(3000);
    for _ in 0..40 {
        inner.extend(member(&text(&mut r, 40_000), 6));
    }
    inner.extend(r.bytes(2_000_000));
    let nested = member(&inner, 0);
    let sizes: Vec<Vec<u8>> = [10, 3_000_000, 100, 700_000, 6_000_000, 1]
        .map(|n| member(&text(&mut r, n), 6))
        .into();
    for (what, gz) in [
        ("nested", nested.clone()),
        ("nested twice", [nested.clone(), nested].concat()),
        ("of all sizes", sizes.concat()),
    ] {
        let mut scratch = Scratch::default();
        for chunk in [16_384, 65_536, 262_144] {
            assert!(check(what, &gz, chunk, &mut scratch), "{what}");
            let (_, st) = counted(ALL, true, &gz, 4, chunk, &mut scratch).unwrap();
            assert!(st.stretches > st.members, "{what}, chunk {chunk}: {st:?}");
        }
    }
}

/// A false start whose data comes to a false end of the member: pass 1 stops there, and must take up
/// the chunks after it again.
#[test]
fn a_false_end_of_the_member_is_passed() {
    watchdog();
    let mut r = Rng(31);
    // Noise, stored, with a whole DEFLATE stream (two dynamic blocks, the second its last) now and then
    let mut inner = Vec::new();
    for _ in 0..12 {
        inner.extend(r.bytes(70_000));
        let one = compress_to_vec(&text(&mut r, 150_000), 6);
        assert_eq!(one[0] & 7, 0b100, "a dynamic block, not the last");
        inner.extend(one);
    }
    let gz = member(&inner, 0);
    let mut scratch = Scratch::default();
    for chunk in [16_384, 65_536, 100_000] {
        assert!(check("false ends", &gz, chunk, &mut scratch));
        let (_, st) = counted(ALL, true, &gz, 1, chunk, &mut scratch).unwrap();
        assert!(st.fp_recoveries > 0, "{st:?}");
    }
}

#[test]
fn every_kind_of_damage_is_an_error() {
    watchdog();
    let mut scratch = Scratch::default();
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
            damaged += usize::from(!check(&what, &b, 65_536, &mut scratch));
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
        assert!(!check(what, &fixed(bits), 65_536, &mut scratch), "{what}");
        damaged += 1;
    }
    assert!(!check("nothing", b"", 65_536, &mut scratch));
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
    let mut scratch = Scratch::default();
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
                for chunk in [16_384, 65_536] {
                    let what = format!(
                        "{} bytes, then {before}, then {over} too far",
                        earlier.len()
                    );
                    assert_eq!(
                        check(&what, &gz, chunk, &mut scratch),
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
    let mut scratch = Scratch::default();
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
            for t in THREADS {
                for fresh in [true, false] {
                    let got = decode(ALL, fresh, &gz, t, 65_536, &mut scratch);
                    let at = format!("{what} after {before} bytes, {t} threads, fresh {fresh}");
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
                    // (what it guards against: M3a takes every one of them)
                    decode(Repairs::NONE, fresh, &gz, t, 65_536, &mut scratch).unwrap();
                }
            }
        }
    }
}

/// Random streams, whole and damaged: every repair agrees with the oracle everywhere, and M3a
/// refuses what they refuse.
/// The kernel's fast loop refills up to twice a turn. M3a leaves room for one, so a file cut short in the
/// wrong place is a panic in fresh output and a hang in the stream.
#[test]
fn a_file_cut_anywhere_is_an_error() {
    watchdog();
    let mut r = Rng(0x5eed_000c);
    let mut scratch = Scratch::default();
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
            for (fresh, t) in [(true, 1), (false, 2)] {
                let got = decode(ALL, fresh, gz, t, 65_536, &mut scratch);
                assert!(
                    got.as_ref().is_err_and(|e| e != "PANIC"),
                    "level {level}, {cut} bytes cut, fresh {fresh}"
                );
            }
        }
    }
}

#[test]
fn random_input() {
    watchdog();
    let var = |k: &str, d: u64| std::env::var(k).map_or(d, |v| v.parse().unwrap());
    let (n, mut r) = (
        var("M3A_CASES", 150),
        Rng(var("M3A_SEED", 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
    );
    let mut scratch = Scratch::default();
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
        let chunk = [16_384, 32_768, 65_536, 262_144][r.below(4)];
        if gz.get(..4) != Some(&[0x1f, 0x8b, 8, 0]) || flagged(&gz) {
            continue; // (the oracle knows plain headers alone)
        }
        if check(&format!("case {i}"), &gz, chunk, &mut scratch) {
            valid += 1;
            continue;
        }
        refused += 1;
        for fresh in [true, false] {
            assert!(
                qualified(fresh, &gz, 4, chunk).is_err(),
                "M3a accepted damaged input"
            );
        }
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
fn a_sink_that_fails_is_an_error_and_the_buffers_are_good_again() {
    watchdog();
    let mut r = Rng(11);
    let raw = payload(&mut r, 2_000_000);
    let gz = member(&raw, 6);
    let padded = pad_input(&gz);
    let mut scratch = Scratch::default();
    for t in THREADS {
        for left in [0, 1, 40_000, 700_000, 1_900_000] {
            let mut sink = Full { left };
            let got = decode_stream(
                &padded,
                gz.len(),
                t,
                65_536,
                t + 2,
                &mut sink,
                &mut scratch,
                ALL,
            );
            assert!(got.is_err(), "{t} threads, room for {left}");
            let after = decode(ALL, false, &gz, t, 65_536, &mut scratch);
            assert!(
                after.as_deref() == Ok(&raw[..]),
                "{t} threads, after room for {left}"
            );
        }
    }
}

/// M3a waited for ever in both of these.
#[test]
fn a_sink_that_panics_ends_the_decode() {
    struct Bomb(usize);
    impl Write for Bomb {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            assert!(self.0 > b.len(), "the sink's own panic");
            self.0 -= b.len();
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    watchdog();
    let gz = member(&text(&mut Rng(37), 3_000_000), 6);
    let padded = pad_input(&gz);
    for t in THREADS {
        let mut scratch = Scratch::default();
        let r = catch_unwind(AssertUnwindSafe(|| {
            decode_stream(
                &padded,
                gz.len(),
                t,
                65_536,
                t + 2,
                Bomb(900_000),
                &mut scratch,
                ALL,
            )
        }));
        assert!(r.is_err(), "{t} threads");
        PROGRESS.fetch_add(1, Ordering::Relaxed);
        decode(ALL, false, &gz, t, 65_536, &mut scratch).unwrap();
    }
}

/// The same while the thread unwinds already, when its panics look no different.
#[test]
fn a_sink_that_panics_while_unwinding_ends_the_decode() {
    struct Bad;
    impl Write for Bad {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            panic!("on purpose, in the sink")
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    struct Late<'a>(&'a [u8]);
    impl Drop for Late<'_> {
        fn drop(&mut self) {
            let (len, padded) = (self.0.len(), pad_input(self.0));
            let r = catch_unwind(AssertUnwindSafe(|| {
                decode_stream(
                    &padded,
                    len,
                    3,
                    16_384,
                    5,
                    Bad,
                    &mut Scratch::default(),
                    ALL,
                )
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
            let got = decode(ALL, false, &gz, 3, 16_384, &mut Scratch::default());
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
fn a_scratch_serves_fewer_threads_and_other_repairs() {
    watchdog();
    let raw = text(&mut Rng(41), 3_000_000);
    let gz = member(&raw, 6);
    let mut scratch = Scratch::default();
    for (t, rep) in [
        (10, ALL),
        (2, ALL),
        (4, Repairs::NONE),
        (1, ALL),
        (20, ALL),
        (3, Repairs::NONE),
    ] {
        assert!(decode(rep, false, &gz, t, 65_536, &mut scratch).as_deref() == Ok(&raw[..]));
    }
}

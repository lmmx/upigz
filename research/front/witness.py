"""Untimed history, storage and traffic checks on disposable decoder copies.

The scalar reference keeps all symbols, deliberately outside the decoder.
The checks and counters never occur in the binaries whose memory we report.
"""
import csv
import io
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

CORPORA = ('wd-256', 'silesia')
ARMS = ('base', 'cursor', 'cand')
FIELDS = ('chunk out literals commands blocks lit_cap cmd_cap lit_crc cmd_crc phi_crc '
          'markers paired single init_bytes extra_capacity rewinds grouped_worker grouped_head '
          'extra_match_symbol extra_match_worker extra_match_head extra_lit_worker extra_lit_head')
COLUMNS = FIELDS.split()
STATS = '''
use std::sync::atomic::{AtomicUsize,Ordering};
pub(super) static PAIRS: AtomicUsize=AtomicUsize::new(0);
pub(super) static SINGLES: AtomicUsize=AtomicUsize::new(0);
pub(super) static REWINDS: AtomicUsize=AtomicUsize::new(0);
pub(super) static INIT: AtomicUsize=AtomicUsize::new(0);
pub(super) static GROUPS: AtomicUsize=AtomicUsize::new(0);
pub(super) static MATCH: AtomicUsize=AtomicUsize::new(0);
pub(super) static LITS: AtomicUsize=AtomicUsize::new(0);
fn take(v:&AtomicUsize)->usize {v.swap(0,Ordering::Relaxed)}
'''
REFERENCE = '''
            // Preserve literal and marker identities across self-references.
            let mut symbols: Vec<u16> = (0..WINDOW).map(|j| 256 + j as u16).collect();
            let mut lp = 0;
            for &word in &tok.cmds {
                let run = if word >= replay::LIT_ONLY_TAG {
                    word & replay::MAX_LIT_ONLY
                } else {word >> 23} as usize;
                symbols.extend(tok.lits[lp..lp+run].iter().map(|&x| u16::from(x)));
                lp += run;
                if word < replay::LIT_ONLY_TAG {
                    let d = (word & 32767) as usize + 1;
                    for _ in 0..((word>>15)&255)+3 {
                        symbols.push(symbols[symbols.len()-d]);
                    }
                }
            }
            assert_eq!(lp, tok.lits.len());
            assert_eq!(symbols.len(), WINDOW + tok.out_len);
            assert_eq!(&phi[..], &symbols[tok.out_len..]);
            let sym_surplus = take(&MATCH);
            for v in [tok.lits.len(),tok.cmds.len()] {
                image.write_all(&(v as u64).to_le_bytes()).unwrap();
            }
            image.write_all(&tok.lits).unwrap();
            image.write_all(bytemuck::cast_slice(&tok.cmds)).unwrap();
            image.write_all(bytemuck::cast_slice(&phi[..])).unwrap();
            let lane_cap = tok.lits.capacity() + 4 * tok.cmds.capacity();
            assert_eq!(lane_cap,tok.capacity_bytes());
'''
REPORT = '''
            let counts = [
                i,len,tok.lits.len(),tok.cmds.len(),tok.blocks as usize,
                tok.lits.capacity(),tok.cmds.capacity(),crc32fast::hash(&tok.lits) as usize,
                crc32fast::hash(bytemuck::cast_slice(&tok.cmds)) as usize,
                crc32fast::hash(bytemuck::cast_slice(&phi[..])) as usize,markers,
                take(&PAIRS),take(&SINGLES),take(&INIT),
                lane_cap - tok.lits.len() - 4*tok.cmds.len(),take(&REWINDS),
                grouped,take(&GROUPS),sym_surplus,worker_match,take(&MATCH),worker_lit,take(&LITS)
            ];
            println!("{counts:?}");
'''
SNAP = '''
    let touched = if len <= dist || dist >= 64 {
        len.next_multiple_of(64).min(288)
    } else if dist >= 8 {len.next_multiple_of(8)} else {len};
    for i in 0..len {assert!(block[at+i] == block[source+i%dist]);}
    // Snapshot-only surplus is dead after the live prefix.
    for x in &mut block[at+len..at+touched] {*x = !*x;}
    super::stages::MATCH.fetch_add(
        std::mem::size_of::<T>() * (touched-len) * 2, std::sync::atomic::Ordering::Relaxed);
'''


def patch(s, old, new, n=1):
    assert s.count(old) == n, (old, s.count(old))
    return s.replace(old, new)


def build(src, work, arm, p):
    work.mkdir()
    shutil.copytree(src / 'src', work / 'src')
    for f in ('Cargo.toml', 'Cargo.lock'):
        shutil.copy(src / f, work)
    dec = work/'src/decode'
    path = dec/'tokens.rs'
    s = path.read_text()
    s = patch(s, 'let mut retired = ring.total_out',
              '''assert_eq!(ring.buf.len(), 3*WINDOW);
        assert_eq!(ring.buf.capacity(), 3*WINDOW);
        let mut retired = ring.total_out''')
    k = 'buf.copy_within(o - WINDOW..o, 0);'
    s = patch(s, k, k+'super::stages::REWINDS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);', 2)
    if arm != 'base':
        s = patch(s, 'lits.resize(end, 0);', '''
                    let cap = lits.capacity();
                    assert!((lp+6..=cap).contains(&end));
                    super::stages::INIT.fetch_add(end-lits.len(),std::sync::atomic::Ordering::Relaxed);
                    lits.resize(end, 0x5a);
                    assert_eq!(cap, lits.capacity());''')
        s = patch(s, 'buf[o..o + 2].copy_from_slice(&pair);', '''
                    buf[o..o + 2].copy_from_slice(&pair);
                    if n==2 {
                        super::stages::PAIRS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                    } else {
                        super::stages::SINGLES.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                        buf[o+1] ^= 0xffff;
                        lits[lp+1] ^= 0xff;
                    }''')
    path.write_text(s)
    path = dec/'replay.rs'
    s = path.read_text()
    s = patch(s, '*dw = *lw;', '''*dw = *lw;
                    dw[lit_run..].fill(0xaa);
                    super::stages::LITS.fetch_add(2*(8-lit_run),std::sync::atomic::Ordering::Relaxed);''', 2)
    if arm != 'base':
        s = patch(s, 'cursor += run;', '''
            block[cursor+run..cursor+16].fill(0xee);
            super::stages::LITS.fetch_add(2*(16-run),std::sync::atomic::Ordering::Relaxed);
            super::stages::GROUPS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            cursor += run;''')
        for name in ('snapshot', 'copy_groups'):
            k = 'fn '+name+'<T: Copy'
            s = patch(s, k, k+'+Eq+std::ops::Not<Output=T>')
        k = '\n}\n\n#[inline(never)]\nfn overlap'
        s = patch(s, k, SNAP+k)
    else:
        # Count the release groups with the original copy ordering.
        k = '    if dist >= W {'
        s = patch(s, k, '''
    let touched = if dist>=W {len.next_multiple_of(64).min(288)}
        else if dist>=8 {len.next_multiple_of(8)} else {len};
    super::stages::MATCH.fetch_add(
        std::mem::size_of::<T>() * (touched-len)*2,std::sync::atomic::Ordering::Relaxed);
''' + k)
    path.write_text(s)
    script = (p/'stages.rs').read_text()
    script = patch(script, '/// Checks every', STATS+'/// Checks every')
    script = patch(script, 'let (win, hist) =', REFERENCE+'let (win, hist) =')
    script = patch(script, 'head_out.clear();','''let worker_match=take(&MATCH);
            let worker_lit=take(&LITS);
            let grouped=take(&GROUPS);
            head_out.clear();''')
    script = patch(script, 'let markers = phi.iter().filter(|&&x| x >= 256).count();',
                   'let markers = phi.iter().filter(|&&x| x >= 256).count();'+REPORT)
    script = patch(script, '256 << 10, STORED_AFTER', 'args[4].parse().unwrap(), STORED_AFTER')
    script = patch(script, 'let mut bins =', """
    use std::io::Write;
    let mut image = std::fs::File::create(&args[5]).unwrap();
    let mut bins =""")
    tools = work / 'research/decode_budget'
    tools.mkdir(parents=True)
    (tools/'stages.rs').write_text(script)
    shutil.copy(p/'stages.sh', tools)
    subprocess.run(['bash', tools/'stages.sh', work, work/'build', work/'probe'], check=True)


def capture(s, dest):
    dest.mkdir()
    for arm in ARMS:
        src = s/'upigz-0.1.5' if arm == 'base' else s/'grid'/arm
        work = s/('witness-'+arm)
        build(src, work, arm, Path(os.environ['P']))
        for corpus in CORPORA:
            for kib in (256, 1024):
                image = work/f'{corpus}-{kib}.tape'
                res = subprocess.run([work/'probe', s/'corpus'/(corpus+'.gz'),
                                      s/'corpus'/(corpus+'.raw'), '0', str(kib << 10), image],
                                     capture_output=True, text=True)
                assert res.returncode == 0 and res.stderr.startswith('exact '), res.stderr
                if arm != 'base':
                    subprocess.run(['cmp', s/'witness-base'/image.name, image], check=True)
                with image.open('rb') as stream:
                    sha = hashlib.file_digest(stream,'sha256').hexdigest()
                (dest/f'{arm}-{corpus}-{kib}.sha256').write_text(sha+'\n')
                lines = res.stdout.splitlines()
                assert lines[0].startswith('round,chunk,')
                with (dest/f'{arm}-{corpus}-{kib}.csv').open('x') as f:
                    writer = csv.writer(f, lineterminator='\n')
                    writer.writerow(COLUMNS)
                    for line in lines[1:]:
                        vals = json.loads(line)
                        assert len(vals) == len(COLUMNS)
                        writer.writerow(vals)


def summary(dest):
    all_data = {}
    for corpus in CORPORA:
        for kib in (256, 1024):
            baseline = None
            for arm in ARMS:
                data = list(csv.DictReader(io.StringIO((dest/f'{arm}-{corpus}-{kib}.csv').read_text())))
                rows = [{k:int(v) for k,v in r.items()} for r in data]
                assert list(rows[0]) == COLUMNS and len(rows) > 20
                assert [r['chunk'] for r in rows] == list(range(len(rows)))
                if kib == 256:
                    assert len(rows) == (153 if corpus == 'wd-256' else 260)
                for row in rows:
                    assert min(row.values()) >= 0 and row['lit_cap'] >= row['literals']
                    assert row['cmd_cap'] >= row['commands']
                    assert row['extra_capacity'] == row['lit_cap'] + row['cmd_cap']*4 - row['literals'] - row['commands']*4
                if baseline is None:
                    baseline = rows
                # Capture required cmp on framed data including the unbound histories.
                pin = (dest/f'{arm}-{corpus}-{kib}.sha256').read_text().strip()
                assert len(bytes.fromhex(pin)) == 32 and pin == (dest/f'base-{corpus}-{kib}.sha256').read_text().strip()
                match = [k for k in COLUMNS[:11] if k not in ('lit_cap','cmd_cap')]
                assert all(x[k] == y[k] for x,y in zip(rows,baseline,strict=True) for k in match)
                agg = {k:sum(r[k] for r in rows) for k in COLUMNS if 'crc' not in k and k != 'chunk'}
                assert agg['out'] == (268385295 if corpus == 'wd-256' else 211957760)
                if arm != 'base':
                    assert all(agg[k] > 0 for k in ('paired','single','grouped_worker','grouped_head'))
                agg.update(tape_sha256=pin,chunks=len(rows),
                           max_capacity=max(r['lit_cap']+4*r['cmd_cap'] for r in rows),
                           cap_changes=sum((x['lit_cap'],x['cmd_cap']) != (y['lit_cap'],y['cmd_cap'])
                                           for x,y in zip(rows,baseline,strict=True)))
                all_data[f'{corpus}/{kib}/{arm}'] = agg
    return all_data


if __name__ == '__main__':
    assert __debug__
    dest = Path(sys.argv[1])
    if sys.argv[2:] == ['collect']:
        capture(Path(os.environ['S']),dest)
    print(json.dumps(summary(dest),indent=2))

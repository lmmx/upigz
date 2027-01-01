"""Build a disposable block-clock probe from the same-cut stage diagnostic."""
from pathlib import Path
import os
import shutil
import subprocess
import sys

name = sys.argv[1]
s = Path(os.environ['S'])
p = Path(os.environ['P'])
src = Path(sys.argv[2])
dest = s / ('clock-' + name)
dest.mkdir()
shutil.copytree(src / 'src', dest / 'src')
for f in ('Cargo.toml','Cargo.lock'):
    shutil.copy(src / f, dest / f)
path = dest / 'src/decode/tokens.rs'
code = path.read_text()
old = 'self.tables_opt(&mut b, t)?;'
assert code.count(old) == 1
code = code.replace(old, '''
                let hdr = std::time::Instant::now();
                self.tables_opt(&mut b, t)?;
                let table = hdr.elapsed().as_nanos() as u64;
                let setup = std::time::Instant::now();''')
if 'self.body::<true>' in code:
    code = code.replace('let short = self.lit', 'let short = self.lit')
    code = code.replace('lit_run = if short >= 8 {','let dense = short >= 8; if dense {')
    code = code.replace('self.body::<true>', '''}
                    let join = setup.elapsed().as_nanos() as u64;
                    let run = std::time::Instant::now();
                    lit_run = if dense {
                    self.body::<true>''')
else:
    code = code.replace('lit_run = self.body(', '''let join = setup.elapsed().as_nanos() as u64;
                let run = std::time::Instant::now();
                lit_run = self.body(''')
key = '            }\n            if last {'
assert code.count(key) == 1
code = code.replace(key, '''
                let elapsed = run.elapsed().as_nanos() as u64;
                for (n,v) in super::stages::TIMES.iter().zip([table,join,elapsed]) {
                    n.fetch_add(v, std::sync::atomic::Ordering::Relaxed);
                }
''' + key)
path.write_text(code)
stage = (p/'stages.rs').read_text()
stage = stage.replace('pub fn stages()', '''pub static TIMES: [std::sync::atomic::AtomicU64;3] =
    [const {std::sync::atomic::AtomicU64::new(0)};3];
/// Verify every chunk.
pub fn stages()''').replace('let mut carry =', '''for x in &TIMES { x.store(0, std::sync::atomic::Ordering::Relaxed); }
        let mut carry =''').replace('eprintln!("round {round}, finder1 {finder}, stages {sums:?}");',
'''let parts=TIMES.each_ref().map(|x| x.load(std::sync::atomic::Ordering::Relaxed));
            eprintln!("round {round}, finder1 {finder}, stages {sums:?}, phases {parts:?}");''')
tools = dest / 'research/decode_budget'
tools.mkdir(parents=True)
(tools/'stages.rs').write_text(stage)
shutil.copy(p/'stages.sh', tools)
subprocess.run(['bash',tools/'stages.sh',dest,dest/'work',s/(name+'-clock-stages')],check=True)

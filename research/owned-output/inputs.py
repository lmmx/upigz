"""Derive test shapes from the registered release corpora. Run from repository root."""
from pathlib import Path
import hashlib
import subprocess
import json

root = Path("corpus")
out = Path("target/owned")
out.mkdir(exist_ok=True, parents=True)
wd = (root / "wd-256.json").read_bytes()
si = (root / "silesia/silesia.tar").read_bytes()
sha = lambda x: hashlib.sha256(x).hexdigest()
assert sha(wd) == "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868"
assert sha(si) == "0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d"
m = 1 << 20
manifest = {}


def save(name, pieces, path=None):
    raw = b"".join(pieces)
    gz = (root / path).read_bytes() if path else b"".join(
        subprocess.check_output(["gzip", "-6", "-n", "-c"], input=p) for p in pieces)
    (out / name).write_bytes(raw)
    (out / (name + ".gz")).write_bytes(gz)
    manifest[name] = [len(raw), sha(raw), len(gz), sha(gz), [len(p) for p in pieces]]
    print(name, len(gz), flush=True)


save("wd256", [wd], "wd-256.json.gz")
save("sil", [si], "silesia.tar.gz")
assert manifest["wd256"][3] == "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13"
assert manifest["sil"][3] == "61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5"
for n in (4, 32, 96):
    save(f"wd{n}", [wd[:n*m]])
save("equal", [wd[:48*m], wd[48*m:96*m]])
save("eight", [wd[i*m:(i+12)*m] for i in range(0, 96, 12)])
save("tiny", [wd[:96*m], b"[]"])
save("lead", [wd[:2], wd[2:96*m]])
save("empty", [wd, b""])
save("halves", [wd[:128*m], wd[128*m:]])
save("split_sil", [si[:96*m], si[96*m:]])
(out / "inputs.json").write_text(json.dumps(manifest, indent=2) + "\n")

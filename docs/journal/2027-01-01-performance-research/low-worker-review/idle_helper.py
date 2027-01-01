"""Files on which the helper stops for good at 469b1d43: text, part of a .gz, then text, as one member.

idle_helper.py COUNTING_COMMAND OUT.gz: 40 such files, three decodes each, with the command built with
count.patch, which prints the chunks replayed and the jobs left at the end. Then the timed file to OUT.gz."""
import collections, random, subprocess, sys, zlib

text = open("/root/w/corpus/wd-256.json", "rb").read()
gz = open("/root/w/corpus/silesia.gz", "rb").read(40 << 20)


def member(b, level):
    c = zlib.compressobj(level, 8, 31)
    return c.compress(b) + c.flush()


R, stuck = random.Random(3), collections.Counter()
for _ in range(40):
    n, at = R.randrange(1 << 20, 8 << 20), R.randrange(30 << 20)
    body = text[: R.randrange(4 << 20)] + gz[at : at + n] + text[: 60 << 20]
    open("/tmp/idle.gz", "wb").write(member(body, 1))
    for _ in range(3):
        r = subprocess.run([sys.argv[1], "-p", "2", "/tmp/idle.gz"], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        stuck[b"jobs []" not in r.stderr] += 1
print("stopped for good:", stuck[True], "of", sum(stuck.values()))
n, at = 6249136, 30734007
open(sys.argv[2], "wb").write(member(text[: 3 << 20] + gz[at : at + n] + text, 6))

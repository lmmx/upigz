import random
import subprocess
import sys

rng = random.Random(15)
print(
    "file,round,arm,iteration,token_ns,window_ns,replay_ns,literals,matches,len16,len32,len64,dist32plus,dist7minus"
)
for i in range(int(sys.argv[1])):
    for name in ["wd-256.json", "silesia"]:
        arms = sys.argv[2:]
        rng.shuffle(arms)
        for arm in arms:
            cmd = ["./" + arm + "-probe", "data/" + name + ".gz"]
            for line in subprocess.check_output(cmd, text=True).splitlines():
                print(name, i, arm, line, sep=",", flush=True)

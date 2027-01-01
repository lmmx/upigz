"""Check the two exact source trees, upstream boundary and worker-start separation."""
import json
import subprocess
from pathlib import Path

BASE = '82faf6d60cc887c1d3dec695ffca30dd523f5ca1'
TOOLS = '36319fbcd16c8531236ad18d2784dff86f743d81'
START = 'ae566e455cc33c95a3b7826bc91875f8394ddbc8'
GROUP = '04b9c748844755eecd8cfa618b90923755ff3eda'
MASTER = '3ef810bc7281f93f2b152947dc9a44187fe03e63'
RUNWAY = '6c0ac33f586925d9012a4802794a25721fc17b98'
CURSOR = '332f94582a900d7c9b8258124e5525d2db51e9d5'
UPSTREAM_CHECK = 'dc81e616086d3bffbe26ee3fe453d9fcd21707c9'
START_CHECK = '10d80c736490589e12625d4c8a3f99ad8dca9638'
SINGLE = '8010a06f316e0f77e3f6c04eae04d3ae2899ada1'
SOURCES = ('src/decode/replay.rs','src/decode/replay/tests.rs',
           'src/decode/tokens.rs','src/decode/tokens/tests.rs')
HERE = Path(__file__).resolve().parent
DATA = HERE/'data'


def git(*args):
    return subprocess.check_output(['git',*args],text=True,cwd=HERE.parents[1]).strip()


def obj(head, path='src'):
    return git('rev-parse', head+':'+path)


def record():
    assert obj(BASE) == obj(TOOLS) == obj(MASTER) == 'e41cd979e57fbaff517f6beaa05e81945743b290'
    assert git('merge-base',MASTER,START) == TOOLS
    changed = git('diff','--name-only',TOOLS,START,'--','src','tests').splitlines()
    assert changed and not set(changed).intersection(SOURCES)
    result = dict(base=BASE,base_tree=obj(BASE),tools=TOOLS,prior=GROUP,master=MASTER,
                  worker_start=START,worker_start_delta=changed,
                  direct=obj(BASE,'src/decode/direct.rs'),source_delta=SOURCES)
    # Recheck the two active independent lines without combining any source.
    assert obj(UPSTREAM_CHECK) == obj(BASE)
    assert git('merge-base',UPSTREAM_CHECK,START_CHECK) == MASTER
    assert git('merge-base',START_CHECK,START) == START
    assert git('merge-base',UPSTREAM_CHECK,SINGLE) == TOOLS
    assert obj(SINGLE) == obj(SINGLE+'^')
    for key,head,expected in (('direct_candidate',SINGLE,['src/decode/direct.rs']),
                              ('worker_start_recheck',START_CHECK,changed)):
        paths=git('diff','--name-only',BASE,head,'--','src','tests').splitlines()
        assert expected==paths and not set(paths).intersection(SOURCES)
        result[key]=dict(head=head,source=obj(head),delta=paths)
    result['upstream_recheck']=UPSTREAM_CHECK
    for head, prototype in ((RUNWAY,'cb5bb6f'),(CURSOR,'a6774aa')):
        delta = git('diff','--name-only',BASE,head,'--','src','tests').splitlines()
        assert tuple(delta) == SOURCES
        assert obj(head,'src/decode/direct.rs') == result['direct']
        assert obj(head,'Cargo.lock') == obj(BASE,'Cargo.lock')
        assert obj(head,'Cargo.toml') == obj(BASE,'Cargo.toml')
        assert [obj(head,x) for x in SOURCES[::2]] == [obj(prototype,x) for x in SOURCES[::2]]
        result[head] = dict(source=obj(head), prototype=git('rev-parse',prototype),
                            files={p:obj(head,p) for p in SOURCES})
    assert obj('HEAD') == obj(CURSOR)
    assert obj(RUNWAY,SOURCES[1]) == obj(CURSOR,SOURCES[1])
    assert obj(RUNWAY,SOURCES[3]) == obj(CURSOR,SOURCES[3])
    diff = git('diff','--name-only',BASE,'HEAD').splitlines()
    assert all(x.startswith('research/front/') or x in SOURCES for x in diff)
    return result


if __name__ == '__main__':
    assert __debug__
    print(json.dumps(record(),indent=2))

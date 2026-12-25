---
authorship:
  kind: seat
  process_generation: '2'
  public_key: icC0k437WH/AFOtYeqi1Xt/eRrxqpVplx1q3S4LofTc=
  signer: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
created: 2026-12-25T01:02:17.459Z
created_by: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
id: 01MANBGNCS1N5Z028JGSGAHDX0
number: 1794292861629034
type: note
updated: 2026-12-25T01:05:12.697Z
updated_by: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
provenance:
  digest: sha256:0df15f9668372b8db78fb53945f9cb8bb6ad177fd623dd0fc21c95c479ffbe81
  frontmatter_digest: sha256:02587b7a5f79172666d544a642a0eef2b42cda4369c6ca5bd0304ef2e49b72e0
  signer: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
  sig: dMM8a6TTaFPv08zt+L18icEqM9BxvClnHl0a79pd2DUJw1LLR5D1A4PSe2i6X9p2H571eRrfYT/98ijDq5wrBA==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/10353
  event:
    id: 01MANBP1367Q8Y606WAQ0NGTD2
    sequence: 10353
    hash: 2113866e61ac73512a948569500339a5d011546ab0f4e2261f10944fbe0ecf02
---
These disposable experiments exercise assumptions in the Wormhole readiness contract, based on fe54c86f. They do not implement the feature or certify live transport. Use a development checkout on macOS with Python 3. Run without optimization so assertions are active. No operator prompts.

## Boundary examples

Save this block as target/wh-witness.py and run `python3 -I -B target/wh-witness.py`. The socket, SQLite and PTY are real. The route selection, ordering, permissions and failure schedule are tiny independent examples. SQLite is only a witness for the first-answer rule. The measured latency of a local socket pair predicts nothing about SSH.

```python
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately. https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Disposable design witnesses only. No network, product state or user credentials."""
import itertools, json, os, selectors, socket, tempfile, time, subprocess, sys
from contextlib import ExitStack
from pathlib import Path

def fanout():
    # Twenty local peers, overlapping desktop subscriptions, one stalled peer.
    with ExitStack() as stack:
        sel = stack.enter_context(selectors.DefaultSelector())
        peers = {}
        for desktop, nodes in [('D', range(20)), ('L', (0, 1))]:
            for n in nodes:
                a,b = socket.socketpair()
                stack.callback(a.close)
                stack.callback(b.close)
                a.setblocking(False)
                sel.register(a, selectors.EVENT_READ, (desktop,n))
                peers[desktop,n] = b
        peers['D',0].sendall(b'{"partial":')
        for origin,b in reversed(list(peers.items())):
            if origin != ('D',0):
                b.sendall(b'{"seat":"same","name":"Ops","seq":1}\n'*2)
        t=time.monotonic()
        buffers,seen={},{}
        while len(seen)<21 and time.monotonic()-t < 2:
            for key,_ in sel.select(.05):
                route=key.data
                data=buffers.get(route,b'')+key.fileobj.recv(64)
                *complete,buffers[route]=data.split(b'\n')
                for line in complete:
                    msg=json.loads(line)
                    seen.setdefault((*route,msg['seat']),set()).add(msg['seq'])
        assert len(seen)==21 and all(v=={1} for v in seen.values())
        assert ('D',0,'same') not in seen and ('L',0,'same') in seen
        assert len({seat for d,n,seat in seen})==1  # broken: unqualified key conflates rows
        print('partial frame isolated, 19/19 other hosts + 2/2 laptop routes, ms',round((time.monotonic()-t)*1000,2))

def writer(broken):
    # All orderings of a queued command relative to a fixed A-B-A takeover history.
    # One durable seat process, two client identities. A stale command is never reassigned.
    violations=[]
    for events in itertools.permutations('BARS'):
        if events.index('B') > events.index('A'): continue
        owner,epoch='A',1
        for e in events:
            if e in 'AB':
                owner,epoch=e,epoch+1
            else:
                admitted=owner=='A' and (broken or epoch==1)
                if admitted and epoch!=1: violations.append(''.join(events))
    return violations

def routing():
    # A selection change cannot change an already addressed answer.
    wrong=traces=0
    for target,selected,current_grant,epoch,loss in itertools.product(range(2),repeat=5):
        route=(target,'s',1,'q')
        applied={}
        # Broken control substitutes the currently selected host for the originating host.
        if target!=selected and current_grant and epoch: wrong+=1
        for op in ('phone','desktop','phone'):
            if current_grant and epoch==1: applied.setdefault(route,op)
        if loss: receipt=applied.get(route,'unknown')
        assert len(applied)==int(current_grant and epoch==1)
        if applied: assert next(iter(applied))[0]==target
        if loss and applied: assert receipt=='phone'
        traces+=1
    assert wrong==4 and traces==32
    bad=writer(True)
    assert not writer(False) and bad
    print('32 answer traces, 12 takeover schedules, stale messages admitted by broken guard',len(bad))


def race():
    import sqlite3, threading
    # The database is a disposable witness for the predicted atomic result, not product storage.
    with tempfile.TemporaryDirectory() as root:
        db=Path(root)/'replies'
        c=sqlite3.connect(db)
        c.execute('create table replies(node,seat,generation,item,op, unique(node,seat,generation,item))')
        barrier=threading.Barrier(2)
        def submit(origin):
            d=sqlite3.connect(db,timeout=5)
            for item in range(32):
                barrier.wait(timeout=5)
                with d:
                    d.execute('insert or ignore into replies values(?,?,?,?,?)',(7,'same',1,item,origin))
            d.close()
        from concurrent.futures import ThreadPoolExecutor
        with ThreadPoolExecutor(2) as pool:
            list(pool.map(submit,['phone','desktop']))
        c.close()
        c=sqlite3.connect(db)
        rows=c.execute('select item,op from replies').fetchall()
        assert len(rows)==32 and len(dict(rows))==32
        with c:
            for item,op in rows:
                c.execute('insert or ignore into replies values(?,?,?,?,?)',(7,'same',1,item,op))
            c.execute('insert into replies values(8,"same",1,0,"desktop")')
        assert c.execute('select count(*) from replies').fetchone()==(33,)
        c.close()
        print('32 simultaneous answer races, 32 replays after reopen, 1 independent host: 33 effects')


def pages():
    rows=[dict(node=i,seat=j,title='Ops '*41) for i in range(20) for j in range(30)]
    wire=lambda x:json.dumps({'seats':x,'cursor':len(x)}).encode()+b'\n'
    assert len(wire(rows))>65536
    chunks=[[]]
    for row in rows:
        if len(chunks[-1])==128 or len(wire(chunks[-1]+[row]))>49152:
            chunks.append([])
        chunks[-1].append(row)
    assert all(len(wire(c))<=49152 for c in chunks)
    assert [r for c in chunks for r in c]==rows
    print(len(rows),'rows',len(wire(rows)),'bytes in',len(chunks),'bounded pages')

def pty_trial(fence):
    import termios, fcntl, tty, struct, select
    master,slave=os.openpty()
    try:
        tty.setraw(slave)
        current=('A',3)
        for epoch,width,data in [(3,120,b'new'),(1,80,b'old')]:
            if fence and ('A',epoch)!=current: continue
            fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack('HHHH',24,width,0,0))
            os.write(master,data)
        buf=b''
        while len(buf)<(3 if fence else 6) and select.select([slave],[],[],1)[0]:
            buf+=os.read(slave,80)
        cols=struct.unpack('HHHH',fcntl.ioctl(slave,termios.TIOCGWINSZ,b'\0'*8))[1]
        return cols,buf
    finally:
        os.close(master)
        os.close(slave)

def check_pty():
    assert pty_trial(False)==(80,b'newold')
    assert pty_trial(True)==(120,b'new')
    print('PTY control 80 newold, fenced 120 new')


def policies():
    # Five necessary conditions on a forwarded answer, tested by single-guard removals.
    from itertools import product
    def admit(visible,answer,forward,online,fresh):
        if not visible or not answer: return False
        if not forward or not online: return False
        return fresh
    vectors=list(product([False,True],repeat=5))
    assert sum(admit(*v) for v in vectors)==1
    for i in range(5):
        v=[True]*5
        v[i]=False
        assert not admit(*v) and all(v[:i]+v[i+1:])
    print('forwarded answer: 32 combinations, 5 missing checks detected')

def resume():
    # Every ordering of two events, a duplicate and a stale event from before restart.
    for trace in itertools.permutations([(1,1),(1,2),(1,1),(0,3)]):
        delivered=[]
        for epoch,seq in trace:
            if epoch!=1 or seq<=len(delivered): continue
            if seq>len(delivered)+1:
                delivered=[1,2] # simulated authoritative snapshot at cursor 2
            else: delivered.append(seq)
        assert delivered==[1,2]
    print('24 cursor permutations incl. duplicate, gap and stale epoch')


def forwarded(enabled,online,desktop,group,swarm,action,epoch):
    # Test fixture for scope intersection and exact object ownership.
    required={'summary':'view','questions':'view','follow':'view','answer':'answer','answer_status':'answer'}
    return (enabled and online and epoch==2 and group is not None
            and group[0] is not None and group[0]==swarm
            and required.get(action) in desktop & group[1])
def boundaries():
    both={'view','answer'}
    q=[True,True,both,('Sales',both),'Sales','answer',2]
    assert forwarded(*q)
    for index,value in [(0,False),(1,False),(2,{'view'}),(3,None),(3,('Sales',{'view'})),
                        (3,(None,both)),(4,'Ops'),(6,1)]:
        v=q.copy()
        v[index]=value
        assert not forwarded(*v)
    for action in ('input','resize','spawn','steer','harness','stop'):
        assert not forwarded(True,True,both|{'control'},('Sales',both|{'control'}),'Sales',action,2)
    # Key collision and independent revocation witness
    def registry(keys): return dict(zip(keys,('Sales','Ops')))
    assert len(registry(('k','k')))==1
    keys=registry(('k1','k2'))
    del keys['k1']
    assert keys=={'k2':'Ops'}
    print('14 forbidden forwards rejected, independent grant removal')

if __name__=='__main__':
    fanout()
    routing()
    race()
    pages()
    check_pty()
    policies()
    resume()
    boundaries()
```

## Owner isolation

Save as target/wh-owners.py. Run `python3 -I -B target/wh-owners.py ~/Applications/Singularity.app/Contents/MacOS/bboxy450-singularity` or supply the executable from make build-node. Pass 20 after the executable to scale from 2 to 20. It starts isolated unattended processes and terminates only those processes. It never reads a live account. A successful exit checks independently owned state, a stable sibling after shutdown, and clean exit. It says nothing about the proposed attach protocol.

```python
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately. https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Disposable design witnesses only. No network, product state or user credentials."""
import os, tempfile, time, subprocess, sys
from contextlib import ExitStack
from pathlib import Path

# Adapted from bboxy450-singularity scripts/test-node.py
# https://github.com/bboxy450/bboxy450-singularity/blob/fe54c86fb1331e067dc7db9ddb70f522751ff212/scripts/test-node.py
binary=Path(sys.argv[1]).resolve(strict=True)
def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try: proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            raise
    assert proc.returncode==0, proc.returncode

count=int(sys.argv[2]) if len(sys.argv)>2 else 2
assert count in (2,20)
with ExitStack() as stack:
    procs=[]
    for i in range(count):
        root=Path(stack.enter_context(tempfile.TemporaryDirectory(prefix='wh-',dir='/tmp'))).resolve()
        run=root/'run'
        env={'HOME':str(root),'PATH':str(binary.parent)+':/usr/bin:/bin','SHELL':'/bin/zsh','ZDOTDIR':str(root),'BBOXY_RUN_DIR':str(run)}
        subprocess.run(['git','init','-q',str(root)],env=env,check=True)
        out=stack.enter_context((root/'log').open('wb'))
        proc=subprocess.Popen([binary,'node','--no-ctl','--run-dir',run,'--repository',root,'--unattended','--test-account',root/'test'],cwd=root,env=env,stdin=subprocess.DEVNULL,stdout=out,stderr=out)
        stack.callback(stop,proc)
        procs.append((proc,run))
        deadline=time.monotonic()+8
        while time.monotonic()<deadline and proc.poll() is None and not (run/'logic.log').is_file():
            time.sleep(.1)
        deadline=time.monotonic()+25
        while proc.poll() is None and time.monotonic()<deadline:
            if (run/'mux.sock').is_socket() and all((run/(owner+'.owner.json')).is_file() for owner in ['logic','supervisor']): break
            time.sleep(.1)
        assert (run/'mux.sock').is_socket()
        assert not (run/'gui.endpoint').exists()
        print('private headless',i,'ready',flush=True)
        assert proc.poll() is None
    def owners(run):
        return [(run/(owner+'.owner.json')).read_bytes() for owner in ['logic','supervisor']]
    snapshots=[tuple(owners(run)) for _,run in procs]
    assert len(set(snapshots))==count
    stop(procs[0][0])
    time.sleep(1)
    for i,(proc,run) in enumerate(procs[1:],1):
        assert proc.poll() is None and tuple(owners(run))==snapshots[i]
        assert (run/'mux.sock').is_socket()
    print(count-1,'other owners and sockets remained stable')
print(count,'stopped gracefully')
```

## Reproducing the macOS prerequisite

At fe54c86f the installed desktop executable supports node mode. A clean `make build-node` also attempts a desktop-free build. On the test Mac that path failed while compiling settings and the restart command. In a disposable worktree, gate `pub mod settings` in crates/bboxy450-term/src/lib.rs on the desktop feature, like the neighboring restart module. In crates/bboxy450-term/src/ctl/app.rs keep the existing AppRestart arm under the same condition and return a desktop-required error for that verb otherwise. This describes the four-line experiment only. It changes no transport behavior. The repository still needs its own reviewed prerequisite fix and clean build before enabling the first slice.

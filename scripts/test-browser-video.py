#!/usr/bin/env python3
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# LicenseRef-bboxy450-Software-License-1.0-Draft. Keep accurate reuse credit.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Actual private media host, no network, real encoded frames."""
import ctypes as C
import secrets
import json
import os
from pathlib import Path
import subprocess
import tempfile
import signal

# Record an original two-colour canvas and silent audio in memory. Decoding the
# resulting MP4 must advance frames, not just claim support in canPlayType.
PLAY = """(async () => {
 const canvas=document.createElement('canvas'), c=canvas.getContext('2d');
 const s=canvas.captureStream(24), audio=new AudioContext();
 document.body.append(canvas);
 const sink=audio.createMediaStreamDestination();
 const silent=audio.createConstantSource();silent.offset.value=0;
 silent.connect(sink);silent.start();await audio.resume();
 s.addTrack(sink.stream.getAudioTracks()[0]);
 const mimeType='video/mp4;codecs="avc1.42001E,mp4a.40.2"';
 if (!MediaSource.isTypeSupported(mimeType)) throw Error('no H264/AAC MSE');
 const r=new MediaRecorder(s,{mimeType}), parts=[];
 r.ondataavailable=e=>parts.push(e.data);
 const done=new Promise(ok=>r.onstop=ok);
 r.start();
 for(let i=0;i<18;i++){
   c.fillStyle=i%2?'red':'blue';c.fillRect(0,0,300,150);
   await new Promise(ok=>setTimeout(ok,50));
 }
 r.stop();await done;
 const v=document.body.appendChild(document.createElement('video'));
 v.muted=true; v.src=URL.createObjectURL(new Blob(parts,{type:'video/mp4'}));
 await v.play();await new Promise(ok=>setTimeout(ok,550));
 return [v.currentTime,v.getVideoPlaybackQuality().totalVideoFrames,v.videoWidth];
})()"""


def connect(proc):
    # Mirror browser_surface.rs, with a real receive right and a bounded wait.
    lib=C.CDLL(None)
    task=C.c_uint.in_dll(lib,"mach_task_self_")
    bootstrap=C.c_uint.in_dll(lib,"bootstrap_port")
    port=C.c_uint()
    assert lib.mach_port_allocate(task,1,C.byref(port))==0
    assert lib.mach_port_insert_right(task,port,port,20)==0
    name='bboxy.browser.'+secrets.token_hex(13).upper()
    assert lib.bootstrap_register(bootstrap,name.encode(),port)==0
    ticket='0'*25+'1'
    for message in [dict(kind='view',stream=[name,ticket],width=640,height=480,scale=1),
                    dict(kind='hide',ticket='0'*26)]:
        print(TAG + json.dumps({'pane':message}),file=proc.stdin,flush=True)
    def receive():
        data=C.create_string_buffer(256)
        assert lib.mach_msg(data,0x102,0,256,port,3000,0)==0, 'missing pane frame'
        assert data.raw[20:24]==b'FXBB' and int.from_bytes(data.raw[40:56],'big')==1
        lib.mach_msg_destroy(data)
    return receive


TAG='0'*25+'1 '

def run(root):
    subprocess.run(['sh','scripts/bundle-browser.sh','video',str(root)],check=True)
    host=root/'Contents/MacOS/bboxy450-browser-video'
    profile=root/'private'
    profile.mkdir()
    def launch(profile):
        proc=subprocess.Popen([host,'browser-host',profile],stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,env={'HOME':str(profile),'PATH':'/usr/bin:/bin'},
            start_new_session=True, text=True)
        print(TAG+'open',file=proc.stdin,flush=True)
        return proc
    proc=launch(profile)
    def read():
        line=proc.stdout.readline()
        assert line, proc.poll()
        assert line.startswith(TAG)
        return json.loads(line[27:])
    def command(i,method,**params):
        print(TAG + json.dumps(dict(id=i,method=method,params=params)),file=proc.stdin,flush=True)
        while True:
            msg=read()
            if msg.get('id')==i:
                assert 'error' not in msg,msg
                return msg['result']
    try:
        assert read()['method']=='BBoxy.browserReady'
        ua=command(7,'Runtime.evaluate',expression='navigator.userAgent')['result']['value']
        assert 'HeadlessChrome' not in ua,ua
        command(8,'Emulation.setFocusEmulationEnabled',enabled=True)
        command(1,'Page.enable')
        command(4,'Page.setLifecycleEventsEnabled',enabled=True)
        command(5,'Page.navigate',url='data:text/html,<body style="height:3000px">feed</body>')
        while True:
            event=read()
            if event.get('method')=='Page.loadEventFired':
                break
        receive=connect(proc)
        assert command(9,'Runtime.evaluate',expression='document.hasFocus() && !document.hidden')['result']['value']
        print(TAG + json.dumps({'pane':dict(kind='wheel',x=24,y=24,modifiers=0,dx=0,dy=-120)}),
              file=proc.stdin,flush=True)
        data=command(2,'Runtime.evaluate',expression=PLAY,awaitPromise=True,returnByValue=True,userGesture=True)
        assert 'exceptionDetails' not in data,data
        t,frames,width,*_=data['result']['value']
        receive(); receive()
        assert t>0.1 and frames>=3 and width==300,(t,frames,width)
        print('H264 + AAC playback',t,frames,width)
        assert command(6,'Runtime.evaluate',expression='scrollY')['result']['value']>0
        assert command(3,'Page.captureScreenshot')['data'].startswith('iVBOR')
        url='https://login.example.invalid/'
        assert command(10,'Network.setCookie',url=url,name='login',value='yes')['success']
        def cookies():
            return {c['name']:c['value'] for c in command(11,'Network.getCookies',urls=[url])['cookies']}
        assert cookies()=={'login':'yes'}
        # A second target shares the login but owns its CDP results, even
        # when both seats use the same numeric command ID.
        sibling='0'*25+'2 '
        print(sibling+'open',file=proc.stdin,flush=True)
        while True:
            line=proc.stdout.readline()
            assert line
            if line.startswith(sibling) and json.loads(line[27:]).get('method')=='BBoxy.browserReady':
                break
        for tag in (TAG,sibling):
            print(tag+json.dumps(dict(id=12,method='Runtime.evaluate',
                  params={'expression':'location.href'})),file=proc.stdin,flush=True)
        pages={}
        while len(pages)<2:
            line=proc.stdout.readline()
            msg=json.loads(line[27:])
            if msg.get('id')==12:
                pages[line[:27]]=msg['result']['result']['value']
        assert pages[TAG].startswith('data:text/html') and pages[sibling]=='about:blank',pages
        print(sibling+'close',file=proc.stdin,flush=True)
        other=root/'other'
        other.mkdir()
        for directory,expected in [(other,{}),(profile,{'login':'yes'})]:
            proc.stdin.close()
            assert proc.wait(timeout=3)==0
            proc=launch(directory)
            assert read()['method']=='BBoxy.browserReady'
            actual=cookies()
            assert actual==expected,(directory,actual)
        proc.stdin.close()
        assert proc.wait(timeout=3)==0
        print('Chrome session cookie survived reopen and stayed out of the other profile')
    finally:
        if proc.poll() is None:
            os.killpg(proc.pid,signal.SIGKILL)
            proc.wait()


if __name__=='__main__':
    signal.signal(signal.SIGALRM,lambda *_: (_ for _ in ()).throw(TimeoutError()))
    signal.alarm(40)
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp))

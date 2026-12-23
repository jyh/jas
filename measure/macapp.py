"""macapp.py: the running Mac app on its FIFO side channel (console locked or not). A person's pointer on the canvas is
`gesture`, on a panel `events` (posted into the app's own queue), a picture is `shot`. Nothing is moved on screen."""
import json, os, subprocess, time
class App:
    def __init__(s, binary, repo, tag, layout=True):
        s.repo=repo; s.fifo=f"/tmp/jasfifo.{os.getpid()}.{tag}"; s.logp=s.fifo+".log"
        if os.path.exists(s.fifo): os.remove(s.fifo)
        s.p=subprocess.Popen([binary,"--title","JasHarness","--test-fifo",s.fifo],cwd=os.path.join(repo,"JasSwift","Sources"),stdout=open(s.logp,"w"),stderr=subprocess.STDOUT)
        for _ in range(200):
            if os.path.exists(s.fifo) and "listening on" in open(s.logp,errors="replace").read(): break
            if s.p.poll() is not None: raise SystemExit(f"app ended rc {s.p.returncode}: {open(s.logp).read()[-400:]}")
            time.sleep(.1)
        else: raise SystemExit("no FIFO in 20 s")
        
        for i in range(30 if layout else 0):   # a cold window on a runner is seconds late: `layout` is refused until it stands
            time.sleep(.5)
            try: s.say('layout '+s.fifo+'.lay',want='layout wrote',wait=0,t=20); break
            except SystemExit:
                if i==29: raise
    def say(s,cmd,want=None,wait=.15,t=10):
        at=os.path.getsize(s.logp)
        for _ in range(100):
            if s.p.poll() is not None: raise SystemExit(f"app ended rc {s.p.returncode} before {cmd[:80]}: {open(s.logp,errors='replace').read()[-300:]}")
            try: fd=os.open(s.fifo,os.O_WRONLY|os.O_NONBLOCK); break
            except OSError: time.sleep(.05)
        else: raise SystemExit("the app does not read its FIFO")
        os.set_blocking(fd,True)
        with os.fdopen(fd,"w",encoding="utf-8",newline="") as f: f.write(cmd+"\n")
        end=time.time()+t
        while time.time()<end:
            time.sleep(.02)
            if s.p.poll() is not None: raise SystemExit(f"app ended rc {s.p.returncode} at {cmd[:80]}: {open(s.logp,errors='replace').read()[-300:]}")
            with open(s.logp,encoding="utf-8",errors="replace") as f: f.seek(at); tail=f.read()
            if "REFUSED" in tail or "unknown command" in tail: raise SystemExit(f"REFUSED: {cmd[:120]}\n  {tail.strip()[-600:]}")
            if (want or "test-fifo: "+cmd[:40]) in tail: break
        else: raise SystemExit(f"no receipt for {cmd[:120]}\n{tail[-400:]}")
        time.sleep(wait); return tail
    def gesture(s,steps): return s.say("gesture "+json.dumps(steps),want="gesture delivered")
    def drag(s,a,c,alt=False,mid=3,release=True):
        st=[dict(kind="press",x=a[0],y=a[1],alt=alt)]
        for i in range(1,mid+1): st.append(dict(kind="move",x=a[0]+(c[0]-a[0])*i/mid,y=a[1]+(c[1]-a[1])*i/mid,dragging=True,alt=alt))
        if release: st.append(dict(kind="release",x=c[0],y=c[1],alt=alt))
        return s.gesture(st)
    def click(s,x,y): return s.gesture([dict(kind="press",x=x,y=y),dict(kind="release",x=x,y=y)])
    def events(s,steps): return s.say("events "+json.dumps(steps),want="events posted")
    def shot(s,path):
        if os.path.exists(path): os.remove(path)
        s.say("shot "+path,want="shot wrote"); return path
    def read(s):
        p=s.fifo+".json"
        if os.path.exists(p): os.remove(p)
        s.say("read "+p,want="read wrote",wait=.1); return json.load(open(p))
    def close(s):
        s.p.terminate()
        try: s.p.wait(5)
        except Exception: s.p.kill()
        for f in (s.fifo,s.fifo+".json",s.fifo+".lay"):
            if os.path.exists(f): os.remove(f)

    def only(s,*panels):
        """leave only these panels in the dock"""
        for p in ('color','swatches','brushes','align','boolean','character','paragraph','stroke','properties','artboards','layers','symbols'):
            if p not in panels: s.say('action toggle_panel '+json.dumps(dict(panel=p)),wait=.05)
        shown=('color','swatches','brushes','align','boolean','character','paragraph','stroke','properties','artboards','layers','symbols')
        for p in panels:
            if p not in shown: s.say('action toggle_panel '+json.dumps(dict(panel=p)),wait=.05)
        time.sleep(.6)

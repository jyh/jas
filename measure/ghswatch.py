"""ghswatch.py <Jas binary> <tree> <out>: row 752 in the running Mac app: Tab to a colour swatch, Space on it, by real keys (System Events).
What has the keyboard is the accessibility tree's word. Under 60 s, on a runner."""
import json, signal, subprocess, sys, time
def late(*_): raise SystemExit("LATE: 110 s")
signal.signal(signal.SIGALRM, late); signal.alarm(110)
from macapp import App
B, R, O = sys.argv[1:4]
subprocess.run(["defaults", "write", "-g", "AppleKeyboardUIMode", "-int", "3"])   # Tab goes to buttons too
a = App(B, R, "swatch")
def osa(body):
    r = subprocess.run(["osascript", "-e", f'tell application "System Events" to tell (first process whose unix id is {a.p.pid})\n{body}\nend tell'], capture_output=True, text=True, timeout=30)
    return r.stdout.strip() if r.returncode == 0 else "ERR " + r.stderr.strip()[-120:]
def key(code): subprocess.run(["osascript", "-e", f'tell application "System Events" to key code {code}'], timeout=30); time.sleep(.12)
FOC = 'set e to value of attribute "AXFocusedUIElement"\nset d to role of e\n' + "".join(f'try\nset d to d & " {k}=" & (value of attribute "{a}" of e)\nend try\n' for k, a in (("id", "AXIdentifier"), ("name", "AXDescription"), ("title", "AXTitle"))) + 'return d'
def at(i): a.events([dict(kind="left_down", at=i), dict(kind="left_up", at=i)]); time.sleep(.6)
def fills(): return sorted(set(json.dumps(a.read()).split('"fill"')[1:]))
def fill():
    t = json.dumps(a.read()); i = t.find('"fill"'); return t[i:i + 130]
svg = O + "/one.svg"; open(svg, "w").write('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" width="400" height="300"><rect x="40" y="40" width="80" height="80" fill="#336699"/></svg>')
try:
    a.say("action reset_workspace"); a.say("open " + svg, wait=.6); a.say("activate"); a.say("tool selection"); a.say("action select_all"); at("color_panel_content_tab"); a.shot(O + "/start.png")
    print("start |", osa(FOC), "|", fill(), flush=True)
    seen = []
    for i in range(70):
        key(48); f = osa(FOC); seen.append(f)
        if "cp_" in f or "fill_swatch" in f or "stroke_swatch" in f:
            print(f"Tab {i + 1} | {f}", flush=True)
            if "cp_black" in f or "cp_white" in f:
                if "cp_black" in f: a.shot(O + "/black-has-the-keyboard.png")
                key(49); time.sleep(.5); print("   Space |", osa(FOC), "|", fill(), flush=True)
        if i > 5 and "id=" in f and f in seen[:-1]: print("round closed after", i); break
    print("stops:", " ; ".join(dict.fromkeys(seen))[:1800], flush=True)
    a.shot(O + "/end.png")
finally: a.close()

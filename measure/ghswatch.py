"""ghswatch.py <Jas binary> <tree> <out>: row 752 in the running Mac app: Tab to a colour swatch, Space on it, by real keys (System Events).
What has the keyboard is the accessibility tree's word. The tree is WOKEN first: an app fills it when an outside reader asks. About 2 min, on a runner."""
import json, signal, subprocess, sys, time
def late(*_): raise SystemExit("LATE: 300 s")
signal.signal(signal.SIGALRM, late); signal.alarm(300)
from macapp import App
B, R, O = sys.argv[1:4]
subprocess.run(["defaults", "write", "-g", "AppleKeyboardUIMode", "-int", "3"])   # Tab goes to buttons too
a = App(B, R, "swatch")
def osa(body, t=90):
    try: r = subprocess.run(["osascript", "-e", f'tell application "System Events" to tell (first process whose unix id is {a.p.pid})\n{body}\nend tell'], capture_output=True, text=True, timeout=t)
    except subprocess.TimeoutExpired: return "ERR timeout"
    return r.stdout.strip() if r.returncode == 0 else "ERR " + r.stderr.strip()[-160:]
def key(code): subprocess.run(["osascript", "-e", f'tell application "System Events" to key code {code}'], timeout=30); time.sleep(.15)
FOC = 'set e to value of attribute "AXFocusedUIElement"\nset d to role of e\n' + "".join(f'try\nset d to d & " {k}=" & (value of attribute "{n}" of e)\nend try\n' for k, n in (("id", "AXIdentifier"), ("name", "AXDescription"), ("title", "AXTitle"))) + 'try\nset p to position of e\nset d to d & " at=" & (item 1 of p) & "," & (item 2 of p)\nend try\nreturn d'
IDS = 'set out to ""\nrepeat with e in (entire contents of window 1)\ntry\nset i to value of attribute "AXIdentifier" of e\nif i is not missing value and i is not "" then set out to out & i & " "\nend try\nend repeat\nreturn out'
def at(i):
    try: a.events([dict(kind="left_down", at=i), dict(kind="left_up", at=i)]); time.sleep(.6); return True
    except SystemExit as e: print("NOT CLICKED:", str(e)[-170:].replace("\n", " "), flush=True); return False
def fill():
    t = json.dumps(a.read()); i = t.find('"fill"'); return t[i:i + 130]
svg = O + "/one.svg"; open(svg, "w").write('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" width="400" height="300"><rect x="40" y="40" width="80" height="80" fill="#336699"/></svg>')
try:
    a.say("action reset_workspace"); a.say("open " + svg, wait=.6); a.say("activate"); a.say("tool selection"); a.say("action select_all")
    print("woken |", osa('set value of attribute "AXEnhancedUserInterface" to true'), "|", osa('return (count of (entire contents of window 1)) as text'), "elements", flush=True)
    time.sleep(1); ids = osa(IDS).split(); print(len(ids), "named:", " ".join(ids)[:2600], flush=True)
    a.shot(O + "/start.png")
    for _ in range(4):
        if at("color_panel_content_tab"): break
        time.sleep(1.5)
    a.shot(O + "/after-the-tab.png"); print("start |", osa(FOC), "|", fill(), flush=True)
    seen = []
    for i in range(110):
        key(48); f = osa(FOC); seen.append(f)
        if any(w in f for w in ("cp_", "swatch", "Black", "White", "recent")):
            print(f"Tab {i + 1} | {f}", flush=True)
            if any(w in f for w in ("cp_black", "cp_white", "Black", "White")):
                a.shot(O + f"/tab{i + 1}.png"); key(49); time.sleep(.5); print("   Space |", osa(FOC), "|", fill(), flush=True)
        if i > 5 and "at=" in f and f in seen[:-1] and seen[:-1].index(f) < i - 3: print("round closed after", i); break
    print("stops:", len(dict.fromkeys(seen)), " ; ".join(dict.fromkeys(seen))[:6000], flush=True)
    a.shot(O + "/end.png")
finally: a.close()

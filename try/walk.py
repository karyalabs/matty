# Walks through Matty 1.7.0, then tonight's build on the same profile, then a fresh one.
import json,os,pathlib,shutil,subprocess,sys,time,traceback,urllib.request as u
W=sys.platform=="win32"; L=sys.platform=="linux"; MOD="command" if sys.platform=="darwin" else "ctrl"; ALT="option" if sys.platform=="darwin" else "alt"
if L: # to practise the walk under Xvfb
    class g:
        N={"enter":"Return","escape":"Escape","pagedown":"Next","pageup":"Prior","up":"Up","down":"Down","tab":"Tab",",":"comma","/":"slash",".":"period","end":"End","backspace":"BackSpace"}
        def x(*a): subprocess.run(["xdotool",*map(str,a)])
        def hotkey(*k,interval=0): g.x("key","+".join(g.N.get(i,i) for i in k))
        def press(k,presses=1,interval=.05):
            for _ in range(presses): g.x("key",g.N.get(k,k)); time.sleep(interval)
        def write(s,interval=0): g.x("type","--delay",30,s)
        def moveTo(x,y): g.x("mousemove",x,y)
        def click(x=None,y=None,button="left"):
            if x is not None: g.x("mousemove",x,y); time.sleep(.2)
            g.x("click",3 if button=="right" else 1)
        def scroll(n): g.x("click","--repeat",abs(n),4 if n>0 else 5)
        def size(): return "xvfb"
else:
    import pyautogui as g
    g.FAILSAFE=False; g.PAUSE=.05
if sys.platform=="darwin": # pyautogui leaves modifiers down on a Mac: say them on each key
    import Quartz as Q
    KC=dict(zip("asdfhgzxcv",range(10))); KC.update(zip("bqweryt",range(11,18))); KC.update({"k":40,"n":45,"m":46,"l":37,"o":31,"u":32,"i":34,"p":35,"j":38,",":43,"/":44,".":47,"enter":36,"tab":48,"escape":53,"down":125,"up":126})
    FL={"command":Q.kCGEventFlagMaskCommand,"option":Q.kCGEventFlagMaskAlternate,"shift":Q.kCGEventFlagMaskShift,"ctrl":Q.kCGEventFlagMaskControl}
    def tap(code,flags=0,text=None):
        for d in (True,False):
            e=Q.CGEventCreateKeyboardEvent(None,code,d); Q.CGEventSetFlags(e,flags)
            if text: Q.CGEventKeyboardSetUnicodeString(e,len(text),text)
            Q.CGEventPost(Q.kCGHIDEventTap,e); time.sleep(.02)
    def hotkey(*k,interval=0):
        f=0
        for m in k[:-1]: f|=FL[m]
        tap(KC[k[-1]],f)
    def press(k,**_): tap(KC[k])
    def write(s,interval=0):
        for c in s: tap(KC.get(c.lower(),49),0,c)
    g.hotkey,g.press,g.write=hotkey,press,write
OUT=pathlib.Path("shots").resolve(); B="http://127.0.0.1:8065/api/v4/"; SERVER="http://localhost:8065"
def api(m,p,b=None,t=None,raw=False):
    r=u.urlopen(u.Request(B+p,method=m,data=None if b is None else json.dumps(b).encode(),headers={"Authorization":"Bearer "+t} if t else {}))
    return r if raw else json.load(r)
def login(n):
    r=api("POST","users/login",{"login_id":n,"password":"Password1!"},raw=True); return r.headers["Token"],json.load(r)
TT,TU=login("tester"); TA,_=login("admin")
other=[x for x in api("GET","users?per_page=100",t=TA) if x["username"] not in("admin","tester") and not x.get("is_bot")][0]
TO,_=login(other["username"]); print("other is",other["username"])
team=api("GET","teams/name/dev",t=TT)["id"]
def chan(n): return api("GET",f"teams/{team}/channels/name/{n}",t=TT)["id"]
def post(c,msg,root=""): return api("POST","posts",{"channel_id":chan(c),"message":msg,"root_id":root},TO)["id"]
def unread(c):
    m=api("GET",f"channels/{chan(c)}/members/me",t=TT); ch=api("GET",f"channels/{chan(c)}",t=TT); return ch["total_msg_count"]-m["msg_count"]
n=0
def shot(name,wait=1.0):
    global n; time.sleep(wait); n+=1; f=OUT/f"{n:02d}-{label}-{name}.png"
    if W:
        from PIL import ImageGrab; ImageGrab.grab().save(f)
    elif L: subprocess.run(["import","-window","root",str(f)])
    else: subprocess.run(["screencapture","-x",str(f)])
    print("alive" if proc.poll() is None else f"STOPPED {proc.returncode}",f.name,flush=True)
def key(*k): g.hotkey(*k,interval=.06); time.sleep(.3)
def typ(s): g.write(s,interval=.03); time.sleep(.3)
def go(name): key(MOD,"k"); time.sleep(.6); typ(name); time.sleep(1); g.press("enter"); time.sleep(2)
if L: cfg=pathlib.Path.home()/".config/Matty"
else: cfg=pathlib.Path(os.environ["APPDATA"])/"Matty" if W else pathlib.Path.home()/"Library/Application Support/Matty"
def start(exe,env={}):
    global proc
    log=open(OUT/f"{label}.log","a"); proc=subprocess.Popen([str(exe)],env={**os.environ,**env},stdout=log,stderr=log,stdin=subprocess.DEVNULL); time.sleep(10)
    if sys.platform=="darwin": print("front",subprocess.run(["osascript","-e",f'tell application "System Events" to set frontmost of (first process whose unix id is {proc.pid}) to true'],capture_output=True,text=True).stderr); time.sleep(1)
def quit():
    key(MOD,"q"); 
    try: proc.wait(8)
    except Exception: print("did not quit by itself"); proc.kill(); proc.wait()
    time.sleep(1)
def signin():
    shot("first-start"); typ(SERVER); g.press("enter"); time.sleep(4); typ("tester"); g.press("tab"); typ("Password1!"); shot("password",.3); g.press("enter"); shot("signed-in",10); g.press("escape"); shot("welcome-closed")
def check(what,ok): print(label,"PASS" if ok else "FAIL",what,flush=True)
def palette(s): key(MOD,"shift","p"); time.sleep(.6); typ(s); time.sleep(.8); g.press("enter"); time.sleep(1.5)
def mine(c,msg):
    p=api("GET",f"channels/{chan(c)}/posts?per_page=30",t=TT); return next((x for x in p["posts"].values() if x["message"]==msg),None)
def toasts(app="dev.arya.matty"):
    if not W: return None
    r=subprocess.run(["powershell","-NoProfile","-Command","[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]>$null; [Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('"+app+"') | %{ $_.Content.GetXml() }"],capture_output=True,text=True)
    if r.stderr: print(r.stderr[:500])
    return [l for l in r.stdout.splitlines() if l.strip()]
def many(c,k=150):
    for i in range(k): post(c,f"Update {i+1} of {k}: the build for the new design is {['green','red','running'][i%3]}.")
def walk():
    before=unread("busy"); go("busy"); shot("busy-unread",.2); shot("busy-unread-later",3); print("unread",before,"then",unread("busy"))
    g.moveTo(650,400); 
    for _ in range(12): g.scroll(-10); time.sleep(.15)
    shot("busy-scrolled"); key(MOD,ALT,"u") ; shot("busy-jump",2)
    g.press("escape"); time.sleep(2); check(f"Escape reads the channel, {unread('busy')} left",unread("busy")==0); shot("busy-read")
    go("engineering"); shot("engineering")
    for i in range(3): key(ALT,"down"); shot(f"next-channel-{i+1}",.8)
    post("random","שלום לכולם, הפריסה של `matty-web` הסתיימה בלי שגיאות והכול נראה טוב. אפשר לבדוק את זה כאן: https://example.com/build/1234 ולספר לי אם משהו נראה מוזר בחלון שלכם.")
    go("random"); m=f"Hello from {label} {int(time.time())}"; typ(m); shot("typed",.2); g.press("enter"); shot("sent",1.5); check("the message is on the server",mine("random",m))
    q=post("random","Can somebody look at the staging server?"); time.sleep(1.5); key("shift","up"); shot("thread"); r="On it, "+m[-10:]; typ(r); g.press("enter"); shot("replied",1.5); x=mine("random",r); check("the reply is in the thread",x and x["root_id"]==q)
    key(MOD,"."); shot("pane-closed"); g.click(650,300,button="right"); shot("message-menu"); g.press("escape")
    key(MOD,"shift","l"); key(MOD,"shift","e"); shot("emoji"); typ("tada"); shot("emoji-tada"); g.press("escape")
    key(MOD,"/"); shot("shortcuts"); g.press("escape")
    key(MOD,","); shot("settings",2); g.press("escape")
    key(MOD,"shift","f"); typ("staging"); g.press("enter"); shot("search",2.5); key(MOD,".")
    key(MOD,"shift","i"); shot("channel-info",1.5); key(MOD,".")
    palette("threads"); shot("threads",2)
    key(MOD,"shift","a"); shot("all-unreads",2)
    key(MOD,"shift","d"); shot("sidebar-hidden"); key(MOD,"shift","d")
    key(MOD,"k"); shot("switcher"); typ("design"); time.sleep(1); key(MOD,"enter"); shot("pop-out",3); typ("typed in the pop-out"); shot("pop-out-typed"); key(MOD,"w"); shot("pop-out-closed",1.5)
    key("win","up") if W else key("ctrl","command","f"); shot("big",3); key("win","down") if W else key("ctrl","command","f"); shot("small-again",3)
    g.moveTo(420,52); shot("tooltip",2)
def notified():
    go("random"); 
    a=post("leads","@tester please look at the plan for Friday"); shot("notified",3); one=toasts(); print("toasts",one)
    api("DELETE","posts/"+a,t=TA); time.sleep(3); two=toasts(); print("after the post was deleted",two)
    if W: check("a deleted message's notification goes",len(one)>len(two))
    post("leads","@tester the plan is ready"); time.sleep(3); three=toasts(); go("leads"); time.sleep(2); four=toasts(); print("shown",three,"read",four); shot("leads-read")
    if W: check("a read channel's notifications go",three and not [t for t in four if "the plan is ready" in t])
def fresh():
    if cfg.exists(): shutil.rmtree(cfg,ignore_errors=True)
    cfg.mkdir(parents=True,exist_ok=True)
    (cfg/"settings.json").write_text(json.dumps({"window":{"x":0,"y":40,"width":1000,"height":680}}))
def part(f):
    try: f()
    except Exception: traceback.print_exc()
label="old"
rel="https://github.com/karyalabs/matty/releases/download/v1.7.0/"
if L: old=new=pathlib.Path(sys.argv[1] if sys.argv[1:] else "x")
elif W:
    u.urlretrieve(rel+"Matty-1.7.0-x86_64.msi","old.msi"); print("msi",subprocess.run(["msiexec","/i","old.msi","/qn","/norestart"]).returncode)
    old=pathlib.Path(os.environ["LOCALAPPDATA"])/"Programs/Matty/matty.exe"; new=old; print(old,old.exists())
else:
    u.urlretrieve(rel+"Matty-1.7.0-macos-universal.zip","old.zip"); subprocess.run(["ditto","-x","-k","old.zip","oldapp"]); 
    old=next(pathlib.Path("oldapp").rglob("MacOS/*")).resolve(); new=next(pathlib.Path("built").rglob("MacOS/*")).resolve()
print("screen",g.size(),old,new)
pathlib.Path("empty.json").write_text("{}")
def session():
    f=pathlib.Path("session.json").resolve(); f.write_text(json.dumps({f"{SERVER} {TU['id']}":TT})); return {"MATTY_BENCH_SESSION_FILE":str(f)}
many("busy"); label="old"; fresh(); start(old); part(signin); quit()
start(old); shot("restarted"); quit(); print("settings now",(cfg/"settings.json").read_text())
many("busy"); label="new"
if W: shutil.copy("built/matty.exe",old)
f=cfg/"settings.json"; s=json.loads(f.read_text()); s["popouts"]=[]; f.write_text(json.dumps(s))
start(new,{} if W else session()); shot("on-1.7.0-profile")
part(notified); part(walk); quit()
many("busy"); label="dark"; fresh(); s=json.loads((cfg/"settings.json").read_text()); (cfg/"settings.json").write_text(json.dumps({**s,"theme":"dark","welcome_seen":True}))
start(new,{} if W else {'MATTY_BENCH_SESSION_FILE':str(pathlib.Path('empty.json').resolve())}); part(signin); part(walk); quit()

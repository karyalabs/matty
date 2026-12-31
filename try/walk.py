# Walks through Matty 1.7.0, then tonight's build on the same profile, then a fresh one.
import json,os,pathlib,shutil,subprocess,sys,time,traceback,urllib.request as u
import pyautogui as g
g.FAILSAFE=False; g.PAUSE=.05
W=sys.platform=="win32"; MOD="ctrl" if W else "command"; ALT="alt" if W else "option"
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
    else: subprocess.run(["screencapture","-x",str(f)])
    print("alive" if proc.poll() is None else f"STOPPED {proc.returncode}",f.name,flush=True)
def key(*k): g.hotkey(*k,interval=.06); time.sleep(.3)
def typ(s): g.write(s,interval=.03); time.sleep(.3)
def go(name): key(MOD,"k"); time.sleep(.6); typ(name); time.sleep(1); g.press("enter"); time.sleep(2)
cfg=pathlib.Path(os.environ["APPDATA"])/"Matty" if W else pathlib.Path.home()/"Library/Application Support/Matty"
def start(exe,env={}):
    global proc
    log=open(OUT/f"{label}.log","a"); proc=subprocess.Popen([str(exe)],env={**os.environ,**env},stdout=log,stderr=log,stdin=subprocess.DEVNULL); time.sleep(10)
def quit():
    key(MOD,"q"); 
    try: proc.wait(8)
    except Exception: print("did not quit by itself"); proc.kill(); proc.wait()
    time.sleep(1)
def signin():
    shot("first-start",3); g.click(500,330); typ(""); shot("clicked")
def fresh():
    if cfg.exists(): shutil.rmtree(cfg,ignore_errors=True)
    cfg.mkdir(parents=True,exist_ok=True)
    (cfg/"settings.json").write_text(json.dumps({"window":{"x":0,"y":40,"width":1000,"height":680}}))
def part(f):
    try: f()
    except Exception: traceback.print_exc()
label="old"
rel="https://github.com/karyalabs/matty/releases/download/v1.7.0/"
if W:
    u.urlretrieve(rel+"Matty-1.7.0-x86_64.msi","old.msi"); print("msi",subprocess.run(["msiexec","/i","old.msi","/qn","/norestart"]).returncode)
    old=pathlib.Path(os.environ["LOCALAPPDATA"])/"Programs/Matty/matty.exe"; new=old; print(old,old.exists())
else:
    u.urlretrieve(rel+"Matty-1.7.0-macos-universal.zip","old.zip"); subprocess.run(["ditto","-x","-k","old.zip","oldapp"]); 
    old=next(pathlib.Path("oldapp").rglob("MacOS/*")).resolve(); new=next(pathlib.Path("built").rglob("MacOS/*")).resolve()
print("screen",g.size(),old,new)
label="old"; fresh(); start(old); part(signin); quit()
label="new"
if W: shutil.copy("built/matty.exe",old)
fresh(); start(new); part(signin); quit()
print("settings now",(cfg/"settings.json").read_text())

# Times a Matty build on this computer with made-up preview data: python drive.py BINARY OUTDIR LABEL
import ctypes,json,os,pathlib,subprocess,sys,time
import psutil
WIN=sys.platform=="win32"
binary,out,label=sys.argv[1],pathlib.Path(sys.argv[2]),sys.argv[3]; out.mkdir(exist_ok=True)
home=out/f"home-{label}"; home.mkdir(exist_ok=True)
env={**os.environ,"MATTY_PREVIEW":"1","MATTY_NO_USAGE_COUNT":"1","MATTY_PREVIEW_POSTS":"300","MATTY_PERF_LOG":str(home/"perf.jsonl")}
if WIN:
    cfg=pathlib.Path(os.environ["APPDATA"])/"Matty"
else:
    env["HOME"]=str(home); cfg=home/"Library/Application Support/Matty"
cfg.mkdir(parents=True,exist_ok=True)
(cfg/"settings.json").write_text(json.dumps({"welcome_seen":True,"theme":"light","window":{"x":0,"y":40,"width":1000,"height":680}}))
perf=home/"perf.jsonl"
if perf.exists(): perf.unlink()
if WIN:
    u=ctypes.windll.user32
    VK={"ctrl":0x11,"escape":0x1B,"space":0x20}
    def move(x,y): u.SetCursorPos(x,y)
    def click():
        u.mouse_event(2,0,0,0,0); u.mouse_event(4,0,0,0,0)
    def wheel(up): u.mouse_event(0x800,0,0,120 if up else ctypes.c_uint32(-120).value,0)
    def key(*ks):
        c=[VK.get(k) or ord(k.upper()) for k in ks]
        for k in c: u.keybd_event(k,0,0,0)
        for k in reversed(c): u.keybd_event(k,0,2,0)
    MOD="ctrl"
    def windows():
        found=[]
        P=ctypes.WINFUNCTYPE(ctypes.c_bool,ctypes.c_void_p,ctypes.c_void_p)
        def cb(h,_):
            pid=ctypes.c_ulong(); u.GetWindowThreadProcessId(ctypes.c_void_p(h),ctypes.byref(pid))
            if pid.value==proc.pid and u.IsWindowVisible(ctypes.c_void_p(h)): found.append(h)
            return True
        u.EnumWindows(P(cb),0); return found
    def minimize(on):
        for h in windows(): u.ShowWindow(ctypes.c_void_p(h),6 if on else 9)
    def front():
        for h in windows(): u.SetForegroundWindow(ctypes.c_void_p(h))
else:
    import Quartz as Q
    KC=dict(zip("asdfhgzxcv",[0,1,2,3,4,5,6,7,8,9])); KC.update(dict(zip("qweryt",[12,13,14,15,16,17]))); KC.update({"k":40,"n":45,"m":46,"l":37,"o":31,"u":32,"i":34,"p":35,"j":38,"b":11,"space":49,"escape":53})
    pos=[500,300]
    def post(e): Q.CGEventPost(Q.kCGHIDEventTap,e)
    def move(x,y):
        pos[:]=[x,y]; post(Q.CGEventCreateMouseEvent(None,Q.kCGEventMouseMoved,(x,y),0))
    def click():
        for t in (Q.kCGEventLeftMouseDown,Q.kCGEventLeftMouseUp): post(Q.CGEventCreateMouseEvent(None,t,tuple(pos),0))
    def wheel(up): post(Q.CGEventCreateScrollWheelEvent(None,Q.kCGScrollEventUnitLine,1,3 if up else -3))
    def key(*ks):
        flags=Q.kCGEventFlagMaskCommand if ks[0]=="cmd" else 0
        for d in (True,False):
            e=Q.CGEventCreateKeyboardEvent(None,KC[ks[-1]],d); Q.CGEventSetFlags(e,flags); post(e)
    MOD="cmd"
    def osa(s): subprocess.run(["osascript","-e",s],capture_output=True)
    def minimize(on): osa(f'tell application "System Events" to set visible of (first process whose unix id is {proc.pid}) to {"false" if on else "true"}')
    def front(): osa(f'tell application "System Events" to set frontmost of (first process whose unix id is {proc.pid}) to true')
def shot(n):
    try:
        if WIN:
            from PIL import ImageGrab; ImageGrab.grab().save(out/f"{label}-{n}.png")
        else: subprocess.run(["screencapture","-x",str(out/f"{label}-{n}.png")])
    except Exception as e: print("no picture",e)
def lines(): return [json.loads(l) for l in perf.read_text().splitlines() if l.strip()] if perf.exists() else []
start=time.time(); err=open(out/f"{label}.err","w")
proc=subprocess.Popen([binary],env=env,stderr=err,stdout=err); p=psutil.Process(proc.pid)
while time.time()-start<60 and not any(l["ev"]=="first_paint" for l in lines()):
    time.sleep(.05)
    if proc.poll() is not None: sys.exit(f"stopped with {proc.returncode}")
first=time.time()-start; time.sleep(6); front(); time.sleep(1)
L=lines(); print(label,"first paint, by the log",[l["ms"] for l in L if l["ev"] in("first_paint","ready")],"from launch",round(first,2),"s; cpu so far",round(sum(p.cpu_times()[:2]),2),"s; RSS",p.memory_info().rss>>20,"MB",flush=True)
def cpu(): t=p.cpu_times(); return (t[0]+t[1])*1000
def threads():
    try: return {t.id:(t.user_time+t.system_time)*1000 for t in p.threads()}
    except Exception: return {}
rows=[]
def step(name,f,rest,n=1):
    c,x,k,th,t=cpu(),p.num_ctx_switches(),len(lines()),threads(),time.time(); f(); time.sleep(rest); dt=time.time()-t
    fr=[l["dur"] for l in lines()[k:] if l["ev"]=="frame"]; fr.sort(); now=threads(); y=p.num_ctx_switches()
    top=sorted((round(v-th.get(i,0)) for i,v in now.items()),reverse=True)[:3]
    r=dict(step=name,secs=round(dt,1),cpu_ms=round(cpu()-c),cpu_ms_each=round((cpu()-c)/n,1),switches_per_s=round((y[0]+y[1]-x[0]-x[1])/dt),frames=len(fr),frame_med=fr[len(fr)//2] if fr else None,frame_max=fr[-1] if fr else None,threads=top)
    rows.append(r); print(label,json.dumps(r),flush=True); shot(name.replace(" ","-"))
def rep(n,gap,f):
    def go():
        for i in range(n): f(i); time.sleep(gap)
    return go
step("idle",lambda:None,20)
move(700,350); time.sleep(1)
step("scroll up 60",rep(60,.03,lambda i:wheel(True)),3,60)
step("scroll down 60",rep(60,.03,lambda i:wheel(False)),3,60)
move(650,640); click(); time.sleep(1)
step("type 40",rep(40,.1,lambda i:key("thequickbrownfox"[i%16].replace("x","a"))),2,40)
step("caret blinking",lambda:None,10)
step("quick switcher 10 times",rep(10,.3,lambda i:(key(MOD,"k"),time.sleep(.4),key("escape"))),2,10)
move(120,300); time.sleep(1)
step("hover the sidebar 40",rep(40,.05,lambda i:move(120,250+i*8)),1,40)
step("switch channel 10",rep(10,.6,lambda i:(move(120,300+(i%5)*30),click())),2,10)
move(700,350); minimize(True); time.sleep(3)
step("hidden",lambda:None,20)
minimize(False); time.sleep(3)
step("idle again",lambda:None,10)
print(label,"RSS",p.memory_info().rss>>20,"MB; threads",p.num_threads())
if not WIN: subprocess.run(["sample",str(proc.pid),"5","-file",str(out/f"{label}-idle-sample.txt")],capture_output=True)
(out/f"{label}.json").write_text(json.dumps(rows)); proc.terminate()

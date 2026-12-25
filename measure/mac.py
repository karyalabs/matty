# Launches Matty several times on a Mac and samples its main thread during launch and the first Cmd+K
import json,os,pathlib,subprocess,sys,time
import psutil, Quartz as Q
binary,out,label=sys.argv[1],pathlib.Path(sys.argv[2]),sys.argv[3]; out.mkdir(exist_ok=True)
KC={"k":40,"escape":53}
def key(k,cmd=False):
    for d in (True,False):
        e=Q.CGEventCreateKeyboardEvent(None,KC[k],d); Q.CGEventSetFlags(e,Q.kCGEventFlagMaskCommand if cmd else 0); Q.CGEventPost(Q.kCGHIDEventTap,e)
for run in range(5):
    home=out/f"home-{label}-{run//2}"; cfg=home/"Library/Application Support/Matty"; cfg.mkdir(parents=True,exist_ok=True)
    (cfg/"settings.json").write_text(json.dumps({"welcome_seen":True,"theme":"light"}))
    perf=home/f"perf{run}.jsonl"; env={**os.environ,"HOME":str(home),"MATTY_PREVIEW":"1","MATTY_NO_USAGE_COUNT":"1","MATTY_PREVIEW_POSTS":"300","MATTY_PERF_LOG":str(perf)}
    lines=lambda:[json.loads(l) for l in perf.read_text().splitlines()] if perf.exists() else []
    t=time.time(); p=subprocess.Popen([binary],env=env)
    s=subprocess.Popen(["sample",str(p.pid),"3","1","-file",str(out/f"{label}-launch{run}.txt")],stdout=-3,stderr=-3) if run in(1,3) else None
    while not any(l["ev"]=="first_paint" for l in lines()) and time.time()-t<30: time.sleep(.01)
    first=time.time()-t
    if s: s.wait()
    time.sleep(4); subprocess.run(["osascript","-e",f'tell application "System Events" to set frontmost of (first process whose unix id is {p.pid}) to true'],capture_output=True); time.sleep(1)
    n=len(lines()); c=sum(psutil.Process(p.pid).cpu_times()[:2])
    s=subprocess.Popen(["sample",str(p.pid),"2","1","-file",str(out/f"{label}-cmdk{run}.txt")],stdout=-3,stderr=-3) if run in(1,3) else None
    if s: time.sleep(.8)
    res=[]
    for i in range(3):
        k=len(lines()); key("k",True); time.sleep(1); f=[round(l["dur"],1) for l in lines()[k:] if l["ev"]=="frame"]; res.append(f[:4]); key("escape"); time.sleep(.7)
    print(label,"run",run,"first paint",round([l["ms"] for l in lines() if l["ev"]=="first_paint"][0]),"ms, from launch",round(first*1000),"cpu",round(c*1000),"events",[(l["ev"],round(l.get("ms",0))) for l in lines() if l["ev"] not in("frame",)][:8],"Cmd+K frames",res,flush=True)
    if s: s.wait()
    p.terminate(); p.wait(); time.sleep(1)

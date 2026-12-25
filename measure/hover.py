# Does the row under a resting pointer light up again after the window was minimized? python hover.py BINARY OUT LABEL
import ctypes,json,os,pathlib,subprocess,sys,time
import psutil
from PIL import ImageGrab
binary,out,label=sys.argv[1],pathlib.Path(sys.argv[2]),sys.argv[3]; out.mkdir(exist_ok=True)
u=ctypes.windll.user32
cfg=pathlib.Path(os.environ["APPDATA"])/"Matty"; cfg.mkdir(parents=True,exist_ok=True)
(cfg/"settings.json").write_text(json.dumps({"welcome_seen":True,"theme":"light","window":{"x":0,"y":40,"width":1000,"height":680}}))
proc=subprocess.Popen([binary],env={**os.environ,"MATTY_PREVIEW":"1","MATTY_NO_USAGE_COUNT":"1","MATTY_PREVIEW_POSTS":"300"})
time.sleep(8)
def show(n):
    P=ctypes.WINFUNCTYPE(ctypes.c_bool,ctypes.c_void_p,ctypes.c_void_p)
    def cb(h,_):
        pid=ctypes.c_ulong(); u.GetWindowThreadProcessId(ctypes.c_void_p(h),ctypes.byref(pid))
        if pid.value==proc.pid and u.IsWindowVisible(ctypes.c_void_p(h)): u.ShowWindow(ctypes.c_void_p(h),n)
        return True
    u.EnumWindows(P(cb),0)
def px(): return ImageGrab.grab((760,316,761,317)).convert("RGB").getpixel((0,0))
for hidden in (1,3,3,8):
    u.SetCursorPos(700,352); time.sleep(.2); u.SetCursorPos(700,350); time.sleep(1); a=px()
    show(6); time.sleep(hidden); show(9)
    b=[]
    for _ in range(6): time.sleep(.25); b.append(px())
    time.sleep(2); b.append(px()); u.SetCursorPos(701,350); time.sleep(.7); c=px()
    print(label,"hidden",hidden,"s: before",a,"after",[x[0] for x in b],"after a move",c,flush=True)
ImageGrab.grab().save(out/f"{label}.png"); proc.terminate()

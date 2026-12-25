import ctypes,time,io
u=ctypes.windll.user32; k=ctypes.windll.kernel32
u.GetClipboardData.restype=ctypes.c_void_p; k.GlobalSize.argtypes=[ctypes.c_void_p]; k.GlobalSize.restype=ctypes.c_size_t
def formats(n):
    u.OpenClipboard(None); f=0; o=[]
    while True:
        f=u.EnumClipboardFormats(f)
        if not f: break
        b=ctypes.create_unicode_buffer(64); u.GetClipboardFormatNameW(f,b,64); h=u.GetClipboardData(f)
        o.append((f,b.value,k.GlobalSize(h) if h and f not in(2,14) else None))
    u.CloseClipboard(); print(n,o,flush=True)
u.keybd_event(0x2C,0,0,0); u.keybd_event(0x2C,0,2,0); time.sleep(1.5); formats("Print Screen")
from PIL import ImageGrab
im=ImageGrab.grabclipboard(); print(im)
for lvl in (1,6):
    b=io.BytesIO(); im.save(b,"PNG",compress_level=lvl); print("as PNG, level",lvl,len(b.getvalue()))
import subprocess
subprocess.run(["powershell","-STA","-c","Add-Type -A System.Windows.Forms,System.Drawing; $b=New-Object Drawing.Bitmap 3840,2160; [Windows.Forms.Clipboard]::SetImage($b); Start-Sleep 1"]); formats(".NET SetImage 3840x2160")

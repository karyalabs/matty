import ctypes,subprocess
subprocess.run(["powershell","-STA","-c","""Add-Type -A System.Windows.Forms,System.Drawing
$b=New-Object Drawing.Bitmap 3840,2160; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0,0,0,0,$b.Size)
[Windows.Forms.Clipboard]::SetImage($b)
[Windows.Forms.Clipboard]::GetDataObject().GetFormats($true)
"""])
u=ctypes.windll.user32; k=ctypes.windll.kernel32
u.GetClipboardData.restype=ctypes.c_void_p; k.GlobalSize.argtypes=[ctypes.c_void_p]; k.GlobalSize.restype=ctypes.c_size_t
print("open",u.OpenClipboard(None)); f=0
while True:
    f=u.EnumClipboardFormats(f)
    if not f: break
    b=ctypes.create_unicode_buffer(64); u.GetClipboardFormatNameW(f,b,64); h=u.GetClipboardData(f)
    print("format",f,b.value,k.GlobalSize(h) if h and f not in(2,14,9) else None,flush=True)
u.CloseClipboard()

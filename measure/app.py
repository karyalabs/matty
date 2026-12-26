# python app.py ROOT LABEL=EXE...: a TLS server whose certificate names a place to ask if it was revoked
import http.server,os,pathlib,ssl,subprocess,sys,threading,time,json
import shutil,ctypes,hashlib
O=shutil.which("openssl") or r"C:\Program Files\Git\usr\bin\openssl.exe"
ROOT=os.path.abspath(sys.argv[1]); BINS=[a.split("=",1) for a in sys.argv[2:]]; BINS=[(a,os.path.abspath(b)) for a,b in BINS]
W=pathlib.Path("tls").resolve(); W.mkdir(exist_ok=True); os.chdir(W)
def sh(*a): 
    r=subprocess.run(a,capture_output=True,text=True)
    if r.returncode: print(a,r.stdout,r.stderr,flush=True)
sh(O,"req","-x509","-newkey","rsa:2048","-nodes","-keyout","ca.key","-out","ca.crt","-days","30","-subj","/CN=Measure CA","-addext","basicConstraints=critical,CA:TRUE","-addext","keyUsage=critical,keyCertSign,cRLSign")
if sys.platform=="win32": sh("certutil","-addstore","-f","Root","ca.crt")
else: sh("sudo","security","add-trusted-cert","-d","-r","trustRoot","-k","/Library/Keychains/System.keychain","ca.crt")
# an empty list of revoked certificates, served by hand
pathlib.Path("index.txt").write_text(""); pathlib.Path("num").write_text("01")
pathlib.Path("ca.cnf").write_text("[ca]\ndefault_ca=d\n[d]\ndatabase=index.txt\ncrlnumber=num\ndefault_md=sha256\ndefault_crl_days=7\nprivate_key=ca.key\ncertificate=ca.crt\n")
sh(O,"ca","-config","ca.cnf","-gencrl","-out","crl.pem"); sh(O,"crl","-in","crl.pem","-outform","DER","-out","x.crl")
asked=[]
class C(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        asked.append(s.path); time.sleep(float(s.path.split("/")[1])/1000); b=pathlib.Path("x.crl").read_bytes(); s.send_response(200); s.send_header("Content-Length",str(len(b))); s.end_headers(); s.wfile.write(b)
threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1",8099),C).serve_forever,daemon=True).start()
def cert(name,url):
    e="subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\nkeyUsage=digitalSignature\n"+(f"crlDistributionPoints=URI:{url}\n" if url else "")
    pathlib.Path("e.txt").write_text(e)
    sh(O,"req","-newkey","rsa:2048","-nodes","-keyout",name+".key","-out","r.csr","-subj","/CN=localhost")
    sh(O,"x509","-req","-in","r.csr","-CA","ca.crt","-CAkey","ca.key","-CAcreateserial","-days","20","-extfile","e.txt","-out",name+".crt")
class H(http.server.BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"
    def log_message(s,*a): pass
    def do_GET(s): b=b'{"status":"OK"}'; s.send_response(200); s.send_header("Content-Type","application/json"); s.send_header("Content-Length",str(len(b))); s.end_headers(); s.wfile.write(b)
class T(http.server.ThreadingHTTPServer):
    def finish_request(s,r,a):
        try: super().finish_request(s.ctx.wrap_socket(r,server_side=True),a)
        except OSError as e: print("  server:",e,flush=True)

from PIL import ImageGrab
cert("none",None); cert("blocked","http://10.255.255.1/c.crl")
u=ctypes.windll.user32; cfg=pathlib.Path(os.environ["APPDATA"])/"Matty"
ID="testerxxxxxxxxxxxxxxxxxxxx"
def grab(box): return ImageGrab.grab(bbox=box)
def run(label,exe,crt,port,shot=None):
    U=f"https://localhost:{port}"; K=f"{U} {ID}"; acc={"server":U,"user_id":ID,"username":"tester","display_name":"tester","keychain_key":K}
    cfg.mkdir(parents=True,exist_ok=True)
    (cfg/"settings.json").write_text(json.dumps({"theme":"light","welcome_seen":True,"window":{"x":0,"y":40,"width":1000,"height":680},"account":acc,"servers":[acc]}))
    pathlib.Path("s.json").write_text(json.dumps({K:"stubtoken"})); pathlib.Path("perf").unlink(missing_ok=True)
    log=open("srv.log","w"); srv=subprocess.Popen([sys.executable,ROOT+"/measure/servertls.py",str(port),ROOT,str(W/crt)],stderr=log); time.sleep(1.5)
    env={**os.environ,"MATTY_BENCH_SESSION_FILE":str(W/"s.json"),"MATTY_NO_USAGE_COUNT":"1","MATTY_PERF_LOG":str(W/"perf")}
    t0=time.time(); p=subprocess.Popen([exe],env=env,stdout=-3,stderr=-3)
    while time.time()-t0<30 and not(pathlib.Path("perf").exists() and "first_paint" in pathlib.Path("perf").read_text()): time.sleep(.02)
    fp=time.time()-t0; time.sleep(.6)
    out=[]
    for k,y in ((0,YS[0]),(1,YS[1])):
        u.SetCursorPos(100,y); time.sleep(.08); box=(280,330,900,620); a=hashlib.md5(grab(box).tobytes()).hexdigest(); c=time.time(); u.mouse_event(2,0,0,0,0); u.mouse_event(4,0,0,0,0); n=None
        while time.time()-c<9:
            if hashlib.md5(grab(box).tobytes()).hexdigest()!=a: n=time.time()-c; break
            time.sleep(.01)
        out.append(round(1000*n) if n else None); time.sleep(.5)
        if shot: ImageGrab.grab().save(f"{shot}-{k}.png")
    time.sleep(7); p.kill(); srv.kill(); log.close()
    q=[l.split(" ",1) for l in open("srv.log") if l[:1].isdigit()]
    f=lambda pat: next((round(1000*(float(a)-t0)) for a,b in q if pat in b),None)
    print(f"{label:8}{crt:9} window {fp*1000:5.0f} ms, click on a saved channel to its messages {out} ms, first request at {f('GET')} ms, first messages asked at {f('/posts')} ms",flush=True)
YS=(40+210,40+268)
port=9100
for label,exe in BINS:
    port+=1; run(label,exe,"none",port,label+"-fill"); run(label,exe,"none",port)
    for i in range(3): run(label,exe,"blocked",port,label+"-blocked" if i==0 else None)
print(open("srv.log").read()[:3000])

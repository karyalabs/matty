# python tls.py PROBE [MATTY]: a TLS server whose certificate names a place to ask if it was revoked
import http.server,os,pathlib,ssl,subprocess,sys,threading,time,json
import shutil
O=shutil.which("openssl") or r"C:\Program Files\Git\usr\bin\openssl.exe"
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
port=9000
for name,url in (("none",None),("quick","http://127.0.0.1:8099/0/a.crl"),("slow300","http://127.0.0.1:8099/300/b.crl"),("blocked","http://10.255.255.1/c.crl")):
    port+=1; cert(name,url); s=T(("127.0.0.1",port),H); s.ctx=ssl.create_default_context(ssl.Purpose.CLIENT_AUTH); s.ctx.load_cert_chain(name+".crt",name+".key"); threading.Thread(target=s.serve_forever,daemon=True).start()
    print(name,"revocation list at",url,flush=True); asked.clear()
    for run in (1,2): print(" run",run,flush=True); r=subprocess.run([sys.argv[1],f"https://localhost:{port}"],capture_output=True,text=True); print(r.stdout,r.stderr[-600:],flush=True)
    print("  lists asked for:",len(asked),flush=True)

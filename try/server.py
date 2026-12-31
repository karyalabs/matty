# Starts Mattermost with made-up people on this machine and leaves it running.
import json,os,pathlib,subprocess,sys,time,urllib.request as u
mm=pathlib.Path("mm").resolve(); W=sys.platform=="win32"
env={**os.environ,"MM_SQLSETTINGS_DRIVERNAME":"postgres","MM_SQLSETTINGS_DATASOURCE":"postgres://mm@127.0.0.1:5544/mattermost?sslmode=disable&connect_timeout=10",
"MM_SERVICESETTINGS_SITEURL":"http://localhost:8065","MM_SERVICESETTINGS_LISTENADDRESS":"127.0.0.1:8065","MM_SERVICESETTINGS_ENABLEDEVELOPER":"true","MM_SERVICESETTINGS_ALLOWSYNCEDDRAFTS":"true","MM_SERVICESETTINGS_ENABLECUSTOMEMOJI":"true","MM_SERVICESETTINGS_COLLAPSEDTHREADS":"default_on","MM_TEAMSETTINGS_ENABLEOPENSERVER":"true","MM_EMAILSETTINGS_SENDEMAILNOTIFICATIONS":"false","MM_EMAILSETTINGS_REQUIREEMAILVERIFICATION":"false","MM_LOGSETTINGS_CONSOLELEVEL":"WARN","MM_RATELIMITSETTINGS_ENABLE":"false","MM_PLUGINSETTINGS_ENABLE":"false","MM_LOGSETTINGS_ENABLEDIAGNOSTICS":"false","MM_SERVICESETTINGS_ENABLESECURITYFIXALERT":"false"}
kw={"creationflags":0x01000208} if W else {"start_new_session":True}
subprocess.Popen([str(mm/"bin"/("mattermost.exe" if W else "mattermost")),"server"],cwd=mm,env=env,stdin=subprocess.DEVNULL,stdout=open(mm/"server.log","w"),stderr=subprocess.STDOUT,**kw)
B="http://127.0.0.1:8065/api/v4/"
for i in range(120):
    try: u.urlopen(B+"system/ping",timeout=3); break
    except Exception as e: err=e; time.sleep(1)
else: print((mm/"server.log").read_text()[-4000:]); sys.exit(f"no server: {err}")
print("server up after",i,"s",flush=True)
# The first account on a new server is its admin.
u.urlopen(u.Request(B+"users",data=json.dumps({"email":"admin@example.com","username":"admin","password":"Password1!"}).encode(),method="POST"))
subprocess.run([sys.executable,"scripts/seed.py","--server","http://127.0.0.1:8065","--posts","600","--users","12"],check=True)
# One team, so that a channel's name means one channel.
def call(m,p,b=None,t=""): return u.urlopen(u.Request(B+p,method=m,data=None if b is None else json.dumps(b).encode(),headers={"Authorization":"Bearer "+t}))
r=call("POST","users/login",{"login_id":"admin","password":"Password1!"}); t=r.headers["Token"]
get=lambda p: json.load(call("GET",p,t=t))
call("DELETE",f"teams/{get('teams/name/ops')['id']}/members/{get('users/username/tester')['id']}",t=t)

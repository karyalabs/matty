"""A stand-in Mattermost server with made-up people, for screenshots.
FAIL_THREAD=1: a thread's posts answer 500. THREADS_WAIT=n: the Threads list takes n seconds."""
import base64, hashlib, json, os, re, struct, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs
FIX = sys.argv[2] + "/crates/matty-api/tests/fixtures/v10.5/"
fx = lambda n: json.load(open(FIX + n + ".json"))
now = int(time.time() * 1000)
def idn(s): return (s.replace("-", "") + "x" * 26)[:26]
def user(n, first, last): return {"id": idn(n), "username": n, "first_name": first, "last_name": last, "email": "", "roles": "system_user", "locale": "en", "create_at": 1, "update_at": 1, "delete_at": 0, "notify_props": {}, "timezone": {}}
U = [user("tester", "Tess", "Ter"), user("ada", "Ada", "Lovelace"), user("grace", "Grace", "Hopper"), user("sam", "Sam", "Rivers")]
me = U[0]
T = {"id": idn("team1"), "name": "lumen", "display_name": "Lumen Labs", "type": "O", "create_at": 1, "update_at": 1, "delete_at": 0}
def chan(n, d, i): return {"id": idn(n), "team_id": T["id"], "type": "O", "name": n, "display_name": d, "create_at": 1, "update_at": 1, "delete_at": 0, "total_msg_count": 5, "total_msg_count_root": 5, "last_post_at": now - i * 60000, "last_root_post_at": now - i * 60000, "header": "", "purpose": ""}
C = [chan("town-square", "Town Square", 1), chan("design", "Design", 2), chan("launch", "Launch", 3)]
def post(i, c, u, m, ago, root="", rc=0): return {"id": idn(i), "channel_id": c["id"], "user_id": u["id"], "root_id": root, "message": m, "create_at": now - ago * 60000, "update_at": now - ago * 60000, "edit_at": 0, "delete_at": 0, "type": "", "props": {}, "metadata": {}, "reply_count": rc, "last_reply_at": now - 60000 if rc else 0, "participants": [], "is_following": bool(rc), "pending_post_id": "", "hashtags": "", "file_ids": []}
P = [post("p1", C[0], U[1], "Morning! The build is green again.", 50), post("p2", C[0], U[2], "Nice. I'll cut the release notes today.", 45), post("p3", C[0], U[1], "The new onboarding flow is ready to try.", 20)]
R = post("root1", C[2], U[2], "Which launch date suits everyone?", 90, rc=2)
RR = [post("r1", C[2], U[1], "Thursday works for me.", 30, root=R["id"]), post("r2", C[2], U[2], "Same here. Who can check the banner?", 1, root=R["id"])]
members = {c["id"]: [u["id"] for u in U] for c in C}
def lst(ps): return {"order": [p["id"] for p in sorted(ps, key=lambda p: -p["create_at"])], "posts": {p["id"]: p for p in ps}, "next_post_id": "", "prev_post_id": "", "has_next": False}
def cm(c, u): return {"channel_id": c, "user_id": u, "roles": "channel_user", "scheme_user": True, "msg_count": 5, "msg_count_root": 5, "mention_count": 0, "last_viewed_at": now, "last_update_at": now, "notify_props": {"mark_unread": "all"}}
cfg = fx("config_client"); cfg["CollapsedThreads"] = "always_on"; cfg["SiteName"] = "Lumen Labs"
class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, f, *a): print("%.3f"%time.time(), self.command, self.path, file=sys.stderr, flush=True)
    def out(self, body, code=200, **h):
        b = json.dumps(body).encode(); self.send_response(code)
        for k, v in {"Content-Type": "application/json", "Content-Length": len(b), "X-Version-Id": "10.5.0.1.abc.true", **h}.items(): self.send_header(k, str(v))
        self.end_headers(); self.wfile.write(b)
    def no(self, code, msg): self.out({"id": "x", "message": msg, "status_code": code, "request_id": ""}, code)
    def body(self):
        n = int(self.headers.get("Content-Length") or 0); return json.loads(self.rfile.read(n) or b"null") if n else None
    def do_GET(self):
        u = urlparse(self.path); p = u.path.replace("/api/v4/", ""); q = parse_qs(u.query)
        if p == "websocket": return self.ws()
        if p == "system/ping": return self.out(fx("ping"))
        if p == "config/client": return self.out(cfg)
        if p == "license/client": return self.out(fx("license_client"))
        if p == "users/me": return self.out(me)
        if p == "users/me/preferences": return self.out([{"user_id": me["id"], "category": "display_settings", "name": "collapsed_reply_threads", "value": "on"}, {"user_id": me["id"], "category": "tutorial_step", "name": me["id"], "value": "999"}])
        if p == "users/me/teams": return self.out([T])
        if p == "users/me/teams/members": return self.out([{"team_id": T["id"], "user_id": me["id"], "roles": "team_user", "delete_at": 0}])
        if p.endswith("/channels/members"): return self.out([cm(c["id"], me["id"]) for c in C])
        if p.endswith("/channels/categories"): return self.out({"categories": [{"id": "cat", "team_id": T["id"], "user_id": me["id"], "type": "channels", "display_name": "Channels", "channel_ids": [c["id"] for c in C], "sorting": ""}], "order": ["cat"]})
        if re.fullmatch(r"users/me/teams/\w+/channels", p): return self.out(C)
        if p.endswith("/threads"):
            time.sleep(float(os.environ.get("THREADS_WAIT", 0)))
            return self.out({"total": 1, "total_unread_threads": 0, "total_unread_mentions": 0, "threads": [{"id": R["id"], "reply_count": 2, "last_reply_at": now - 60000, "last_viewed_at": now, "participants": [U[1], U[2]], "post": R, "unread_replies": 0, "unread_mentions": 0, "delete_at": 0}]})
        if p.endswith("/thread"):
            if os.environ.get("FAIL_THREAD"): return self.no(500, "Busy.")
            return self.out(lst([R] + RR) if R["id"] in p else lst([]))
        m = re.match(r"(?:users/\w+/)?channels/(\w+)/posts", p)
        if m: return self.out(lst([x for x in P + [R] if x["channel_id"] == m[1]]))
        m = re.fullmatch(r"channels/(\w+)/stats", p)
        if m: return self.out({"channel_id": m[1], "member_count": 4, "guest_count": 0, "pinnedpost_count": 0, "files_count": 0})
        if re.fullmatch(r"channels/\w+/members/me", p): return self.out(cm(p.split("/")[1], me["id"]))
        m = re.fullmatch(r"channels/(\w+)/members", p)
        if m: return self.out([] if q.get("page", ["0"])[0] != "0" else [cm(m[1], i) for i in members[m[1]]])
        if p == "users/autocomplete":
            n = q.get("name", [""])[0].lower(); hit = [x for x in U[1:] if n in x["username"] or n in x["first_name"].lower()]
            ch = q.get("in_channel", [""])[0]; inn = members.get(ch, [])
            return self.out({"users": [x for x in hit if x["id"] in inn], "out_of_channel": [x for x in hit if x["id"] not in inn]})
        if p == "users": 
            ch = q.get("in_channel", q.get("not_in_channel", [""]))[0]; inn = members.get(ch, [])
            return self.out([] if q.get("page", ["0"])[0] != "0" else [x for x in U if ("not_in_channel" in q) != (x["id"] in inn)])
        if p == "emoji" or p.startswith("roles") or p.endswith("groups") or p.startswith("drafts") or "commands" in p: return self.out([])
        self.no(404, "Not found.")
    def do_POST(self):
        p = urlparse(self.path).path.replace("/api/v4/", ""); b = self.body()
        if p == "users/login": return self.out(me, Token="stubtoken")
        if p == "users/ids": return self.out([u for u in U if u["id"] in b])
        if p == "users/usernames": return self.out([u for u in U if u["username"] in b])
        if p == "users/status/ids": return self.out([{"user_id": i, "status": "online", "manual": False} for i in b])
        if p == "users/search":
            t = b.get("term", "").lower(); return self.out([u for u in U[1:] if t in u["username"]])
        if p == "posts": return self.out({**post("n%d" % time.time(), C[2], me, b["message"], 0, root=b.get("root_id", "")), "pending_post_id": b.get("pending_post_id", "")}, 201)
        if p.startswith("roles"): return self.out([{"id": n, "name": n, "permissions": ["create_post", "manage_public_channel_members", "add_reaction"]} for n in b])
        if p.endswith("posts/search"):
            old = post("oldreply", C[2], U[2], "The caterer confirmed for the launch party.", 9000, root=idn("oldroot"))
            return self.out({**lst([old]), "matches": {}})
        if p.endswith("files/search"): return self.out({"order": [], "file_infos": {}})
        m = re.fullmatch(r"channels/(\w+)/members", p)
        if m: return self.no(403, "You do not have the appropriate permissions.")
        if p == "channels/members/me/view" or p.endswith("/view"): return self.out({"status": "OK", "last_viewed_at_times": {}})
        self.no(404, "Not found.")
    def do_PUT(self): self.body(); self.out({"status": "OK"})
    do_DELETE = do_PUT
    def ws(self):
        k = base64.b64encode(hashlib.sha1((self.headers["Sec-WebSocket-Key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        self.send_response(101)
        for a, v in (("Upgrade", "websocket"), ("Connection", "Upgrade"), ("Sec-WebSocket-Accept", k)): self.send_header(a, v)
        self.end_headers(); lock = threading.Lock()
        def send(o, op=1):
            d = o if isinstance(o, bytes) else json.dumps(o).encode(); n = len(d)
            with lock: self.wfile.write(bytes([128 | op]) + (bytes([n]) if n < 126 else b"\x7e" + struct.pack(">H", n)) + d); self.wfile.flush()
        send({"event": "hello", "data": {"connection_id": "c", "server_version": "10.5.0"}, "broadcast": {}, "seq": 0})
        try:
            while True:
                h = self.rfile.read(2)
                if len(h) < 2: break
                n = h[1] & 127
                if n == 126: n = struct.unpack(">H", self.rfile.read(2))[0]
                mask = self.rfile.read(4); d = bytes(c ^ mask[i % 4] for i, c in enumerate(self.rfile.read(n)))
                op = h[0] & 15
                if op == 8: break
                if op == 9: send(d, 10)
                if op == 1:
                    r = json.loads(d)
                    if r.get("action") == "authentication_challenge" or "seq" in r: send({"status": "OK", "seq_reply": r.get("seq")})
        except OSError: pass
        self.close_connection = True
import ssl
class TLSServer(ThreadingHTTPServer):
    daemon_threads=True
    def finish_request(s,r,a):
        try: super().finish_request(CTX.wrap_socket(r,server_side=True),a)
        except OSError as e: print("tls",e,file=sys.stderr,flush=True)
CTX=ssl.create_default_context(ssl.Purpose.CLIENT_AUTH); CTX.load_cert_chain(sys.argv[3]+".crt",sys.argv[3]+".key")
TLSServer(("127.0.0.1",int(sys.argv[1])),H).serve_forever()

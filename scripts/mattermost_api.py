"""The Mattermost REST client the seeding, fixture and benchmark scripts share."""

from __future__ import annotations

import json
import time
import urllib.error
import urllib.request
import uuid


class Api:
    """A tiny Mattermost REST client on urllib."""

    def __init__(self, server: str, token: str | None = None):
        self.server = server.rstrip("/")
        self.token = token

    def request(self, method: str, path: str, body=None, *, raw: bytes | None = None,
                content_type: str | None = None, ok404=False, ok_error=False, headers=False):
        url = f"{self.server}/api/v4{path}"
        data = raw
        hdrs = {}
        if body is not None:
            data = json.dumps(body).encode()
            hdrs["Content-Type"] = "application/json"
        if content_type:
            hdrs["Content-Type"] = content_type
        if self.token:
            hdrs["Authorization"] = f"Bearer {self.token}"
        req = urllib.request.Request(url, data=data, method=method, headers=hdrs)
        for attempt in range(5):
            try:
                with urllib.request.urlopen(req, timeout=60) as resp:
                    payload = resp.read()
                    value = json.loads(payload) if payload else None
                    return (value, resp.headers) if headers else value
            except urllib.error.HTTPError as err:
                if err.code == 404 and ok404:
                    return None
                if err.code == 429 and attempt < 4:
                    time.sleep(1 + attempt)
                    continue
                if ok_error:
                    return json.loads(err.read())
                detail = err.read().decode(errors="replace")
                raise SystemExit(f"{method} {path} failed: {err.code} {detail}") from None
        raise AssertionError("unreachable")

    def get(self, path, **kw):
        return self.request("GET", path, **kw)

    def post(self, path, body=None, **kw):
        return self.request("POST", path, body, **kw)

    def put(self, path, body=None, **kw):
        return self.request("PUT", path, body, **kw)

    def login(self, username: str, password: str) -> dict:
        user, headers = self.post("/users/login", {"login_id": username, "password": password}, headers=True)
        self.token = headers["Token"]
        return user

    def upload(self, path: str, fields: dict[str, str], files: list[tuple[str, str, bytes, str]]):
        """multipart/form-data with `files` as (field, filename, bytes, type)."""
        boundary = uuid.uuid4().hex
        parts = []
        for name, value in fields.items():
            parts.append(f"--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n".encode())
        for name, filename, data, kind in files:
            parts.append(
                f"--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n"
                f"Content-Type: {kind}\r\n\r\n".encode() + data + b"\r\n")
        parts.append(f"--{boundary}--\r\n".encode())
        return self.post(path, raw=b"".join(parts),
                         content_type=f"multipart/form-data; boundary={boundary}")

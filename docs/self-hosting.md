# Host Matty yourself

You can run Matty's web app next to your own Mattermost server, so people
open it at an address like `https://chat.example.com/matty/` with nothing to
install.

Matty on the web is a folder of static files. There is no Matty server, no
database and no account to create: each person's browser downloads the files
from you and then talks straight to your Mattermost server, with that
person's own sign-in.

You need:

- a Mattermost server that people reach over **HTTPS**. Browsers refuse to
  run Matty on a plain `http://` page (`http://localhost` is the exception,
  for a try-out);
- access to the reverse proxy in front of it (nginx, Caddy or another);
- a Matty release **after 1.1.0**. Earlier ones have neither the Docker
  image nor the web download.

There are two places to put it:

| | Address | Changes in Mattermost |
| --- | --- | --- |
| [Next to Mattermost](#next-to-mattermost) (simplest) | `https://chat.example.com/matty/` | none |
| [At its own address](#at-its-own-address) | `https://matty.example.com/` | two settings |

Replace `chat.example.com` with your Mattermost server's address throughout.

## Next to Mattermost

### With Docker

**1. Start Matty** on the machine that runs your reverse proxy:

```sh
docker run -d --name matty --restart unless-stopped \
  -p 127.0.0.1:8070:8080 \
  -e MATTY_SERVER=https://chat.example.com \
  ghcr.io/karyalabs/matty-web:latest
```

`MATTY_SERVER` is the server's full address as people type it in a browser.
Matty opens on that server's sign-in, so nobody has to enter it. To see that
it runs:

```sh
curl http://127.0.0.1:8070/config.json    # {"server": "https://chat.example.com", ...}
```

If port 8070 is taken, run `docker rm matty` and start it again with another
port in front of `:8080`, here and in step 2.

**2. Send `/matty/` to it** from your reverse proxy, and reload the proxy.

nginx, inside the `server` block for `chat.example.com`:

```nginx
location /matty/ {
    proxy_pass http://127.0.0.1:8070/;
}
```

Caddy, inside the `chat.example.com` block. Your existing
`reverse_proxy` line for Mattermost moves into the `handle` at the end:

```caddy
redir /matty /matty/
handle_path /matty/* {
    reverse_proxy 127.0.0.1:8070
}
handle {
    reverse_proxy 127.0.0.1:8065
}
```

**3. Open `https://chat.example.com/matty/`** and sign in. Then
[bring in the others](#bring-in-the-others).

If your proxy runs in Docker too, put Matty on the same Docker network and
use `http://matty:8080/` in place of `http://127.0.0.1:8070/`. With Docker
Compose, add this to the `services` of the file your proxy is in, since
another file makes a network of its own. Start Matty before you reload nginx,
which refuses a name it can't find:

```yaml
services:
  matty:    # beside your proxy's service
    image: ghcr.io/karyalabs/matty-web:latest
    restart: unless-stopped
    environment:
      MATTY_SERVER: https://chat.example.com
```

### Without Docker

**1. Unpack the release** where your web server can read it. The first two
lines ask GitHub which
[release](https://github.com/karyalabs/matty/releases/latest) is the newest;
to install another, set `version` yourself:

```sh
latest=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/karyalabs/matty/releases/latest)
version=${latest##*/v}
curl -fLO "https://github.com/karyalabs/matty/releases/download/v$version/Matty-$version-web.tar.gz"
sudo mkdir -p /var/www
sudo tar -xzf "Matty-$version-web.tar.gz" -C /var/www    # makes /var/www/matty
echo '{"server": "https://chat.example.com"}' | sudo tee /var/www/matty/config.json
```

**2. Serve the folder** and reload the web server. The first two headers are
required: without them the browser won't start Matty.

nginx, inside the `server` block for `chat.example.com`:

```nginx
location = /matty {
    return 301 /matty/;
}
location /matty/ {
    alias /var/www/matty/;
    gzip_static on;
    add_header Cross-Origin-Opener-Policy same-origin;
    add_header Cross-Origin-Embedder-Policy require-corp;
    add_header Cache-Control no-cache;
}
```

Caddy, inside the `chat.example.com` block, with your existing
`reverse_proxy` line for Mattermost in the last `handle`:

```caddy
redir /matty /matty/
handle_path /matty/* {
    root * /var/www/matty
    header Cross-Origin-Opener-Policy same-origin
    header Cross-Origin-Embedder-Policy require-corp
    header Cache-Control no-cache
    file_server {
        precompressed br gzip
    }
}
handle {
    reverse_proxy 127.0.0.1:8065
}
```

**3. Open `https://chat.example.com/matty/`** and sign in. Then
[bring in the others](#bring-in-the-others).

Each large file in the release has two compressed copies beside it: Brotli
(`.br`), about 7 MB for a first visit, and gzip (`.gz`), about 10 MB. Without
them a first visit is 27 MB. `precompressed` sends whichever the browser
takes, and `gzip_static` sends the gzip one. If nginx says it doesn't know
`gzip_static`, leave that line out.

For the Brotli copies, nginx needs a module. On Debian and Ubuntu, install
`libnginx-mod-http-brotli-static`, and add `brotli_static on;` under
`gzip_static on;`. The Docker image already sends them.

Any folder name works in place of `matty`. The name can't be the same as a
Mattermost team's, since a team's channels live at `/<team name>/`.

## At its own address

Use this when you can't change the proxy in front of Mattermost, or want
Matty on a separate host.

**1. Serve Matty** at, say, `https://matty.example.com/`, with the Docker
image or the unpacked files as above, but at `/` instead of `/matty/`.
`MATTY_SERVER` (or `server` in `config.json`) is still your Mattermost
server: `https://chat.example.com`.

**2. Allow that address in Mattermost.** A browser lets a page talk to a
server at another address only when the server agrees. In **System Console →
Integrations → CORS**, or in Mattermost's own `config.json`:

| Setting | Value |
| --- | --- |
| **Enable cross-origin requests from** (`ServiceSettings.AllowCorsFrom`) | `https://matty.example.com` |
| **CORS Exposed Headers** (`ServiceSettings.CorsExposedHeaders`) | `Token ETag X-Request-Id X-Ratelimit-Limit X-Ratelimit-Remaining X-Ratelimit-Reset` |

Separate several addresses with spaces, and **restart Mattermost**: it reads
these two settings only as it starts. The same two settings, with
`https://karyalabs.dev`, let people use the copy at
<https://karyalabs.dev/matty/app/> without hosting anything.

## Bring in the others

Send people Matty's address. They sign in with the Mattermost account they
already have, and find the same channels and messages. Mattermost's own web
app keeps working beside it.

Someone without an account needs one first, and Matty can't create it. In
Matty, click the server's name at the top left, choose **Invite people to**
your team, then **Copy invite link**. The link opens Mattermost's own page,
where they choose a username and a password, and it leaves them in
Mattermost. So send Matty's address along with it. The link works without
email being set up in Mattermost.

## Settings

The Docker image takes environment variables; the unpacked files take a
`config.json` beside `index.html`. All of it is optional.

| Docker | `config.json` | What it does |
| --- | --- | --- |
| `MATTY_SERVER=https://chat.example.com` | `"server": "https://chat.example.com"` | The server Matty opens on. Without it, people type an address, as in the desktop app. |
| `MATTY_USAGE_COUNT=off` | `"usage_count": false` | Stops the [anonymous usage count](usage-count.md) for everyone who uses this copy. On by default. |

A change takes effect the next time someone loads the page. For the image,
remove the container and start it again with the new values first
(`docker restart` keeps the old ones).

## Updating

- **Docker**: run `docker pull ghcr.io/karyalabs/matty-web:latest` and
  `docker rm -f matty`, then the `docker run` from above again. With Compose:
  `docker compose pull matty && docker compose up -d matty`. To choose when you move, use a version tag
  such as `:1.2.0` instead of `:latest`.
- **Files**: unpack the newer release over the old one with the same `tar`
  command. Your `config.json` stays. People with Matty open keep the version
  they have until they reload.

## What it connects to

People's browsers talk to your Matty address and your Mattermost server, and
to nobody else except:

- `karyalabs.dev`, once a day, for the usage count above, unless it is off;
- GIPHY, while someone browses GIFs, and only if GIFs are on in Mattermost;
- the sites of images that people link to in messages, unless Mattermost's
  image proxy is on.

Sign-ins are kept in the person's browser, for this address only. Nothing
about them reaches the machine that serves Matty's files.

## Good to know

- **Single sign-on works next to Mattermost, and not on a host of its
  own**: when Matty is at your Mattermost server's own address, as in
  [Next to Mattermost](#next-to-mattermost), GitLab, Google, Office 365,
  OpenID and SAML work. The tab goes to your sign-in page and comes back
  signed in. Mattermost only sends people back to an address that starts
  with its **Site URL** (System Console > Environment > Web Server), so
  that must be the address people open. Three things differ from a password
  sign-in:
  - Matty runs on the same session as Mattermost's own web app in that
    browser. Signing out of either signs out both.
  - If someone else signs in to Mattermost in that browser, Matty stops and
    asks to sign in again, rather than show one person's messages to
    another.
  - Matty and Mattermost must share the address down to the port.
    `https://chat.example.com/matty/` works for `https://chat.example.com`;
    `https://matty.example.com` does not.

  On a host of its own, single sign-on still hands the sign-in to a desktop
  app. Email, username and AD/LDAP passwords work everywhere, with
  multi-factor codes, and so do personal access tokens, if you turn those
  on in Mattermost.
- **An [authentication secret](https://docs.mattermost.com/deployment-guide/server/pre-authentication-secrets)
  shuts the browser out**: a proxy that asks for one in front of Mattermost
  refuses every web page, because a browser can't send it on the live
  connection. The desktop apps can.
- The desktop apps don't need any of this: they connect to your server
  directly.
- [What differs from the desktop](web.md#what-differs-from-the-desktop)
  lists the rest.

## If something goes wrong

| What you see | What to do |
| --- | --- |
| "Matty needs a secure connection" | Open the page with `https://`. |
| "This page is missing two headers Matty needs" | The `Cross-Origin-…` headers aren't reaching the browser. Check with `curl -I https://chat.example.com/matty/`. In nginx, an `add_header` inside a nested `location` replaces the ones outside it. |
| "Can't reach chat.example.com" at sign-in | At its own address: the two Mattermost settings, spelled exactly like the address in the browser, with `https://` and no slash at the end. Next to Mattermost: `MATTY_SERVER` must be the same address as the page's. |
| "A browser won't let this page talk to chat.example.com over http" | `MATTY_SERVER` starts with `http://`. Use the server's `https://` address. |
| "502 Bad Gateway" at `/matty/` | Matty isn't running, or on another port than the proxy asks. If `docker ps` says `Restarting`, `docker logs matty` says which setting it can't read. |
| Mattermost's own page, or a 404, at `/matty/` | The proxy still sends the folder to Mattermost. Reload its configuration, and check that the `location` is in the right `server` block. |
| "Matty can't draw in this browser" | The browser has no WebGL 2: turn on hardware acceleration in its settings. |
| "The browser's graphics stopped working" | The browser's graphics process crashed and Matty couldn't start drawing again. Reload the page with the browser's own reload button. Chrome keeps graphics from a page after two crashes in two minutes, until it is reloaded that way. |
| Matty asks for a server address | `config.json` isn't there or isn't valid JSON. Open `https://chat.example.com/matty/config.json` to see what is served. |

Still stuck? [Open an issue](https://github.com/karyalabs/matty/issues/new/choose)
with the browser's console output.

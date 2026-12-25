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
Matty opens on that server's sign-in, so nobody has to enter it.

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

**3. Open `https://chat.example.com/matty/`** and sign in.

If your proxy runs in Docker too, put Matty on the same Docker network and
use `http://matty:8080/` in place of `http://127.0.0.1:8070/`; the `-p` line
isn't needed then. With Docker Compose:

```yaml
services:
  matty:
    image: ghcr.io/karyalabs/matty-web:latest
    restart: unless-stopped
    environment:
      MATTY_SERVER: https://chat.example.com
```

### Without Docker

**1. Unpack the release** where your web server can read it. Set `version`
to the newest one on the
[releases page](https://github.com/karyalabs/matty/releases/latest):

```sh
version=1.2.0
curl -fLO "https://github.com/karyalabs/matty/releases/download/v$version/Matty-$version-web.tar.gz"
sudo mkdir -p /var/www
sudo tar -xzf "Matty-$version-web.tar.gz" -C /var/www    # makes /var/www/matty
echo '{"server": "https://chat.example.com"}' | sudo tee /var/www/matty/config.json
```

**2. Serve the folder** and reload the web server. The first two headers are
required: without them the browser won't start Matty.

nginx, inside the `server` block for `chat.example.com`:

```nginx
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
        precompressed gzip
    }
}
handle {
    reverse_proxy 127.0.0.1:8065
}
```

**3. Open `https://chat.example.com/matty/`** and sign in.

`gzip_static` and `precompressed` send the compressed copies that come with
the release, about 10 MB on a first visit instead of 27 MB. If nginx says it
doesn't know `gzip_static`, leave that line out.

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

## Settings

The Docker image takes environment variables; the unpacked files take a
`config.json` beside `index.html`. All of it is optional.

| Docker | `config.json` | What it does |
| --- | --- | --- |
| `MATTY_SERVER=https://chat.example.com` | `"server": "https://chat.example.com"` | The server Matty opens on. Without it, people type an address, as in the desktop app. |
| `MATTY_USAGE_COUNT=off` | `"usage_count": false` | Stops the [anonymous usage count](usage-count.md) for everyone who uses this copy. On by default. |
| `MATTY_SAVED_MESSAGES=off` | `"saved_messages": false` | Keeps no messages in people's browsers between visits ([below](#what-stays-in-the-browser)). They are kept by default. |

A change takes effect the next time someone loads the page (after
`docker restart` or re-creating the container, for the image).

## Updating

- **Docker**: `docker pull ghcr.io/karyalabs/matty-web:latest`, then remove
  and start the container again. To choose when you move, use a version tag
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

## What stays in the browser

For each account that is signed in, Matty keeps in the browser's own storage,
under this address:

- the sign-in and the person's settings;
- a copy of what Matty last knew of the server: channels, people and the
  messages of the channels they opened. The next visit shows it at once, also
  without a connection, while Matty asks the server for what is new. A
  burn-on-read message someone revealed can be in it until Matty is next
  open. Pictures and other files are not in it.

Mattermost's own web app keeps the sign-in but not the messages. The copy is
not encrypted, so someone who can read the browser's files on that computer
can read it. Signing out, removing the server or a sign-in that has expired
deletes it, but a session that ends while Matty is closed leaves it there
until Matty is opened again in that browser. If your rules don't allow that,
or people use shared computers, turn it off with the setting above: the
copies already made go the next time each person opens Matty.

## Good to know

- **Single sign-on doesn't work in the browser yet**: GitLab, Google,
  Office 365, OpenID and SAML hand the sign-in to a desktop app. Email,
  username and AD/LDAP passwords work, with multi-factor codes. For
  the others, people can sign in with a personal access token, if you turn
  those on in Mattermost.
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
| Mattermost's own page, or a 404, at `/matty/` | The proxy still sends the folder to Mattermost. Reload its configuration, and check that the `location` is in the right `server` block. |
| "Matty can't draw in this browser" | The browser has no WebGL 2: turn on hardware acceleration in its settings. |
| Matty asks for a server address | `config.json` isn't there or isn't valid JSON. Open `https://chat.example.com/matty/config.json` to see what is served. |

Still stuck? [Open an issue](https://github.com/karyalabs/matty/issues/new/choose)
with the browser's console output.

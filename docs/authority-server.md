# The authority server

An online campaign runs on an **authority server**: a small program that
keeps the campaign's characters, takes every change from the GM and the
players, saves it at once with its full history, and sends it to whoever
else sees that character. The GM sets a server up once and then does
everything from the app.

Run it in a container on a machine that stays on (a home server, a
VPS, Coolify, Unraid...): players can then play whenever they like, also
while the GM's computer is off. To try things out on one computer, run
`chummer-authority serve --listen 127.0.0.1:7470` and add
`http://127.0.0.1:7470` in the app.

One server can host many campaigns.

## Run it in a container

```bash
curl -O https://raw.githubusercontent.com/shamblashini/chummer-rs/delta/packaging/authority/docker-compose.yml
docker compose up -d
docker compose logs chummer-authority
```

The log of the first start shows the **setup key**:

```text
No admin yet. In chummer-rs, add this server with its address and the setup key: k7m2q-x9rtp-...
```

It is kept in the container's volume (`/data/setup-key`); show it again
with `docker compose exec chummer-authority chummer-authority setup-key`.
To choose it yourself, set `CHUMMER_SETUP_KEY` in the compose file before
the first start.

The image is `ghcr.io/shamblashini/chummer-authority`:

| Tag | For |
|---|---|
| `stable` (also `latest`), `0.8.0`... | chummer-rs (the stable channel) |
| `delta`, `0.8.0-delta.1`... | chummer-rs (delta) |

A channel's tag only moves to that channel's releases, so a delta
server never pulls a stable image and the other way round. The
`docker-compose.yml` of each release already names its channel's tag;
the one in the repository says `:stable`. Prefer the channel tag over
`latest`: `latest` is Docker's default when no tag is given, and it
stays on stable.

The server's version must match the apps' (before 1.0, versions do not
mix); when they differ, the app says whose is older. When the apps
update, update the server too: `docker compose pull && docker compose
up -d`. To stay on one version, use its tag (`:0.8.0-delta.1`).

### Put it behind TLS

The server speaks plain HTTP and WebSocket on port 7470. On the internet,
put your TLS proxy in front of it and give it a name, for example
`https://chummer.example.org` → `http://chummer-authority:7470`.
Any proxy that passes WebSockets works (Traefik, Caddy, nginx, Coolify's
proxy). With Caddy:

```text
chummer.example.org {
    reverse_proxy 127.0.0.1:7470
}
```

On a LAN you can use `http://<the machine's address>:7470` directly.

`GET /health` answers `ok` (for health checks). `GET /` says what the
server is.

## Add it in the app (once)

1. **Tools → Online Settings → Your servers**: the server's address
   (`https://chummer.example.org`), the setup key, and a name if you
   like. **Add server.**
2. The app proves it holds its device key and claims the server with the
   setup key: this device is now the server's admin. Another device of
   yours can be added the same way.

You never need the setup key again on this device.

## Put a campaign online

1. **File → New Campaign**: a name, and the server it runs on (your
   first server is picked already). **Create**: the campaign is made on
   the server and saved in your Campaigns folder; the file names the
   server, and opening it connects.
2. A campaign made "Only on this computer" goes online later: the
   **Put online…** button under the campaign's name (left), or the
   right drawer's **Players** tab. Every character is uploaded.
3. **New invite…**: the player's name, a character to give them, how
   long an unused link works. **Create link** and send the link
   (`https://chummer.example.org/join/<campaign>/<key>`) to that player
   only. Opened in a browser, the link says how to join.

Players paste the link in **File → Join Campaign…**. The first device
that joins with a link keeps it.

## What the server keeps

Everything is in its data folder (`/data` in the container):

| Path | What |
|---|---|
| `setup-key` | The setup key (mode 0600). |
| `server.key` | The server's own key. |
| `server.json` | Its admins (the GMs' devices). |
| `campaigns/<id>/campaign.authority` | A campaign: its characters, members, invites, rolls, chat. Saved every couple of seconds. |
| `campaigns/<id>/campaign.authority.journal` | Changes since that save, written before anyone is told (a crash loses nothing). |
| `campaigns/<id>/history/` | Every change to every character, for good, with a snapshot every 100 versions. |
| `settings/` | The GMs' settings presets (house rules), uploaded by the app. |
| `deleted/` | Campaigns deleted from the app; remove them yourself. |

Back it up like any data folder. The server's operator can read
everything in it: run it yourself, or where you trust whoever runs it.

## Security

- There are no accounts or passwords. Each app has a device key (an
  ed25519 key in its config folder); the server checks it with a fresh
  challenge on every connection.
- The setup key makes a device an admin. Keep it like a password;
  `chummer-authority setup-key --new` replaces it (admins stay admins).
- An invite link is a player's seat: whoever opens it first, on one
  device, joins as that player. The GM can give a player a new link,
  revoke it, or remove the player.
- Use TLS (`https://`) on the internet: it protects what travels and the
  links.

## Command line

```bash
chummer-authority serve [--listen 0.0.0.0:7470] [--data DIR] [--setup-key KEY]
chummer-authority setup-key [--data DIR] [--new]
chummer-authority status [--data DIR]
```

Environment variables: `CHUMMER_LISTEN`, `CHUMMER_DATA`,
`CHUMMER_SETUP_KEY`, `CHUMMER_RESOURCES` (the game data; set in the
image), `RUST_LOG`. Without a container: `packaging/authority/chummer-authority.service`
is a systemd unit.

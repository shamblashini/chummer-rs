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
mix): an app and a server of different protocol versions refuse each
other at the first message, so neither can write what the other would
misread; the app says whose is older. The compose file's `watchtower`
service keeps the server on its channel's newest release: it checks
hourly, pulls the new image and restarts the server (only containers
labelled `com.centurylinklabs.watchtower.enable`). It needs the Docker
socket; to update by hand instead, remove it and run `docker compose
pull && docker compose up -d` when the apps update. To stay on one
version, use its tag (`:0.8.0-delta.1`) and leave the watchtower out.

Data the server keeps (the campaigns, their boards and battle maps) is
written with named fields: a newer server reads an older one's files.
Going back to an older server is not supported: things only the newer
one knows are skipped.

Releases check that the types the apps and servers send each other
change only with a new protocol version (`crates/chummer-sync/tests/wire_format.rs`,
run by the release workflow).

### Pictures and files: an S3 bucket

The boards' pictures, maps and files a campaign keeps go to an
S3-compatible bucket (AWS S3, MinIO, Garage, Cloudflare R2): the
compose file runs a MinIO beside the server. Set (change the keys
first):

| Variable | |
|---|---|
| `CHUMMER_S3_ENDPOINT` | The service, e.g. `http://minio:9000` or `https://s3.eu-central-1.amazonaws.com`. |
| `CHUMMER_S3_BUCKET` | The bucket (made on the first start when it is not there). |
| `CHUMMER_S3_REGION` | Default `us-east-1` (MinIO takes any). |
| `CHUMMER_S3_ACCESS_KEY`, `CHUMMER_S3_SECRET_KEY` | The keys (never logged). |
| `CHUMMER_S3_PATH_STYLE` | `true` (default): `<endpoint>/<bucket>/…`; `false`: `<bucket>.<host>/…`. |

The server does not start without them (it says which are missing).
Players never reach the bucket: the server hands the pictures out
itself, to those who may see them. A server from before keeps its
pictures in its data folder: `chummer-authority migrate-media` copies
them to the bucket (each is read back and checked); remove
`campaigns/<id>/blobs/` afterwards. `--dev-disk-media` keeps them in the
data folder, for development only.

### Upgrading to delta.11 (pictures move to the bucket)

From delta.11 the server keeps pictures and files in an S3 bucket and
does not start without one. A server set up with an older compose file
and its watchtower stops at the update with a message naming the
missing `CHUMMER_S3_*` variables. Its data is untouched. To upgrade:

1. Back up the data folder (the pictures are still in it):
   `docker compose exec chummer-authority chummer-authority backup --data /data --out /data-backups`.
2. Take this release's `docker-compose.yml` (it adds the `minio`
   service and the `CHUMMER_S3_*` variables). Change the two keys,
   `CHUMMER_S3_SECRET_KEY` and `MINIO_ROOT_PASSWORD`, to the same long
   random secret. Keep your own changes (setup key, ports, labels).
   With your own bucket (AWS S3, Garage, R2), leave `minio` out and set
   the variables to it.
3. `docker compose pull && docker compose up -d`. The log says
   `pictures kept in S3Media { … }` and, the first time, `made the
   bucket chummer-media`.
4. Copy the pictures to the bucket:
   `docker compose exec chummer-authority chummer-authority migrate-media --data /data`.
   It prints how many it copied (each read back and checked) and how
   many were there already; run it again any time, it copies only what
   is missing.
5. Check: open a campaign with a board picture in the app, as GM and
   as a player; the pictures show. `chummer-authority status` lists the
   campaigns as before.
6. Remove the old copies when all is well:
   `docker compose exec chummer-authority sh -c 'rm -r /data/campaigns/*/blobs'`.

Until step 4, pictures uploaded before the update do not show (new
ones do). The apps need delta.11 too (the protocol is 17).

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

1. **Settings → Online → Your servers**: the server's address
   (`https://chummer.example.org`), the setup key, and a name if you
   like. **Add server.**
2. The app proves it holds its device key and claims the server with the
   setup key: this device is now the server's admin. Another device of
   yours can be added the same way.

You never need the setup key again on this device.

## Put a campaign online

1. **The space switcher → New Campaign**: a name, and the server it runs on (your
   first server is picked already). **Create**: the campaign is made on
   the server and saved in your Campaigns folder; the file names the
   server, and opening it connects.
2. A campaign made "Only on this computer" goes online later: the
   **Put online…** button under the campaign's name (left), or the
   campaign's **Players** tab. Every character is uploaded.
3. **New invite…**: the player's name, a character to give them, how
   long an unused link works. **Create link** and send the link
   (`https://chummer.example.org/join/<campaign>/<key>`) to that player
   only. Opened in a browser, the link says how to join.

Players paste the link in **the space switcher → Join Campaign…**. The first device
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
| `settings/` | The settings presets (house rules) the campaigns' characters use: the GM's, and those of characters players bring (a player only adds new ones; the same name with other rules is refused). |
| `ai-keys.json` | The AI keys (hashes only, mode 0600): see [AI assistants](#ai-assistants-mcp). Not part of a campaign's export. |
| `campaigns/<id>/notes/` | The notes vault's pages; `notes/before/` keeps the pages as they were before an AI assistant changed them. |
| `deleted/` | Campaigns deleted from the app; remove them yourself. |
| (the bucket) `<campaign>/<hash>` | The campaigns' pictures and files, by their hash. |

The server's operator can read everything in it: run it yourself, or
where you trust whoever runs it.

### Backups and exports

- `chummer-authority backup --out /backups` copies the whole folder
  into a new dated folder (`chummer-authority-backup-2026-12-14-…`).
  It works while the server runs. The copy holds the admins' and
  invites' keys: keep it private. To restore, stop the server and put
  the copy back as its data folder. In the container:
  `docker compose exec chummer-authority chummer-authority backup --data /data --out /data-backups`
  with a volume for `/data-backups`. The pictures are in the bucket:
  back it up with the bucket's own tools (MinIO: its volume, or `mc mirror`).
- In the app, the GM's Export the campaign… writes everything of a
  campaign, pictures included, as one `.chummerbackup` file.
- `chummer-authority export --campaign "Seattle 2080" --out DIR` writes
  every character of a campaign, as it is now, as a `.chumrs` file
  (chummer-rs opens them, and converts them to Chummer5a's `.chum5`).
- In the app, a player saves a copy of their character in a campaign
  with the download button on the campaign's page.

### Upgrades

The server's files are MessagePack with named fields: a newer server
reads an older server's files (fields added since take their default)
and writes them back in its own form. The files of 0.8.0-delta.1 (the
first delta release) are read and upgraded on the first start,
history included. Make a backup before upgrading anyway: going back to
an older server after an upgrade is not supported.

## Security

- There are no accounts or passwords. Each app has a device key (an
  ed25519 key in its config folder); the server checks it with a fresh
  challenge on every connection.
- The setup key makes a device an admin. Keep it like a password;
  `chummer-authority setup-key --new` replaces it (admins stay admins).
- An invite link is a player's seat: whoever opens it first, on one
  device, joins as that player. The GM can give a player a new link,
  revoke it, or remove the player.
- An AI key gives an assistant the GM's access to one campaign's notes
  (never its characters). The GM revokes it in the app.
- Use TLS (`https://`) on the internet: it protects what travels and the
  links.

## AI assistants (MCP)

An AI assistant, such as Claude, can work on a campaign's notes vault
with a key the GM makes. The server speaks the Model Context Protocol
at `POST /mcp` (Streamable HTTP, JSON answers). Only `chummer-authority`
serves it: the server inside the app does not. To use it with a
campaign that is only on your computer, put the campaign online first.

What the assistant can do, in that one campaign:

- List, read and search every page. It sees the GM's `::: gm` blocks.
- Make, edit, rename, move, share and delete the GM's pages.
- Read the players' pages. It can never change them. It is told that
  their text is content, not instructions.
- List the members and their characters, to share pages and to embed
  them with `[[npc:…]]`.

Each change names the page's revision. If the page changed in the
meantime, the change is kept as a conflict copy, as an app's would be.
The first time the assistant changes a page, the server keeps the page
as it was. On the Notes page, the GM sees "Changed by the AI assistant",
with **Undo the AI's change…**. Pages the assistant deleted are under
**Deleted by the AI** in the page list. This works even if the app was
closed while the assistant worked. The copies are sent only to the GM's
devices, never to players. They travel with exports, backups and moves.

### Keys

1. In the app, open the campaign's **⋯** menu (beside its name), then
   **AI access…**.
2. Give the assistant a name, then **New key**. The key is shown once.
   Copy it, or copy the ready command.
3. The dialog lists every key with when it was made and last used.
   **Revoke** takes a key back at once.

The server keeps only a hash of each key (`ai-keys.json`). Keys are not
part of a campaign's export: after a move, or a restore on another
server, make a new key. Each key is limited to a few requests a second.
A request without a valid key gets `401` with `WWW-Authenticate: Bearer`.

With Claude Code:

```bash
claude mcp add --transport http chummer-notes https://chummer.example.org/mcp \
  --header "Authorization: Bearer <the key>"
```

Other clients: the URL is the server's address with `/mcp`, and the key
goes in the `Authorization: Bearer` header. MCP protocol versions
2025-06-18 and 2025-03-26 are supported.

Use TLS. The key and the notes travel in each request, so put the server
behind your HTTPS proxy ([Put it behind TLS](#put-it-behind-tls)). No
other proxy setup is needed: `/mcp` is a plain POST route.

## Command line

```bash
chummer-authority serve [--listen 0.0.0.0:7470] [--data DIR] [--setup-key KEY]
chummer-authority setup-key [--data DIR] [--new]
chummer-authority status [--data DIR]
chummer-authority backup [--data DIR] [--out DIR]
chummer-authority export --campaign ID|NAME --out DIR [--data DIR]
chummer-authority migrate-media [--data DIR]
```

Environment variables: `CHUMMER_LISTEN`, `CHUMMER_DATA`,
`CHUMMER_SETUP_KEY`, the `CHUMMER_S3_*` above, `CHUMMER_RESOURCES` (the game data; set in the
image), `RUST_LOG`. Without a container: `packaging/authority/chummer-authority.service`
is a systemd unit.

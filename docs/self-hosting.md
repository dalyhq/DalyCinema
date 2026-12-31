# Your own server

English · [Русский](self-hosting.ru.md) · [Українська](self-hosting.uk.md)

## What you need

- Docker and Docker Compose. Both x86-64 and ARM64 work.
- A folder with videos. The server puts downloaded releases there and deletes only what it put there itself. If you don't plan to
  download, you can mount it read-only (`:ro`).
- Space for streaming torrents: up to 20 GB by default in the `data` volume, that is, on the Docker disk and not in the video folder.
- A processor to match your appetite: sending a file as is costs almost nothing, transcoding 1080p takes several cores.
  On Linux with an Intel or AMD graphics card, uncomment `devices` in the compose file, and the card will do the encoding.

## One command

```sh
curl -fsSL https://github.com/dalyhq/DalyCinema/releases/latest/download/install.sh | sh
```

The installer checks Docker, asks for your movie folder and address, makes up the passwords and starts the server. Everything lives in
`~/dalycinema`: `docker-compose.yml` and `.env`. Enter `https://` and your domain, and the server gets a certificate by itself, as long as
ports 80 and 443 are free.

Run it again to update: it saves a copy of the database, downloads the new image and restarts. To skip the questions, use variables:

```sh
curl -fsSL https://github.com/dalyhq/DalyCinema/releases/latest/download/install.sh | YES=1 MEDIA_DIR=/srv/media ADDRESS=https://cinema.example.com sh
```

## Docker Compose

The same by hand, in an empty folder:

```sh
curl -fsSLO https://github.com/dalyhq/DalyCinema/releases/latest/download/docker-compose.yml
```

Next to it, create `.env` with permissions 600:

```sh
DALYCINEMA_PUBLIC_URL=http://192.168.1.10:8500
MEDIA_DIR=/srv/media
PUID=1000
PGID=1000
# openssl rand -hex 32 — a different one for each line
DALYCINEMA_SECRET_KEY=
POSTGRES_PASSWORD=
```

```sh
docker compose up -d
```

The image is `ghcr.io/dalyhq/dalycinema`, for x86-64 and ARM64. Tags: `latest`, the version number (`1.2.0`), its fixes (`1.2`) and `edge`, the
latest build from main. To choose one, set `IMAGE_TAG` in `.env`.

**From source:** put `.env` in `infra/selfhost` and run there
`docker compose -f docker-compose.yml -f build.yml up -d --build`.

## Dokploy

“Create Service → Compose”, then “Advanced → Import” inside: paste the contents of
[import.base64](../infra/dokploy/import.base64). Dokploy makes up the passwords and the domain itself. Once you turn on HTTPS for the domain,
change `http` to `https` in `DALYCINEMA_PUBLIC_URL` under “Environment” and deploy again.

Movies live in the `dalycinema-media` volume. To use a folder on the server, replace the line `dalycinema-media:/media` in the compose file with
`/path/to/movies:/media` and put the folder's owner in `user`. Change the version in the `image` line.

## Configuration

All variables with explanations are in [.env.example](../.env.example): add the ones you need to `.env` and run `docker compose up -d` again.
`PUID` and `PGID` are the owner of the library files (1000 by default).

`DALYCINEMA_PUBLIC_URL` must match the address in the browser exactly: cookies and requests are checked against it.

## Sign-in

You can keep accounts on the server itself or leave them to a sign-in provider. The emergency password is separate, for the worst case.

1. **Your own accounts**, if no provider is configured. Whoever opens an empty server first creates the administrator account, so
   do it right after the start, before others learn the address. Everyone else needs an invite link: “Manage → People →
   Invite”. If someone forgets their password, the administrator gives them a one-time link: “People → person → New password link”. To turn
   your own accounts off, set `DALYCINEMA_LOCAL_AUTH=false`; to have them alongside a provider, set it to `true`.
2. **OpenID Connect.** Register a client with your provider, with the redirect address `<PUBLIC_URL>/api/auth/oidc/callback`, and
   enter the issuer, id and secret. A new person sees “Waiting for access” until an administrator gives them a role. Whoever has `admin` in
   `roles` at the provider is an administrator here too; the names can be changed with the `DALYCINEMA_OIDC_ADMIN_*` variables.
3. **The emergency password** `DALYCINEMA_ADMIN_PASSWORD` is a long random string for when the provider is unavailable. At least 32
   characters: `openssl rand -hex 24`.

A server you show to strangers has two more ways in, both off by default. `DALYCINEMA_DEMO=true` adds a “Try the demo” button:
everyone gets a guest of their own for a day, and then it is deleted. `DALYCINEMA_DEMO_LIKE` is the email or login of the person whose
lists, ratings and playback positions the guest gets a copy of. `DALYCINEMA_LOCAL_LOGIN` and `DALYCINEMA_LOCAL_PASSWORD`
(at least 12 characters) create a single viewer with a password.

Roles add up: `viewer` watches and asks for titles, `finder` picks releases and watches without requests, `downloader` can also
keep a release on the server, `approver` decides on other people's requests, `admin` runs the server. The easiest way is to give them as a preset,
“Friend”, “Helper”, “Viewer” or “Kids”, right in the invite: “Manage → People → Invite”.

### DalyHub

DalyHub is a home for several Daly apps: one sign-in, one friends list and one home computer for all of them. The server works the same without it.

To connect it, get a code in DalyHub (“Manage → Services → Connect a service”) and enter it here: “Manage → Settings → DalyHub”. Or in the terminal:

```sh
docker compose exec app dalycinema pair https://hub.example.com PAIR-XXXX-XXXX
```

If DalyHub reaches this server at another address, for example by its container name, add `--internal-url http://app:8500`.

- **Sign-in** then goes through DalyHub instead of your previous provider. Your own accounts and the emergency password keep working. Someone new who has been given
  access in DalyHub becomes a viewer here right away; everything else is still up to you.
- **People from the previous provider** move with one button on the same page, or with `--move-from <issuer>` in the command. Only those DalyHub already
  knows are moved; first add them there with `dalyhub import-people`. History, lists and devices stay in place.
- **The home computer** connected in DalyHub also works for this server. The [home agent](#home-agent) connected here earlier stays as a backup.
- **To disconnect**, use the same page or `dalycinema unpair`. With `--move-back`, the people who were moved sign in the old way again.

You can also set the connection in `.env`: `DALYCINEMA_HUB_URL` and `DALYCINEMA_HUB_TOKEN`, along with the usual `DALYCINEMA_OIDC_*` variables. It can't be changed on the website then.

## Reverse proxy

The server speaks plain HTTP to the outside; encryption is the proxy's job. If you don't have one, add two lines to `.env`, `COMPOSE_PROFILES=https` and
`DALYCINEMA_HOST=cinema.example.com`: Caddy starts alongside and gets a certificate by itself. If you do, point it at the server's port and
keep that port for the proxy only, `HTTP_PORT=127.0.0.1:8500`. For Caddy, one line is enough:

```
cinema.example.com {
    reverse_proxy 127.0.0.1:8500
}
```

If a shared Traefik already holds ports 80 and 443 on the server, put
[traefik.yml](../infra/selfhost/traefik.yml) next to the compose file and add `COMPOSE_FILE=docker-compose.yml:traefik.yml` and `DALYCINEMA_HOST` to `.env`: the server joins the `traefik-public` network and opens no port of its own.

Turn off response buffering in the proxy if it is on: video is sent in pieces, on request. Watching together needs
WebSocket: Caddy and Traefik pass it through by themselves, in nginx add the `Upgrade` and `Connection` headers.

## First run

1. Open the site: a wizard creates the administrator account and asks for your movie folders and a TMDB key for descriptions (free at
   themoviedb.org). With a sign-in provider there is no wizard: sign in as an administrator.
2. The folders and the key can be changed in “Manage → Library” and “Manage → Settings → Metadata”.
3. Whatever the server couldn't recognise by name is in “Unmatched files”.

A library's card holds its folders (there can be several), the language of descriptions, the order of providers, `.nfo` and folder watching. New
files on a local disk appear by themselves a quarter of a minute after they are copied, on a network disk in a few minutes. If the disk
disconnects, your movies and watched marks stay and come back together with it.

For the server to write `.nfo` and to edit and delete files, it needs write access to the folder; for watching, read access is enough (`:ro`).

Opening markers appear in the background: the comparison needs at least two episodes of a season.

## Torrents and sources

Everything is set up on the site, under “Manage”: the torrent client and search are already inside, no other programs are needed. Releases can be
picked by an administrator and by those who are allowed to (“Picks a release themselves”); once a release is opened, every viewer can watch it.

If you don't need torrents, set `DALYCINEMA_DOWNLOADS=false`: the server shows only what is in your folders, and neither
sources nor following remain in the interface. `DALYCINEMA_REQUESTS=false` removes requests. With `DALYCINEMA_CATALOGS=false` the server doesn't contact TMDB,
AniList, Jikan or TVmaze: it takes descriptions and pictures from the files next to the videos, and the home page and search show nothing you don't have.

- **Play** starts right away. The episodes appear in the catalogue, and only what you play gets to the disk.
- **Download** is for good. The release finishes downloading and moves to the library, and your place in it is kept.

### Add a source

While there are no sources, the server searches nowhere; you can add a magnet link or a .torrent file without them, in “Downloads”.

1. Open “Manage → Releases → Sources”. The ready-made one (Internet Archive) connects with one button.
2. For any other, open “Custom source” and choose what it returns. Torznab needs only an address and a key, RSS usually
   just an address, JSON and HTML also need rules: where the list is, and where in a row the title and the link are.
3. In the address, put `{q}` where the search query goes: `https://example.org/search?q={q}`. Season and episode numbers are
   `{season}` and `{episode}`, with a leading zero `{season:02}` and `{episode:02}`.
4. Enter any title and press “Test”: you see both the parsed rows and the raw response. When everything is in place, save.

If the site shows search only after signing in, enter cookies. For HTML and JSON you can also set up a form sign-in: the address of the sign-in
page, the names of its fields, the login and the password, and then the server signs in by itself. If the site asks you to confirm that you are human, cookies are what's left.
Keys, cookies and passwords are never shown again. To move a source to another server, use “Description as text”; it contains
no secrets.

Connect only what you have the rights to: the owner of the server is responsible for what the sources contain.

### Plugins

A plugin does what rules can't describe: a source of its own, descriptions and ratings, subtitles, shelves, a page of its own, scheduled
tasks. Several come with the server and install without the internet.
“Manage → Plugins”; how to write your own and what it may do is in [plugins.md](plugins.md).

### Home agent

You need it if a source's site only answers a home address and the server is not at home. The agent runs on your computer, connects
to the server itself and opens the sites of only those sources and plugins where you turned it on. No ports on the router are needed, and video
doesn't go through it. When the computer is off, only those sources stop answering.

This agent is shared: it works for everyone who doesn't have their own. How people connect theirs is described [below](#a-computer-for-each-person).
If the server is connected to [DalyHub](#dalyhub), choose the computer there instead.

**On a Mac and on Windows** the agent is already inside the DalyCinema app: “Settings → Shared agent → Run on this Mac” or “Run on this
computer”. The app gets the token by itself.

**On Linux, or without the app**, on the computer where it will run, from the folder with the DalyCinema source code:

```sh
cargo install --locked --path crates/agent
dalycinema-agent setup    # asks for the server address and the token
dalycinema-agent run
```

The token is created on the site, “Manage → Releases → Home agent”, and is shown once. There is only one shared agent: a new token disconnects the previous one.

To start the agent automatically on Linux:

```sh
mkdir -p ~/.config/systemd/user
dalycinema-agent unit > ~/.config/systemd/user/dalycinema-agent.service
systemctl --user enable --now dalycinema-agent
loginctl enable-linger    # keep running even when you are not logged in
```

On a Mac:

```sh
dalycinema-agent unit > ~/Library/LaunchAgents/rest.daly.cinema.agent.plist
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/rest.daly.cinema.agent.plist
```

When the site shows “Connected”, turn on “Through the home agent” on the card of a source or a plugin.

The agent opens only sites on the internet. If a source lives in your home network, add the
`--home-network` flag to `setup`, and if it is on the same computer, `--this-computer`; a plugin also needs “Home network access” on its card.
For an agent that is already set up, these are `homeNetwork` and `thisComputer` in the settings file; restart the agent after editing it. Don't turn
them on without a need: this is the last barrier if the server gets hacked.

The settings are in `~/.config/dalycinema/agent.json`; the token is there, so only you can access the file. The agent connects to the server over https;
http works only for `localhost`. `dalycinema-agent status` tells you why it isn't connected. If you lose the computer, press “Disconnect” on
the site: the token stops working at once.

#### A computer for each person

A person who searches for releases themselves can connect up to five computers of their own: “Settings → Devices → My computers”. Plugins go through them
only on that person's behalf. The home network and the computer itself are always closed to them. Who may do this is decided by “Own home agent” in the
person's access.

In the Mac and Windows apps it is a single switch, “Settings → My computer”. For Linux the site shows ready-made commands with a code:

```sh
dalycinema-agent setup https://cinema.example ABCD-2345
dalycinema-agent run
```

The code works for ten minutes and only once. On Windows the settings are in `%APPDATA%\dalycinema\agent.json`, and `dalycinema-agent unit`
prints a command for Task Scheduler.

So that people don't have to build the program from source, put ready-made files in the `agents` folder inside `DALYCINEMA_DATA_DIR` (for another folder, set
`DALYCINEMA_AGENTS_DIR`), and the site will offer them itself. The names: `dalycinema-agent-windows-x86_64.exe`, `dalycinema-agent-windows-aarch64.exe`,
`dalycinema-agent-linux-x86_64`, `dalycinema-agent-linux-aarch64`, `dalycinema-agent-macos-aarch64`, `dalycinema-agent-macos-x86_64`.
It is easiest to build on the same kind of system:

```sh
cargo build --release --locked -p dalycinema-agent
cp target/release/dalycinema-agent data/agents/dalycinema-agent-linux-x86_64
```

On a Mac or Linux, the file for Windows is built with the `x86_64-pc-windows-gnu` target and needs mingw-w64 and NASM. For Linux, the
`x86_64-unknown-linux-musl` target gives a file that doesn't depend on the system version.

### Following

You turn it on on a title's page: the server looks for released episodes itself and takes the best release by the quality profile. The rules are
under “Manage”: allowed heights, audio, studios, size, words in the name. The log with reasons and the blocklist are there too.
Viewers ask for titles with requests; an administrator or a person with the `approver` role decides.

The server looks for an episode that has just come out every half an hour, for older ones less often. A release that gives nothing for six hours
is replaced with another. Both intervals are set in `.env`: `DALYCINEMA_FOLLOW_EVERY` and `DALYCINEMA_FOLLOW_STALL`.

### Space for streaming

“Manage → Settings → Downloads → Space for streaming releases” is how much disk space releases that are only being watched can take. Over
the limit, the server removes what was opened longest ago; the episode stays in the catalogue and downloads again the next
time it is played. What is being watched now is not removed, so a limit smaller than one movie won't help. What was downloaded in full
doesn't count towards the limit. “Free up” removes everything extra at once.

### Port for incoming connections

Everything works without it, but data is exchanged only with those the server connected to itself. If releases open slowly,
set `DALYCINEMA_TORRENT_PORT` in `.env` (6881, for example), uncomment the line with it in `ports` and forward this
TCP port on the router.

### The engine in a separate container

Rarely needed: for example, to limit memory and network for torrents separately from the site. Two engines in one folder get in each
other's way, so stop the previous one first.

1. `docker compose stop app`
2. Add `COMPOSE_PROFILES=torrents` and `DALYCINEMA_TORRENTS_TOKEN` (`openssl rand -hex 32`) to `.env`.
3. Run `docker compose up -d` again.

The torrent port is now opened on `torrents` and not on `app`; port 8600 must not be opened to the outside. To bring everything back inside,
run the same command with `rm -sf torrents` instead of `stop app`, remove both lines from `.env` and run `up` again.

### Delete a download

“Downloads → … → Delete”, the “Also delete the downloaded files” checkbox. Only the files that this download put there are deleted. Someone else's
download can be deleted together with its files by an administrator. Downloads made before this feature appeared have no checkbox.

## Apps

There is nothing to do. The server learns about new versions on GitHub itself and offers the apps on the `/apps` page: it opens without
signing in, and there are links to it on the sign-in page, in the user menu and in the settings. The server downloads a file when someone asks for it for the first time, checks
its checksum and then serves it from its own disk. The apps talk only to your server and learn about updates through it too.

`/apk`, `/quest`, `/windows` and `/mac` give the latest file straight away: `cinema.example/apk` is easy to type with a remote in Downloader on a TV.
The site will offer the app for iPhone, iPad, Apple TV and Vision Pro itself once it is out in the App Store.

If you don't want the server to contact GitHub, set `DALYCINEMA_RELEASES=off`. If you keep a fork with its own releases, put
`owner/repository` there.

### Problem reports

People can use “Report a problem” in the settings and in the player. You see the messages in Manage → Server → Problems and can open a GitHub
issue from there. If the server has a Sentry project address (`DALYCINEMA_PROBLEMS_DSN`), messages also go there straight from your
server, with names, addresses and titles from your library removed. Put your own project there, or `off` to keep everything on the server. The same
switch for the whole server is in Manage → Settings → General, and each person has their own in the settings.
The General page also lets you send app errors automatically; this is off by default.
Each message carries a random installation number, so the developers can tell servers apart without knowing whose they are. If you want
them to know, turn on “Developers see the server address” on the same page: it is off by default too.

### Your own builds

If you built an app yourself, put it in the `apps` folder inside `DALYCINEMA_DATA_DIR` (for another folder, set `DALYCINEMA_APPS_DIR`). Out of this folder and
the GitHub releases, the site offers whichever is newer.

| File | What it is for | How to build |
| --- | --- | --- |
| `DalyCinema-1.1-202612241830.apk` | phone, tablet and TV with Android 8 | [apps/android](../apps/android/README.md) |
| `DalyCinema-Quest-1.1-202612241830.apk` | Meta Quest 2, 3, 3S and Pro headsets | [apps/android](../apps/android/README.md) |
| `DalyCinema-1.1-202612241830.exe` | Windows 10 | [apps/windows](../apps/windows/README.md) |
| `DalyCinema-1.1-202612241830.dmg` | macOS 15 | [apps/apple](../apps/apple/README.md) |

The name holds the version and the build number, digits only. The site offers the newest one: it looks at the version first (1.10 is newer than 1.9), then at
the build. It doesn't see files with other names, so copy under a temporary name and rename at the end:

```sh
f=DalyCinema-1.1-202612241830.apk
docker compose exec app mkdir -p /data/apps
docker compose cp $f app:/data/apps/$f.part && docker compose exec app mv /data/apps/$f.part /data/apps/$f
```

Nothing needs restarting. What is on the server is shown in “Manage → Server → Status”. Old builds can be deleted.

The Windows app updates itself only if there is a signature next to the file, `<file name>.sig`: base64 of RSA PKCS#1 v1.5 with
SHA-256 over the lines “file name” and “sha256 sum”; the public key is built in at compile time. Android and macOS check the signature of the app itself.

## People

Roles and access are in “Manage → People”. “Access” limits a person to certain libraries and an age: what is hidden from them is not in
the catalogue, nor in search, nor behind a direct link. With an age limit, everything without an age rating is hidden too. The
limits don't apply to administrators.

- **An invite** is a link that lets a person sign in and get roles, libraries, limits and an expiry date at once. It is shown once;
  you can revoke it and limit it by the number of people and by time.
- **Limits** are how many things to watch at once, in what quality, whether transcoding is allowed, how much to request and download, and whether
  a person can save files to their device (not by default).
- **“Block” and the expiry date** take effect at once, including on what is already playing.
- **Watch history** of other people is hidden until it is turned on in the settings. Everyone can see whether their history is open.
- **Reports** come to administrators as a notification and wait in “Manage → People → Reports”. The words that become
  asterisks in room chat are in “Manage → Settings → General”.

The privacy policy and help are open to everyone at `/privacy` and `/support`. `/support` says that reports are answered within a day:
check them in time.

For your own scripts and dashboards an API key is enough: [api.md](api.md).

## Recommendations

They work by themselves: the first suggestions appear once a person watches or rates something or goes through the introduction. With a TMDB key
the server also suggests what you don't have; without one, your own titles and anime.

**Search by description** (“a guy is stranded on Mars and grows potatoes”) and the “Similar mood” shelf need a model that understands meaning.
“Manage → Recommendations → Download … and turn on” downloads 129 MB from Hugging Face, checks it and processes the descriptions: a thousand titles take
a few minutes, and it doesn't disturb playback. While the model is working it takes about 700 MB of memory, when idle nothing. For a server
without internet, put `model.onnx` and `tokenizer.json` in a folder and point `DALYCINEMA_MODELS_DIR` to it.

Everything is computed on your server. TMDB and AniList only learn which titles it asks about, not who watched them.

## Watch together

A room is opened from “…” on a title or from the player; the others join by a link. Pause, seeking and the episode are shared. Every
participant signs in to their own account and must have access to the title. Rooms live in memory: restarting the server closes them.

## Notifications

The server writes about new episodes, requests and problems to the bell on the site. It can send the same to Discord, Telegram
or your own service: “Manage → Settings → Webhooks”. The address must be https and lead to the internet. For a home network and http, for example for
Home Assistant, set `DALYCINEMA_WEBHOOKS_HOME=true`.

Everyone can also get them on their own devices when the site is closed: “Settings → Notifications”. There is nothing to set up on the server,
but the site address must be https and the server must see the internet: the messages are delivered by the browsers' services. Their text is encrypted. On iPhone
and iPad, the site has to be added to the Home Screen first. Don't change `DALYCINEMA_SECRET_KEY`: with a new key everyone has to turn notifications on again.

Only Apple can deliver notifications to the iPhone, iPad and Mac apps, and that needs a paid developer account:

1. On developer.apple.com, under Keys, create a key with Apple Push Notifications service and paste it into “Manage → Settings →
   Notifications” together with the Key ID and Team ID.
2. Turn on Push Notifications for the App ID `rest.daly.cinema`.
3. Build the apps with the notification entitlement. In `apps/apple/project.yml`, add
   `entitlements: { path: iOS/DalyCinema.entitlements, properties: { aps-environment: development } }` to the `DalyCinema-iOS` target, and
   `com.apple.developer.aps-environment: development` to the `entitlements` of the `DalyCinema-macOS` target. For the App Store and TestFlight the value is `production`.

## Backups and updates

Every day the `backup` container puts a database dump in the `backups` volume and keeps it for two weeks. To restore into an empty database:

```bash
gunzip -c dalycinema-2026-12-22.sql.gz | docker compose exec -T db psql -U dalycinema dalycinema
```

The `data` volume holds pictures, subtitles, unfinished downloads and what is being streamed from torrents. There is no need to back it up: the server
will rebuild or download all of it again.

**A backup from the site** is in “Manage → Server → Backup and transfer”: people, watch history, lists, the catalogue and settings, without videos and pictures. The server
makes it by itself once a day and keeps the last seven in `backups` inside the `data` volume; a downloaded copy survives even the loss of the disk.
The file is encrypted with `DALYCINEMA_SECRET_KEY`. To restore, including on a new server with the same key:

```bash
docker compose stop app
docker compose run --rm -v "$PWD:/restore:ro" app dalycinema restore /restore/dalycinema-2026-12-22.dcbackup --replace
docker compose up -d
```

`--replace` erases what is in the database; without it the command refuses to touch one that isn't empty. The file opens with the same server version
or a newer one. People will have to sign in again, and the server will download the pictures again.

**Moving settings** is in the same place, “Download file”: settings, profiles, sources and access presets, without keys and passwords. An upload
first shows what will change.

Keep `DALYCINEMA_SECRET_KEY` together with the database backup: it encrypts the keys and passwords of sources, webhook addresses, the TMDB key
and plugin secrets. If it changes, you will have to enter them again.

### Update the server

The site tells you about a new version: “Manage → Overview”. Repeat the one-command install or, in the folder with `docker-compose.yml`:

```sh
docker compose pull && docker compose up -d
```

Database migrations are applied at startup. They can't be rolled back, so make a copy of the database before updating; the installer
makes one itself, `before-update.sql.gz`.

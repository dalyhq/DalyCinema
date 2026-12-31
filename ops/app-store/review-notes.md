# Заметка для App Review

Блок под чертой — как есть в App Store Connect → App Review Information → **Notes**. Логин и пароль — в
**Sign-In Information**: `appreview` и `DEMO_REVIEW_PASSWORD` из `~/dalycinema-demo/.env` на сервере.
Перед отправкой открыть демо с телефона и проверить вход: спящий демо-сервер — самая частая причина отказа (2.1).

Абзац «Optional server modules» не убирать. Экраны загрузок в приложении есть, на демо их нет, и сказать об этом надо
нам: неописанную функцию, найденную после выпуска, Apple считает скрытой (2.3.1) и снимает приложение.

---

DalyCinema is a client for a self-hosted home video server, similar to Jellyfin or Infuse. The app contains no films, no
store and no links to content. It plays the library kept on a DalyCinema server that the user, or someone they know, runs.

DEMO SERVER
Our public demo server holds short films by Blender Foundation / Blender Studio under CC BY licenses. Attribution is shown
in each film's description.

HOW TO SIGN IN (iPhone, iPad, Mac, Apple TV)
1. On the first screen enter the server address: demo-cinema.daly.rest and tap "Connect".
2. Choose "Name and password" and use the user name and password from Sign-In Information. The account already
   has films in progress, a list, scores and a playlist.
The "Try the demo" button opens the same library as a temporary guest.

WHAT TO TRY
- Home: continue watching "Tears of Steel" or episode 2 of "Caminandes".
- Player: quality, speed, sleep timer, subtitles ("Sintel", "Tears of Steel"), Picture in Picture, AirPlay.
- Picture enhancement: play "Sintel", then player settings > Enhance. It runs on the device, off by default.
- Downloads for offline viewing (iPhone, iPad, Mac): the arrow on a film's page.
- Watch together: open a film, tap the people icon in the player and share the link. Sign in the second device
  with "Try the demo".
- Settings > Account > Delete account removes the account and everything stored for it.

OPTIONAL SERVER MODULES
What a server can do is decided by its owner. Optional modules let the owner add files to their own library from
sources the owner configures, and let viewers request titles. The app shows these screens only when the server has the
module. Server plugins run on the server, never in the app: the app shows their settings as native screens and downloads
no code. On a Mac, a person can let their own server send its searches and plugin web requests through that Mac. This is
the small helper inside the Mac app: off by default, stopped when the app quits. The demo
server has no such modules. The app ships with no sources, addresses or content for them.

DALYHUB
A server can be connected to DalyHub, a self-hosted home hub: people sign in through it, see their friends from it, and a
movie's page can link to its soundtrack in our music app DalyWave. On a Mac both apps then share one helper, hence the app
group. The demo server is not connected to a hub, so these items are absent there.

USER-GENERATED CONTENT
People on the same server can chat and throw stickers, pictures and clips of up to ten seconds while watching together.
The server filters objectionable words. Any message or person can be reported and any person can be blocked (long-press a message, or open a friend's page). Reports go to
the server's administrator; on the demo server that is us, and we act within 24 hours.

PERMISSIONS AND PRIVACY
- Local network: used only to reach a server on the user's own network.
- App Transport Security: only NSAllowsLocalNetworking, because many home servers have no HTTPS certificate. Any server
  on the internet must use HTTPS.
- Settings > Report a problem: the text, an optional screenshot, the app version and the kinds of recent screens go to the
  person's server. It removes names, addresses and titles and passes the report to us through Sentry. App crashes go the
  same way only if the server's administrator turned that on (off by default). The person can turn sending off in Settings.
- No analytics, no ads, no third-party SDKs, no tracking.

The demo server returns to its initial state every night at 03:30 UTC.

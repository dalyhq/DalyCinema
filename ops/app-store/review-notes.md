# Заметка для App Review

Блок под чертой — как есть в App Store Connect → App Review Information → **Notes**. Логин и пароль — в
**Sign-In Information**: `appreview` и `DEMO_REVIEW_PASSWORD` из `~/dalycinema-demo/.env` на сервере.
Перед отправкой открыть демо с телефона и проверить вход: спящий демо-сервер — самая частая причина отказа (2.1).

Абзац «Optional server modules» не убирать. Экраны загрузок в приложении есть, на демо их нет, и сказать об этом надо
нам: неописанную функцию, найденную после выпуска, Apple считает скрытой (2.3.1) и снимает приложение.

---

DalyCinema is a client for a self-hosted home video server, similar to Jellyfin or Infuse. The app contains no
films, no store and no links to content. It plays the video library kept on a DalyCinema server that the user, or
someone they know, runs. Each server has its own accounts.

DEMO SERVER
Our public demo server holds short films by Blender Foundation / Blender Studio, all published under Creative
Commons Attribution licenses (CC BY). Attribution is shown in each film's description.

HOW TO SIGN IN (iPhone, iPad, Mac, Apple TV)
1. On the first screen enter the server address: demo-cinema.daly.rest and tap "Connect".
2. Choose "Name and password" and use the user name and password from Sign-In Information. The account already
   has films in progress, a list, scores and a playlist.
The "Try the demo" button on the first screen is for people without a server of their own: it opens the same library
as a temporary guest.

WHAT TO TRY
- Home: continue watching "Tears of Steel" or episode 2 of "Caminandes".
- Player: quality, speed, sleep timer, subtitles ("Sintel", "Tears of Steel"), Picture in Picture, AirPlay.
- Picture enhancement for animation: play "Sintel", then player settings > Enhance. It runs on the device
  with Metal, the models are inside the app, and nothing is sent anywhere. Off by default.
- Downloads for offline viewing (iPhone, iPad, Mac): the arrow on a film's page.
- Watch together: open a film, tap the people icon in the player and share the link. A second device can
  join: the simplest way to sign it in is "Try the demo".
- Settings > Account > Delete account removes the account and everything stored for it.

OPTIONAL SERVER MODULES
What a server can do is decided by its owner. A server can have optional modules, including one that lets the owner
add files to their own library from sources the owner configures, and one for viewers to request titles. When a server
has such a module, the app shows its screens; when it does not, they are absent. A server can also have plugins: they run
on the server, never in the app, and the app only shows their settings and pages as native screens. The app downloads and
runs no code. On a Mac, a person whose server has the downloads module can let their own server send its searches and its
plugins' web requests through that Mac. This is the small helper inside the Mac app: off by default, turned on only by the
person, stopped when the app quits. The demo server runs without these modules. The app ships with no sources, no
addresses and no content for them.

DALYHUB
A server can be connected to DalyHub, a self-hosted home hub for several services. Then people sign in through it and see
their friends from it, and a movie's page can link to its soundtrack in our music app DalyWave. On a Mac, such a server
uses one shared helper for DalyCinema and DalyWave: that is why the Mac app has an app group. The demo server is not
connected to a hub, so these items are absent there.

USER-GENERATED CONTENT
People on the same server can chat and throw stickers, pictures and clips up to ten seconds long while watching together. Objectionable words are filtered by the server. Any message
or person can be reported and any person can be blocked (long-press a message, or open a friend's page). Reports go to
the server's administrator; on the demo server that is us, and we act within 24 hours.

PERMISSIONS AND PRIVACY
- Local network: used only to reach a server on the user's own network.
- App Transport Security: only local networking is allowed (NSAllowsLocalNetworking), because many home servers have no
  HTTPS certificate. Any server on the internet must use HTTPS, and ours do.
- Settings > Report a problem: the text, a screenshot if the person attached one, the app version and the kinds of recent
  screens go to the server the person uses. That server removes names, addresses and titles from the text and passes it to
  us through Sentry. App crashes go the same way only if the server's administrator has turned that on: it is off by
  default. The person can turn off sending to the developers in Settings, and the administrator for the whole server.
- No analytics, no ads, no third-party SDKs, no tracking.

The demo server returns to its initial state every night at 03:30 UTC.

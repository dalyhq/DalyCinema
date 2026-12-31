# What's new

English · [Русский](CHANGELOG.ru.md) · [Українська](CHANGELOG.uk.md)

## 1.3.1

- **Windows:** in the tray the app takes about 15 MB of memory instead of 200.

## 1.3.0

- **Report a problem** from the site and every app, with a screenshot if you like. The administrator sees the message under
  Manage → Server → Problems. The developers get it without names, addresses or library titles. Each person can turn this off for
  themselves, and the administrator for the whole server.
- App errors and crashes can go to the developers automatically, and so can the server address. Both are off until the administrator
  turns them on.
- **Memes with sound** in shared viewing: put a sound on your own picture, a built-in one or a GIF, add your own videos up to ten seconds
  long, and send short clips from KLIPY. You see the meme on the picture, with its size and turn, before you throw it.
- Menus and notifications stay visible in full screen when you watch together.
- `dalycinema://` links open a title, or start it at the right minute, in every app.
- The server can connect to DalyHub, a home hub for several services: sign-in, friends, a private session and the soundtrack on a movie's
  page. Without DalyHub everything works as before.

## 1.2.0

The first public version.

- The server installs with one command, on Docker, Compose or Dokploy, and tells you itself when a new version is out.
- A first-run setup: administrator account, movie folders, TMDB key. People sign in by name and password or through your own
  OpenID Connect provider.
- The server hands out the apps for Android, Android TV, Meta Quest, Windows and Mac and keeps them up to date itself.
- Dolby Vision profile 5 keeps its true colors when the server changes the quality.

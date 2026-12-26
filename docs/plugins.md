# Plugins

English · [Русский](plugins.ru.md) · [Українська](plugins.uk.md)

A plugin gives the server something it lacks: a source of releases, movie details and ratings, subtitles, shelves on the home
page, items in the “…” menu, a page of its own, a section on a movie page, watch tracking on another site, intro markers,
scheduled jobs, or a reaction to events. It is a single `.wasm` file. The server runs it in a sandbox: no disk, no environment
variables, no direct network access, only the calls listed below. Ready-made examples are in `examples/plugins`.

You don’t need a plugin for a site that serves an ordinary page, RSS or JSON: the rules in “Custom source” are enough.

A plugin you write with this kit is yours: you choose the license for it ([LICENSE.md](../crates/plugin/LICENSE.md)).

## Install

“Manage → Plugins”: from the built-in catalog, as a file from your computer, from an `https://` link, or from someone else’s
catalog. Before installing, you see what the plugin can do, which addresses it will visit and what it needs access to. It is
installed turned off: fill in the settings, press “Test” and turn it on. A source plugin then appears in “Sources” by itself, and
a details provider appears in the provider order.

The DalyCinema catalog is built in and can’t be disconnected: the server reads it straight from the
[DalyCinema-plugins](https://github.com/Dalynkaa/DalyCinema-plugins) repository, which also explains how to submit your own plugin.
You can connect any other catalogs alongside it; a plugin with the same key as one of ours won’t be offered from them. A few plugins
come with the server and need no internet: their files are in the `DALYCINEMA_PLUGINS_DIR` folder, which is `/srv/plugins` in the
ready-made image. For a server without internet, set `DALYCINEMA_PLUGINS_CATALOG=off`.

The plugin’s card tells you about a new version; if it needs new addresses or access, you see them before you agree. Settings
survive an update. With “Update automatically”, the server checks once an hour and installs a new version without asking, but only if
it requests nothing new. A version that fails to start is rolled back at once and is never installed automatically again. Three
previous versions are kept: you can return to any of them from the card.

Install plugins from people you trust. The sandbox keeps a plugin from harming the server, but the plugin sees the secrets in its own
settings and can send them to any of its addresses. The rights to whatever a plugin finds are the server owner’s responsibility.

## Write

You need Rust 1.95 or newer, its WebAssembly target and a folder with the server repository:

```bash
rustup target add wasm32-unknown-unknown
node DalyCinema/tools/plugin.mjs new films      # a films folder with a template that already builds
node DalyCinema/tools/plugin.mjs watch films    # builds, installs on the server and tests on every save
```

`watch` works with `http://localhost:8500`; give another address as the third word. The first time, it shows a link: open it and
confirm the sign-in as an administrator. The key stays in `~/.config/dalycinema`; you can revoke it in “Settings → Devices”.

Without the helper you need `crate-type = ["cdylib"]`, the kit from the `crates/plugin` folder in your dependencies and a profile with
`panic = "abort"` — see the template’s `Cargo.toml`. Here is a whole plugin:

```rust
use dalycinema_plugin::*;

struct Films;
impl Plugin for Films {
    fn about() -> About {
        About::new("films", "Free films", env!("CARGO_PKG_VERSION"))
            .description("Searches films.example")
            .author("Anna")
            .provides(&[Can::Indexer])
            .hosts(&["films.example"])
            .setting(Setting::text("quality", "Quality").default("1080p"))
    }

    fn search(q: Query) -> Result<Vec<Release>> {
        let quality: String = setting("quality")?.unwrap_or_default();
        let page = fetch("https://films.example/search")
            .query("q", format!("{} {quality}", q.words.join(" ")))
            .send()?
            .ok()?;
        let rows = page.select("tr.film", &[("title", "a.name"), ("link", "a.torrent@href"), ("size", "td.size")])?;
        Ok(rows
            .into_iter()
            .map(|r| Release { title: r.text("title"), link: r.get("link"), size_bytes: size(&r.text("size")), ..Release::default() })
            .collect())
    }
}
export_plugin!(Films);
```

Only the description is required; of the other functions, write the ones you named in `provides`.

| `provides` | Functions |
| --- | --- |
| `Can::Indexer` | `search` — releases for a query; `latest` — what’s new (without `search`, the server picks from it by itself); `resolve` — a link or file for a release that had no link in the results; `inspect` — what’s inside, according to its page; `login` — signing in to the site |
| `Can::Metadata` | `find` — whose details these are; `details` — the full details; `images`, `ratings`, `person`, `recommend` — optional |
| `Can::Subtitles` | `find_subtitles` — what is available for this file; `get_subtitles` — the srt, ass or vtt file itself |
| `Can::Shelves` | `shelves` — up to ten shelves of 20 titles each; TMDB or AniList IDs are enough, the server makes the cards; `my_shelves` — one person’s shelves |
| `Can::Actions` | `actions` — what to offer for a title or an episode; `run` — do what was chosen |
| `Can::Pages` | `page` — your own page made of ready blocks |
| `Can::Section` | `section` — a section on the title page, made of the same blocks |
| `Can::Watching` | `watched` — a person started, finished, rated or added something to their list; only with their consent |
| `Can::Markers` | `markers` — where an episode has its opening, credits, recap and preview |
| `Can::Schedule` | `tick` — it’s time for a job declared with `.every(minutes, key, name)` |
| `Can::Events` | `event` — a new episode, a request, a problem: the same things webhooks receive |

And for any plugin, `check_settings`: the server calls it before saving the settings. `Error::at("key", "why")` shows the error right
next to the field.

### What’s inside a release

A name often says nothing about the dub or promises too much. If the site knows more, pass it on and the server will choose better:

- **right in the results** — `Release` has `contents`: `height`, `langs`, `studios`, `subs`, `files`. Fill in what you can see without
  extra requests;
- **on the release page** — the `inspect` function. The server calls it after the search and only for the few best releases, so
  visiting the page is fine here. You have 12 seconds to answer, and the answer is remembered for a long time.

```rust
fn inspect(r: Release) -> Result<Contents> {
    let page = fetch(r.id.unwrap_or_default()).send()?.ok()?;
    let one = |css| -> Result<Vec<String>> { Ok(page.select(css, &[("text", "")])?.iter().map(|x| x.text("text")).collect()) };
    Ok(Contents { studios: one(".voices li")?, subs: one(".subs li")?, ..Contents::default() })
}
```

Write languages any way you like: `ru`, `rus`, “Russian”. From `files` — all the files in the release with their paths and sizes —
the server learns which episodes are there. Leave what you don’t know empty: an empty field doesn’t argue with the name. The real file
still matters more: the server later opens the release and reads the tracks itself.

If the dub still hasn’t turned up, the server searches again: in `words`, the studios the person likes are added to the name, and
`studios` holds them separately, for sites that search by studio in a field of its own.

### Forums and trackers

A site with a sign-in form, search and a table of releases needs no code: sign-in, pages, charset and errors are taken care of, and all
that’s left is to say where things are. `plugin.mjs new films --forum` creates such a plugin, and all of it is one description:

```rust
const SITE: Forum = Forum {
    site: "https://forum.example",
    charset: "windows-1251",
    login: Some(ForumLogin { path: "login", user: "user", password: "pass", fields: &[("go", "Sign in")], ..ForumLogin::EMPTY }),
    search: ForumSearch { path: "find", words: "nm", ..ForumSearch::EMPTY },
    rows: "tr.topic",
    row: ForumRow { title: "a.name", page: "a.name@href", size: "td.size", seeders: "td.up", ..ForumRow::EMPTY },
    empty: "p.none",
    pages: ForumPages::Step { name: "start", first: 0, step: 50 },
    topic: ForumTopic { link: "a.magnet@href", files: "ul.files li", file: "span", file_size: "i", ..ForumTopic::EMPTY },
    ..Forum::EMPTY
};
```

The plugin’s functions only pass the call on: `SITE.login()`, `SITE.check()`, `SITE.search(&q)`, `SITE.latest(page)`, `SITE.resolve(r)`,
`SITE.inspect(r)`.

| What to specify | Where to look |
| --- | --- |
| `site`, `charset` | the forum’s address and the charset of its pages; UTF-8 needs no `charset` |
| `login` | `path` — the page with the form, `user` and `password` — field names, `fields` — the button and checkboxes. Hidden fields and the submit address are taken from the page. `code` — the one-time code field, `wrong` — where the site says why it didn’t let you in. `direct: true` — there is no form, the fields go straight to `path` |
| `signed_out` | something only a guest sees; if not set, the password field |
| `search` | `path`, the field for the name in `words`, the rest in `fields`. `post: true` if the form is sent with POST |
| `latest` | the page with what’s new; if not set, a search without words |
| `rows`, `row` | a table row and the fields inside it. `title` and either `page` or `link` are required; addresses end with `@href` |
| `empty` | what is shown when nothing was found. Without it, empty results can’t be told from changed markup: the plugin will answer with an empty list and leave a line in the log |
| `pages`, `limit` | `Step` — an offset (`first: 0, step: 50`) or a number (`first: 1, step: 1`), `Next("a.next")` — a “next” link. `limit` — how many pages to read, usually 3 |
| `topic` | the release page: `link` — a magnet link or a .torrent file, and for `inspect` — `files`, `studios`, `langs`, `subs` |

- A movie may have several names: the first pages are requested for all of them at once, up to eight, and the following ones while they
  still bring something new, up to 40 requests in total. Results show up after each batch, and duplicates are merged.
- The kit writes words into the address in UTF-8 and windows-1251. Any other charset needs a form search, `post: true`.
- If sign-in is described, `resolve` downloads the .torrent file: when the session ends, the server signs in again.
- The template doesn’t get past an “are you a robot” check; it asks the person to sign in through a browser: add `Login::cookie()` to
  the sign-in methods.
- The description is an ordinary value: `Forum { search: ForumSearch { fields: &[("f", "7")], ..SITE.search }, ..SITE }` searches another
  section.

A working example with a made-up forum is in `examples/plugins/forum`. Run `node examples/plugins/forum/site.mjs`, set
`DALYCINEMA_PLUGINS_HOME=true` for the server and “Home network access” for the plugin. Any name works, the password is `маяк`
(“lighthouse”, typed in Cyrillic); for the name `saito` the site also asks for a code, 1234. Search for `маяк`: you’ll get two pages,
twelve releases. There is nothing to download from them, but the .torrent files are real.

### Details and ratings

A details provider works on a par with TMDB, AniList and TVmaze; the administrator decides who follows whom, and each library has its
own order, separate for details and for images. If a library has none set, the plugin is asked as soon as it is turned on. Each
field of a title is taken from the first provider that knows it, the next ones fill in the rest, and each field shows where it came
from. So return what you know for sure and leave the unknown empty. An update never touches a person’s edits.

- `find` receives the name, the year and the IDs in other databases (`tmdb`, `imdb`, `anilist`, `tvmaze`). If your database knows such
  an ID, return it in `ids`: a matching ID settles it at once. Without one, the server compares the name and year and drops anything
  doubtful.
- `details` — the description, people, seasons, episodes. Give images as addresses; the server downloads them, and only from addresses
  in `hosts`. Trailers are YouTube links or video IDs; the server skips any others.
- `images` — posters, backdrops and logos to choose from: the server takes the best one for the language, and the title editor shows them
  all.
- `ratings` — ratings from other places: “7.9 out of 10, 1200 votes”. You are also asked about titles you didn’t describe, by their IDs.
- `.link("https://films.example/{id}")` in the plugin’s description adds an “open at the provider” link to the title page, and
  `.license(…)` states the terms the data comes under.

### Menu and your own page

`actions` is asked when someone opens “…”, and gets no more than two seconds: no network and no long work. An item’s icon is one of these
names: `refresh`, `link`, `download`, `star`, `bell`, `trash`. `run` returns what to tell the person, and a link if needed.
`.roles(&["admin"])` limits who sees the items.

A page is put together from blocks: heading, text, numbers, table, list, titles, form, button, chart, image, progress bar, tabs, search
and paging. The site and the apps draw them, so the page looks native on any screen, and there is never any HTML or scripts in it.
`path` is the place inside the page, `form` the fields of a submitted form, `q` what was searched for in `Search`, `page` the number from
`Pager`. The door to it is `.page("Diary", Audience::Everyone)`.

- A list row can have up to three buttons (`buttons`): each sends an empty form to its `path`, and `confirm` asks first.
- `refresh: Some(10)` rereads the page by itself while someone is looking at it and typing nothing in it; no more often than every
  five seconds.
- An image is given as an address from `hosts`: the server downloads it, and the browser never visits the other site.
- A page that was opened before is shown at once the next time, and the fresh one follows.
- The apps draw all the same things; on a TV, instead of forms there is a hint to fill them in on a phone or on the site.

`section` answers with the same blocks for one title, up to twelve and within five seconds. The page doesn’t wait for the section;
if there is nothing to say, return empty `blocks` and there will be no section.

### To each their own

A setting with `.personal()` is filled in by each person in “Settings → Plugins”: `setting("key")` returns their value, and if there is
none, what the administrator set, or `default`. Secrets can be personal too.

A source built for contract 1 or 2 had no way to call anything personal, so the server decides for it: secrets, name and User-Agent
fields, their shared `when` condition and everything that depends on it are personal. The other settings stay with the administrator.
There is no need to update such a plugin.

A person can also install a plugin just for themselves — from the catalog, in the same “Settings → Plugins”. What is offered is what
works for one person: `indexer`, `subtitles`, `shelves`, `actions`, `pages`, `watching`, `section`. All the settings and the sign-in then
become personal, and scheduled calls run on behalf of the owner. The plugin needs nothing special for this.

`my_get` and `my_set` are memory about a person, up to 256 KB. `common_get` and `common_set` are shared memory, whatever is connected:
nothing personal belongs there. When a person or a plugin is deleted, the personal data goes with them. Calls without a person —
schedule, events — don’t see personal data.

### Watching

`watched` arrives when a person started something (`Started`), finished it (`Finished`), rated it (`Rated`, `Unrated`), added it to their
list or removed it (`Listed`, `Unlisted`). Until the person allows it, the plugin learns nothing; past history never arrives.

If you return an error, the server retries in a minute, five, half an hour and then less and less often, six times in all, and in order:
the next event waits for the previous one. A retry has the same `id`: remember it or pass it to the site so nothing is marked twice. A
request to sign in and an offline agent don’t use up attempts. A complete example is in `examples/plugins/diary`.

### Automatic subtitles

If a person has chosen a subtitle language and there are none, the server asks the plugins while the movie is already playing and
connects what it finds to the player. Only sure matches are taken: `exact: true` — made for this file, `confidence` of 0.8 or more, or the
same release name. The rest waits in the list, where the person chooses for themselves.

### Shelves

`place` — where to show it: `home`, `movies`, `series`, `anime`; empty means everywhere the content fits. `order` — the lower it is, the
higher the shelf among plugin shelves. A title’s `note` is the caption under its card: “More like ‘Lighthouse’”. `my_shelves` is called on
behalf of a person, with their sign-in and memory; other plugins have the same shelves for everyone.

### How a plugin looks

```rust
About::new("films", "Free films", env!("CARGO_PKG_VERSION"))
    .icon(include_bytes!("icon.svg"))
    .screenshot(include_bytes!("shot.png"))
    .homepage("https://films.example").source("https://git.example/films").support("https://git.example/films/issues")
    .categories(&["Sources"]).changelog("- search by year").readme(include_str!("../README.md"))
```

The icon is a square SVG, PNG or WebP up to 64 KB. It is visible wherever the plugin shows itself: next to a source, in the schedule, next
to a rating, in a menu, often at 24 points and on a dark background. A flat tile with one simple sign is enough. From an SVG the
server keeps only shapes, gradients and masks: scripts, styles, fonts and external links are dropped. Up to four screenshots, PNG, JPEG or
WebP, up to 300 KB each.

### What the server provides

- **Network.** `fetch(address)` and `post(address)`, then `.query`, `.header`, `.form`, `.send_json`, and finally `.send`, `.text`, `.json`
  or `.bytes`. Text arrives in UTF-8, whatever the site’s charset; `.charset("windows-1251")` sends a form to an old site.
  The server keeps the cookies itself, separately for each plugin and each account; the plugin doesn’t see them.
- **Several at once.** `fetch_all(vec![…])` sends requests together. Those to different sites go out at the same time, those to one site
  with polite pauses; one failing doesn’t affect the others.
- **Remember an answer.** `.cache(Duration::from_secs(3600))`, and the server answers the same request itself, for up to a day. Only GET and
  only successful answers. Cache reference data and details, but not release searches: the server remembers those itself.
- **Reading pages.** `page.select(row, fields)`: `a.name` — text, `a.name@href` — an attribute, `@data-id` — an attribute of the row
  itself. Links become absolute. For RSS and XML there is `select_xml` with tag names: `enclosure@url`, `attr[name=seeders]@value`.
- **Settings.** `setting("key")` — the value the administrator entered, or `default`. Declare passwords and keys with
  `Setting::secret`: the server encrypts them in the database and masks them with dots in the log and in errors.
  Besides strings, numbers and switches, there is a choice from a list, including several at once, a list of strings and long text;
  `.group("More")` adds a subheading, `.when("key", value)` hides a field until it is needed.
- **Catalog.** `titles("lighthouse")` and `title(id)` — names, years and database IDs, if the description has `.access(&[Access::Titles])`.
  There are no people or viewing history there.
- **Memory.** `store_get` and `store_set`, up to 1 MB per plugin, separate for each account. Every call starts from a clean slate, so
  static variables remember nothing between calls.
- **Log.** `log(Level::Info, …)`, visible on the plugin’s page, the last 200 lines. A panic gets there by itself.

### Signing in to a site

The plugin lists the methods the site understands; the fields, storage, renewal and errors are the server’s job. A person
chooses the one they like in “Settings → Plugins”, the administrator does it on the plugin’s card.

```rust
.login(Login::password())                                  // name and password, the sign-in is in the `login` function
.login(Login::cookie())                                    // cookies from a browser and, if needed, the User-Agent
.login(Login::token("Key from your profile").header("X-Api-Key")) // a key; without `.header` — `Authorization: Bearer`
.login(Login::oauth("https://films.example/authorize", "https://films.example/token").client("client-id"))
.login(Login::none())                                      // lets you in without signing in too
```

The server puts the cookies, key or token into requests itself, and the plugin doesn’t see them. The key goes to the first address in
`hosts`; if you need others, use `.hosts(&[…])`. `.query("apikey")` puts it in the address, `.prefix("Token")` replaces `Bearer`,
`.note("…")` tells people where to get it.

**Name and password.** `login` gets them through `account()`; other functions can’t see them. The server remembers the cookies received at
sign-in. If the site wants a one-time code, return `Error::code`, and the call is repeated with what the person enters:

```rust
fn login() -> Result<()> {
    let me = account()?;
    let mut form = vec![("user", me.login.as_str()), ("pass", me.password.as_str())];
    if let Some(code) = &me.code {
        form.push(("code", code));
    }
    let page = post("https://films.example/login").form(&form).send()?.ok()?;
    if page.has("input[name=code]")? {
        return Err(Error::code("The code from the site’s app"));
    }
    if page.has(".wrong")? { Err(Error::new("Wrong name or password")) } else { Ok(()) }
}
```

**OAuth 2.** The server does it all: PKCE, `state`, exchanging the code, refreshing and revoking the token. Put a public client ID in
`.client(…)`: then the administrator has nothing to enter. Without it, the administrator is asked for the ID and secret, and the callback
address for registration is shown next to them; never put the secret in the plugin. Optional: `.scopes(&[…])`, `.revoke(address)`,
`.param(name, value)`, `.token_field("…")` if the token has a different name in the answer. `.device(address)` turns on sign-in with a
code from the screen: TVs need it, and so do sites that don’t allow the callback address. For a ready project run
`plugin.mjs new films --oauth`; a working example together with a small site is in `examples/plugins/club`.

**Whose sign-in.** Usually there is a shared administrator’s account, and anyone can connect their own. `.own_accounts()` — only their own:
this is what marks and lists need. `.shared_account()` — only the shared one. The server decides on whose behalf a call runs;
`account()?.own` tells you the sign-in is personal. Each account has its own `store_get` memory, so one person’s results never reach
another.

The sign-in is tested by `check_settings`: it is called right after connecting. If the site doesn’t let you in, return `Error::login()`;
with `.ok()`, 401 and 403 answers turn into this error by themselves. With a password, the server calls `login` and repeats the call once;
it refreshes a token; in other cases it asks the person to sign in again. After two failures in a row, the next attempt is in half an
hour, so that the site doesn’t block the account. A file given only to signed-in users is better returned through `resolve`: the
server downloads a link from `link` with the plugin’s cookies, but won’t sign in again for it.

The server doesn’t bypass “are you a robot” checks: a person passes one in a browser and brings the cookies, so such a site needs
`Login::cookie()`. These cookies are often tied to the browser and the home address: for the first there is the User-Agent field, for the
second, the agent.

#### Moving to the new sign-in

Existing plugins work as they are. To give people their own accounts:

1. Instead of `Setting::text("login", …)` and `Setting::secret("password", …)`, write `.login(Login::password())`, and in `login`
   use `account()?` instead of `setting(…)`.
2. Instead of a secret setting with cookies — `.login(Login::cookie())`, with a key — `.login(Login::token("…"))`. Remove the header
   you used to set yourself.
3. Move shared data to `common_get` and `common_set`: `store_get` is now separate for each account.
4. Build again. The server doesn’t carry over what was entered the old way: the administrator connects the shared account once.

## Is it fast

The server keeps the plugin compiled, so the call itself costs a couple of milliseconds; the rest is the plugin’s network. Releases are
shown as they arrive: a slow source holds nobody up, but its rows are seen last.

- Don’t fetch a page for every result in `search`: that’s what `inspect` is for, and it is asked about only a few. Put what the results
  have into `Release` and leave `link` empty: when a release is chosen, the server asks `resolve`.
- If there are several pages, call `found(&releases)` after each one: the person sees them at once, without waiting for the search to end.
  Still return everything from `search`; what was already shown won’t appear twice.
- When you can’t do without several pages, use `fetch_all`, not a loop.
- The server adjusts the pause between requests itself: it starts at 0.3 seconds, cuts it to 0.15 for a calm site, and doubles it after a
  429 or 503 answer. Don’t add pauses of your own.
- The server gets the best of the releases found in advance, so `resolve` is called even before the person chooses anything.
- Don’t search for the same thing twice: for the next few minutes the server answers a repeated search itself, without calling the plugin.

## Test

The logic is tested with plain `cargo test`: you need neither a server nor WebAssembly for it.

```rust
#[test]
fn finds_films() {
    let host = testing::Host::new()
        .page("https://films.example/search", "<tr class=film>…</tr>")
        .setting("quality", "720p");
    let found = host.run(|| Films::search(Query { words: vec!["lighthouse".into()], ..Query::default() })).unwrap();
    assert!(found.is_empty() && host.asked()[0].url.contains("720p"));
}
```

Sign-in is tested the same way: `.password("mira", "secret")` and `host.login::<Films>(Some("123456"))` go through it, one-time code
included, and `.signed::<Films>(LoginKind::Token, "key")` puts the key into requests — you can see it in `host.asked()`.

To build the file, run `node DalyCinema/tools/plugin.mjs build films` or, which is the same:

```bash
cargo build --release --target wasm32-unknown-unknown
# target/wasm32-unknown-unknown/release/films.wasm
```

Then press “Test” on the plugin’s page: the server calls everything the plugin can do and shows the answer or the error. The “Abilities”
tab shows each of them separately: when it was called, how long it took, how it ended, and a “Try” button. For a source, there is also a
search by name: you see every request to the site, how long it waited, what was found, and what the server dropped and why. You don’t
need to turn the plugin on for this. Look for details in the log, in the same place. The server agrees to install from an http link or
from the home network only with `DALYCINEMA_PLUGINS_HOME=true`.

## When the site has changed

Sometimes a source answers without errors but no longer finds anything: the site has changed its markup. The server remembers the last
queries the source answered with releases. After three empty answers in a row it repeats them; if those are empty too, the administrator
gets a notification, or the owner if the plugin is personal. As soon as the source finds something again, the mark goes away by itself.

To make the cause clear at once, tell “there is nothing” from “I didn’t recognize the page”: if there are neither rows nor a “not found”
message, return `fail("…")`.

## Catalog

A JSON file on any https site. File addresses can be relative to the catalog itself:

```json
{
  "name": "Anna’s plugins",
  "plugins": [
    {
      "key": "films",
      "name": "Free films",
      "description": "Searches films.example",
      "author": "Anna",
      "icon": "films.svg",
      "categories": ["Sources"],
      "changelog": "- search by year",
      "versions": [
        { "version": "1.1.0", "url": "films-1.1.0.wasm", "sha256": "…64 characters…", "size": 312000, "date": "2026-12-22" },
        { "version": "1.0.0", "url": "films-1.0.0.wasm", "sha256": "…64 characters…" }
      ]
    }
  ]
}
```

The checksum is `shasum -a 256 films.wasm`; if it doesn’t match, the server won’t install the file. `key` and `versions` are required, the
rest makes the card nicer: `screenshots`, `links`, `readme`, `license`, `provides`, `hosts` and `access` are understood too. The server
takes in the catalog’s images, so visitors’ browsers never go to the other site. The newest version is offered. A catalog is reread no
more than once an hour. If the same `key` is in two catalogs, the newer version is offered, so don’t connect catalogs you don’t trust:
next to the version it says where it comes from.

## Through the home agent

If a site answers only to a home address, the administrator turns on “Through the home agent” on the plugin’s card. Then all of the
plugin’s requests go out from the home computer — `fetch`, `post`, sign-in — and so does the .torrent file behind its link. The server
gets images and video itself.

The plugin doesn’t need to know about this: the contract is the same and nothing has to be rebuilt. The server still keeps the cookies,
the `hosts` list and the limits below are the same, but the agent checks them too. One thing changes — there is one more reason for a
failure:

- If the agent is offline, the call ends with an error at once, even if the plugin swallowed it and returned an empty list. This doesn’t
  count as the plugin’s failure: it isn’t paused, and its last error doesn’t change.
- The server doesn’t replace the agent with a direct request.

A person can have their own computer too (“Settings → Devices → My computers”). The plugin’s requests on their behalf go through it, and there is no
home network there, even if it is open to the plugin. More in [architecture.md](architecture.md#домашний-агент) (in Russian).

For such a plugin, “Home network access” opens the network where the agent is, not the server. Two permissions are needed: this
switch and `--home-network` on the agent itself (`--this-computer` for services on the same computer).

## Limits and security

| What | How much |
| --- | --- |
| Plugin file | 20 MB |
| Memory | 64 MB |
| Call time | 30 seconds including the network |
| Network requests | 100 per call, up to 8 at once, to one site every 0.15–5 seconds, depending on what it tolerates |
| Site’s answer | 16 MB |
| JSON one way | 4 MB; files travel separately and don’t count |
| At the same time | 6 calls of one plugin, 24 of all together |
| Stored memory | 1 MB in the database, 256 KB about each person, 16 MB of remembered site answers |
| Page | 100 blocks, 500 rows in a table or list, 8 tabs; a section on a title page — 12 blocks |
| Schedule | no more often than every five minutes, up to 10 jobs |
| Log | 50 lines per call |

- A plugin visits only addresses in `hosts`: `example.org`, `*.example.org` (this one doesn’t include `example.org` itself). Without a
  port, that means 80 and 443; any other port is written explicitly: `example.org:8080`. Redirects are checked the same way.
- The home network is closed, even if a name leads there through DNS. The administrator opens it, for each plugin separately.
- A crash, an endless loop, a panic or too much memory is an error of that one call. After five failures in a row the plugin is paused:
  for a minute, then five, then half an hour at a time. A test and new settings end the pause; it doesn’t affect events or actions a
  person pressed.
- When whoever was waiting for the answer leaves, the call is cut off together with its network requests. The same happens when the server
  stops.
- Shelves don’t get around access: a person sees on them only what is already open to them.
- The plugin’s file, settings and memory are in the database and go into its backup. Secrets and cookies are encrypted with the
  `DALYCINEMA_SECRET_KEY` key: if it changes, they have to be entered again.

## Contract

The plugin and the server talk through the module’s memory. The contract version is built into the kit (`dalycinema_plugin::ABI`) and is
now 4, the one that added `found`. Plugins built for contracts 1–3 work without rebuilding. If a new build complains about missing
fields in `Shelf {…}` or `Page {…}`, add `..Shelf::default()` or `..Page::default()`; the server won’t run a version it doesn’t know and will tell you what to
update. The exact exchange format is in `crates/plugin/src/wire.rs`: with it you can write a plugin in another language, as long as it
compiles to WebAssembly without WASI.

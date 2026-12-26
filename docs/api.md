# API for your own programs

English · [Русский](api.ru.md) · [Українська](api.uk.md)

Dashboards, scripts and home automation talk to the server with a key. An administrator creates it in Manage → Server → API keys.
The key is shown only once; the server stores just its hash.

```bash
curl -H "Authorization: Bearer dck_…" 'https://cinema.example.com/api/titles?limit=5'
```

The key is accepted only in this header: in the address it would end up in other people's logs.

## What a key can do

Each scope includes the ones above it.

| Scope | What it opens |
| --- | --- |
| `read` | catalog, search, images, calendar, downloads; overview, libraries, jobs and schedule |
| `library` | scanning libraries, metadata and unmatched files, releases, downloads, following, answering requests |
| `admin` | people, invites, sources, webhooks, settings, logs, backup |

The exact list is the `OPEN` table in `crates/server/src/routes/keys.rs`. Everything else is closed to a key (403): watching video,
personal data (`/api/me`, lists, history), appointing administrators, creating keys, installing plugins, downloading a backup.

A key acts on behalf of the person who created it and stops working if that person is no longer an administrator. It sees the whole
catalog. What is done with a key is recorded in the log under the key's name.

## Responses

JSON, field names in camelCase, empty values as `null`, time in ISO 8601 UTC, durations in milliseconds (`…Ms`).
All shapes are described in `apps/web/app/api/types.ts`. The `Accept-Language` header sets the language of texts: `ru`, `en`, `uk` or any other
from the `locales` folder. Without it the texts are in Russian; if the language is unknown, in English.

An error is always `{ "error": { "code": "…", "message": "…" } }`: `code` is for the program, `message` is for a person. A field error
also has `field`.

| Status | When |
| --- | --- |
| 400 | bad request; `field` tells you what to fix |
| 401 | there is no key, it was deleted, or its creator is no longer an administrator |
| 403 | the route is closed to this scope |
| 404 | no such thing |
| 409 | not possible right now: `code` says why |
| 429 | too many requests, wait a little |

## Without a key

No key is needed for the apps stored on the server: `GET /api/apps` returns the latest versions, `GET /api/apps/{file}` the file itself,
with resumable download. The short addresses `/apk`, `/quest`, `/windows` and `/mac` redirect to the latest file.

## Examples

```bash
api() { curl -sS -H "Authorization: Bearer $DALYCINEMA_KEY" -H 'Content-Type: application/json' "$@"; }

# Who is watching now (read)
api https://cinema.example.com/api/admin/overview | jq '.playing[] | {who: .user.name, title, video}'

# Scan the folders after copying files (library)
api -X POST https://cinema.example.com/api/admin/libraries/<id>/scan

# An invite for a guest for a week (admin); the link is in the url field
api https://cinema.example.com/api/admin/invites -d '{"name":"Guest","roles":["viewer"],"accessDays":7,"uses":1,"expiresInDays":2}'

# A backup before an update (admin)
api -X POST https://cinema.example.com/api/admin/backup
```

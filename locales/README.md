# Languages / Языки

Every language is a folder here. Add a folder, and the website, the server and the apps speak it: no code to change.

| File | What it translates |
| --- | --- |
| `site.json` | the website |
| `admin.json` | the admin pages of the website |
| `apps.json` | all the apps: iPhone, iPad, Mac, Apple TV, Android, Windows |
| `server.json` | shelf names, notifications, genres and countries that come from the server |
| `phrases.json` | the server's error messages, reasons and task names |

## Add a language

1. Copy `en` to a folder named after the language code: `pl`, `de`, `pt-BR`.
2. Translate the values. Leave the keys as they are, even in `apps.json`
   and `phrases.json`, where a key is the original Russian phrase.
3. Check it: `make languages`. It needs [Bun](https://bun.sh) and Python 3, nothing else.
4. Open a pull request. Say in it whether you are a native speaker.

You don't have to translate everything at once: delete the lines you haven't got to, and they are shown in English.
A good order is `site.json`, `apps.json`, `server.json`, `phrases.json`, `admin.json`.

## Rules

- Keep the placeholders: `{name}`, `{n}`, and `%@` in `apps.json`. If the order changes in `apps.json`, number them:
  `%2$@ … %1$@`. `%%` is a percent sign.
- In `phrases.json` a placeholder is `{}`. If the order changes, number them: `{2} … {1}`.
- Plural forms are separated by `|`. Write as many as your language has for whole numbers, in the order *one, two, few, many,
  other*: English has two (`episode | episodes`), Polish three (`odcinek | odcinki | odcinków`), Japanese one.
- Keep it short: most phrases are buttons and labels on a phone screen.
- Fixing a phrase in an existing language is just as welcome.

To see your language, run `make web` for the website and `make apple` for the apps, then pick the language in the website's
settings or in the settings of your device.

## По-русски

Язык — это папка: скопируйте `en`, назовите кодом языка, переведите значения, проверьте `make languages` и пришлите запрос на
слияние. Чего нет — покажется по-английски. Русский — основной: новая фраза в коде сразу получает `ru`, `en` и `uk`.

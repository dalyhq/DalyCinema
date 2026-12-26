# DalyCinema для Android

Одно приложение на телефон, планшет и телевизор: Kotlin и Jetpack Compose, видео — Media3. Android 8 и новее.
Вариант `quest` — то же приложение для шлема Meta Quest 3 и 3S, 2 и Pro на Horizon OS 69 и новее, с кинозалом.

```bash
./gradlew :core:test            # логика
./gradlew :app:assembleHandsetDebug  # телефон, планшет, телевизор: app/build/outputs/apk/handset/debug
./gradlew :app:assembleQuestDebug    # шлем: app/build/outputs/apk/quest/debug
```

Нужны JDK 21 и Android SDK (`local.properties` → `sdk.dir`). Номер сборки — `-Pdc.build=N`, демо-сервер на экране подключения — `-Pdc.demo=https://…`.
`-Pdc.trial` подписывает выпускную сборку отладочным ключом: её ставят поверх отладочной, чтобы проверить то, что сжал R8. Приёмник проверок кинозала в ней есть, в раздаваемой — нет.
Перед раздачей сборки для шлема открыть в ней кинозал обязательно: R8 умеет ломать то, что в отладочной работает (`app/quest-rules.pro`).

## Где что лежит

- `core` — модели договора (`apps/web/app/api/types.ts`), сеть, разбор субтитров, «Смотреть вместе», отбор каталога, слова. Чистая JVM, без Android, покрыто тестами.
- `app/…/app` — состояние: `AppModel` (сервер, вход, человек, действия с тайтлами), `Route`, `Inbox`, `Loader`, `Vault`.
- `app/…/ui` — экраны и общие детали. Повторяет `apps/apple/Shared/UI`: поведение, тексты и порядок те же.
- `app/…/player` — плеер.
  - «Улучшение» (`docs/upscale.md`): `core/Upscale.kt` — разбор сети, размеры и выбор сети по силам, `core/UpscaleShaders.kt` — слои сети шейдерами OpenGL ES 3;
    `Enhancer` решает, кто пишет в окно — декодер или сеть, `Engine` держит свой поток видеоядра, `Painter` проходит слои, `Window` показывает кадр.
    С Android 13 кадр уходит своим слоем с подписанным цветом: окно OpenGL система показывает с другой гаммой, тени темнеют.
    Сети при сборке берутся из `apps/web/public/upscale`, второй копии в репозитории нет.
- `app/src/quest/…/hall` — кинозал шлема: `CinemaActivity` — сцена, слои и переход туда и обратно, `Hall` — выбор и что открыто, `HallInput` — руки и контроллеры,
  `HallPanels` — пульт, панель справа и реплики. Расчёты — `core/Hall.kt`. `Metrics.quest` — мы в шлеме: цели крупнее, под лучом подсветка.
- `phrases/` — новые фразы со всеми переводами: оттуда их переносят в `locales`.
- `scripts/icons.mjs` — значки Phosphor из набора сайта: новый добавить в список и запустить `bun scripts/icons.mjs`; `Ic.kt` и `ic_*.xml` не править руками.

## Как писать экраны

- **Телефон, планшет, телевизор — один код.** Различия: `Metrics.tv` (пульт) и `LocalSpace.current` — ширина места под экран: `compact` — уже 600 dp, `low` — низкий.
  Ширину устройства не спрашивать: у планшета есть боковая полоса, окно бывает в половину экрана. Всё проверяется стоя и лёжа.
- **Экран** — `Screen("Имя") { item { … } }`: заголовок, стрелка «назад», поля, обновление потянув. Строки настроек и текст — с `column = Metrics.column`. Поля экрана — `Metrics.pad`.
- **Нажимается только через `Press`** и то, что на нём стоит (`PlayButton`, `GhostButton`, `TextButton`, `SignButton`, `FormRow`, `Toggle`, `Pick`, `PosterCard`, `MediaCard`): там фокус пульта,
  подсветка и подпись для чтения с экрана. На телевизоре всё обязано доставаться пультом, а первый фокус — стоять на главном.
- Лист или окно — `Panel`, меню — `Menu` (рядом с кнопкой, внутри одного `Box`), вопрос перед необратимым — `Ask`. Не брать диалоги и кнопки Material.
- Текст — `Txt(текст, размер, вес, color = Color.text1…text4)`, значок — `Sign(Ic.имя)`. Янтарь — только главное действие, прогресс и активный выбор. Никаких градиентов, кроме затемнения кадра (`Scrim`).
- Картинки — `Picture(путь, ширина)`, человек — `Avatar`.
- **Модель экрана** — обычный класс с `mutableStateOf`; берётся через `val model = keep { HomeModel() }` и живёт, пока экран в стеке: вернулись назад — ничего не грузится заново.
  Один ответ — `Loader<T>` и `Loadable`. Повторная загрузка после перемен — `LaunchedEffect(app.revision)`.
- Действие, которое нельзя бросить с уходом с экрана, — `app.go { … }`. Ошибку показывает `app.handle(e)`.
- **Слова.** Русская фраза пишется прямо в коде: `L("Осталось %@", x)`, `count(n, "серия", "серии", "серий")`; имена людей, тайтлов и серверов не оборачиваются.
  Словарь — `locales/<язык>/apps.json`, общий с iPhone и Mac: сначала искать там готовую фразу, она почти всегда есть. Проверка — `python3 apps/apple/scripts/words.py`.

## Без экрана

- **Загрузки** — `app/Downloads.kt`: очередь, файлы в `noBackupFilesDir/offline/<человек>/<видео>` и место остановки. Качает само приложение, `DownloadWorker` (WorkManager, служба `dataSync`)
  не даёт ему уснуть и поднимает снова. Докачка — `core/Fetch.kt` (`Range` + `If-Range`), решения без сети и диска — `core/Offline.kt`.
  Плееру: `open(запрос)` — готовый сеанс с адресами `file:`, `read(адрес)` — субтитры и кадры с диска, `watched(сеанс, место, состояние)` — запомнить место.
- **Настройки общие для всех устройств** — `core/Changes.kt`: выбор виден сразу, а без связи ждёт её в очереди до перезапуска (`OwnSettings`), чужие перемены приходят по `/api/me/changes` (`ChangeLink`), пока приложение на экране.
  Подставляет их `AppModel`, открытый плеер подхватывает в `PlayerModel.keepUp`. На самом устройстве остаётся только предел улучшения — `UpscaleLimits`.
- **Уведомления** — `app/DevicePush.kt`: Firebase нет, сервер у каждого свой, поэтому раз в 15 минут `NoticeWorker` спрашивает `/api/notifications`. Что показать, решает `core/Notify.kt`.
- **Обновление** — `app/AppUpdate.kt`: раз в шесть часов тихо спрашивает свой сервер (`/api/apps`), новая версия — строка в «Настройках» и точка у их значка. Скачанное сверяет (`core/Updates.kt`): размер, сумма, имя пакета,
  номер сборки, подпись; ставит система. Поставленное из Google Play и магазина Meta не проверяется, отладочная сборка — только с `-e update on`.
- Сервер и вход для такой работы — `AppModel.stored()`; `app.front.on` — на экране ли приложение.

## Проверка

`bun tools/mock.mjs` — сервер с вымышленными тайтлами. `scripts/droid.py` собирает, ставит на эмулятор (`dc_phone`, `dc_tablet`, `dc_tv`), проходит по шагам и снимает экран; справка — без аргументов:

```bash
scripts/droid.py build
scripts/droid.py phone open=title:saito shot:title scroll:Похожее shot:more
scripts/droid.py tablet tab=list turn:up shot:list
scripts/droid.py tv open=screen:settings key:DPAD_DOWN,2 key:DPAD_CENTER shot:settings
scripts/droid.py phone open=screen:push allow:on close poll shade shot:news
scripts/droid.py phone nets                       # сети улучшения: сверка с эталоном и мс на кадр
```

Кинозал проверяют на шлеме по кабелю. Фильм открывает `-e open play:…`, дальше залом управляет отладочный приёмник — то же, что сделали бы кнопки:

```bash
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do open          # из окна в зал; play:<id тайтла> открывает фильм в окне
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do side:Room      # панели: Tracks, Episodes, Together, Player, Room
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do room:hall      # mine, hall, dark; ещё dim:0.7, curved:1, lying, words:1.4
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do screen:3.4,3.6,0,2    # ширина, расстояние, вбок, вверх
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do form:flat,beside,1    # форма, глаза, сжатие вдвое
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do act:Return     # любое действие HallAct
adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do tell           # что сейчас: в журнал с меткой DalyCinema
```

`adb exec-out screencap -p` снимает оба глаза. Лежащий шлем спит: разбудить — `am broadcast -a com.oculus.vrpowermanager.prox_close`,
вернуть датчик — `am broadcast -a com.oculus.vrpowermanager.automation_disable`.

Отладочная сборка понимает `-e server`, `-e token`, `-e update on|off`, `-e lang ru|en|uk|auto`, `-e tab home|library|movies|series|anime|list|downloads|friends|requests|search|settings`,
`-e q текст` для поиска и `-e open …`: `title:`, `missing:`, `person:`, `explore:`, `collection:`, `saga:`, `plugin:`, `account:`, `friend:` с id, `settings:watching|sound|devices|account|blocked`, `screen:` и имя,
`play:тайтл/серия`, `room:тайтл`, `join:комната`, `recap:год`. Полный список — `MainActivity`.

# Командная строка, файл настроек и папки

[English](command-line.md) · **Русский**

`wallkiln --help` перечисляет команды, `wallkiln <команда> --help` объясняет одну.

## Команды

| Команда | Что делает |
| --- | --- |
| `wallkiln gui` | Открывает окно. `--minimized` запускает свёрнутым, `--restore` снова применяет последние обои |
| `wallkiln tray` | Только значок в трее |
| `wallkiln run <папка или видео>` | Применяет обои. `--screen <n>` для одного экрана, счёт с 0, вместе с `--part <n>` для части разделённого, счёт с 1, `--span` для одних обоев на все экраны вместе |
| `wallkiln run <папка> --allow-internet` | Windows: с этого момента странице можно в интернет |
| `wallkiln pause`, `wallkiln resume` | Ставит все обои на паузу и снимает с неё. `pause --toggle` делает то или другое, для сочетания клавиш |
| `wallkiln mute`, `wallkiln unmute` | Выключает и включает звук обоев. `mute --toggle` для сочетания клавиш |
| `wallkiln split <сетка>` | Делит экран на части со своими обоями: `2x1`, `1x2`, `3x1`, `1x3`, `2x2` (колонки x ряды), а `1x1` снова делает его целым. `--screen <n>`, без него первый. Только Plasma |
| `wallkiln stop` | Снимает обои и возвращает то, что было на рабочем столе до них. `--screen <n>` для одного экрана |
| `wallkiln current` | Говорит, какие обои на каком экране, экраны считаются с 0. `--json` для скриптов |
| `wallkiln property get <обои> [имя]` | Печатает настройку обоев или все сразу в JSON. Обои: их папка, имя или название в библиотеке |
| `wallkiln property set <обои> <имя> <значение>` | Меняет настройку: `true` или `false`, число, цвет (`#ff8800`), вариант, текст или путь к файлу. Обои на рабочем столе берут его сразу; сцена рендерится заново |
| `wallkiln profile [имя]` | Возвращает профиль, сохранённый в окне (**Экраны**): какие обои были на каком экране. Без имени перечисляет их |
| `wallkiln next` | Показывает следующие обои [плейлиста](guide.ru.md#плейлист). `--screen <n>` для одного экрана |
| `wallkiln playlist <название>` | Берёт этот [плейлист](guide.ru.md#несколько-плейлистов-и-расписание) и показывает его; `main` — основной без названия. `--screen <n>` для одного экрана. Без названия показывает список |
| `wallkiln add <файл или папка>` | Импортирует в библиотеку. Папка обоев копируется туда, а при повторе копия заменяется |
| `wallkiln import-wallpaper-engine` | Копирует то, чего в библиотеке ещё нет |
| `wallkiln export <папка> [out.zip]` | Упаковывает обои. `--as-video` отдаёт сцену готовым видео |
| `wallkiln editor [папка]` | Открывает редактор; `--alive` оживляет картинку из библиотеки |
| `wallkiln saver` | Сразу показывает [заставку](guide.ru.md#настройки-wallkiln) |
| `wallkiln run <папка> --desktop <n>` | Plasma: [только для одного виртуального стола](guide.ru.md#свои-обои-на-каждый-виртуальный-рабочий-стол), счёт с 1. `wallkiln stop --desktop <n>` снимает |
| `wallkiln window <папка или видео>` | Показывает обои [в отдельном окне](guide.ru.md#в-окне) для записи. `--size 1920x1080` |
| `wallkiln play` | Открывает обои экрана как игру. `--at x,y` выбирает экран |
| `wallkiln check <папка>` | Говорит, что в обоях поддерживается |
| `wallkiln doctor` | Говорит, чего не хватает на этом компьютере |
| `wallkiln setup` | Ставит недостающее через apt или pacman, показав список и один раз спросив. `--only-required`, `--dry-run` |
| `wallkiln library` | Говорит, где библиотека. `--move-to <папка>` переносит её |
| `wallkiln cache` | Размер готовых видео. `--clean` удаляет те, что не показаны ни на одном экране |
| `wallkiln convert <сцена> --out x.mp4` | Рендерит сцену в видео |
| `wallkiln screenshot out.png --wallpaper <сцена>` | Картинка сцены. `--time <секунда>` вместе с эффектами |
| `wallkiln mcp` | Сервер для [ИИ-помощников](ai-assistants.ru.md), они запускают его сами |
| `wallkiln publish`, `release`, `release-key` | Для тех, кто держит свой [каталог](../README.md#discover) |

## Файл настроек

`~/.config/wallkiln/config.toml` на Linux, `%APPDATA%\wallkiln\config.toml` на Windows. Его пишет окно, а вы можете менять его, пока WallKiln закрыт. Ни одна строка не
обязательна.

```toml
library = "/mnt/big/wallpapers"     # другая папка для библиотеки
catalogue = "https://example.com"   # другое место для каталога
sound = false                       # играть звуки сцен и видео
sound_output = ""                   # пусто: выход по умолчанию
render_fps = 30                     # 30 или 60
render_size = 1920                  # длинная сторона готовых сцен в пикселях
hdr_glow = false                    # то, что дороже, как на Ultra: широкое свечение в HDR-сценах, мягкие тени и тёмные углы в 3D
smooth_edges = 0                    # MSAA для краёв 3D-моделей: 0 (выключено), 2, 4 или 8 точек на пиксель
video_cache_gb = 2                  # сколько могут занять готовые сцены
ai = false                          # ИИ-помощникам можно пользоваться WallKiln
ai_folders = []                     # папки, которые им открыты
pause_on_battery = true
pause_on_lock = true
language = "en-AU"                 # en-AU, en-GB, en-US, es, it, zh, uk или ru
lights = false                      # подсветка устройств повторяет обои, через OpenRGB
lights_screen = 0                   # экран, видео или сцена которого задаёт цвета, с нуля
lights_brightness = 100             # проценты
lights_boost = false                # более сочные и яркие цвета
lights_off = []                     # папки обоев, которые не трогают подсветку
covers_online = true                # скачивать обложки, названные проигрывателем по адресу https (Linux)
audio_device = ""                   # что слушают обои со спектром; пусто: выход по умолчанию
audio_threshold = 0                 # проценты; звук тише считается тишиной
paused = false                      # что выставили `wallkiln pause` и трей
accent_from_wallpaper = false       # Plasma: акцентный цвет по обоям
lock_screen_from_wallpaper = false  # Plasma: кадр обоев на экране блокировки

[playlist]
minutes = 30                        # сколько стоят одни обои; 0: до `wallkiln next`
shuffle = false                     # вперемешку
wallpapers = ["/home/me/.local/share/wallkiln/library/Lagoon"]
night = ["/home/me/.local/share/wallkiln/library/Vesper"]   # для ночи

[playlist.daynight]
by = "sun"                          # off (один плейлист), clock, sun или theme (тема системы)
day = "07:00"                       # для clock
night = "19:00"
place = [-33.87, 151.21]            # для sun; без него город часового пояса (Linux)

[[playlists]]                       # ещё плейлисты, по названиям; ключи те же, что у [playlist]
name = "Работа"
minutes = 60
from_first = false                  # начинать с первых, когда открывают и после входа
intro = false                       # первые обои только в начале
at_login = false                    # менять после входа в систему
video_end = true                    # видео стоит, пока не доиграет
wallpapers = ["/home/me/.local/share/wallkiln/library/Lagoon"]

[playlists.items."/home/me/.local/share/wallkiln/library/Lagoon"]
minutes = 5                         # своё время
preset = { schemecolor = "0.2 0.4 0.8" }   # значения настроек, пока их показывает этот плейлист

[screen_playlists]                  # экраны со своим плейлистом; "" значит [playlist]
1 = "Работа"

[[schedule]]                        # действует первая подходящая
days = ["mon", "tue", "wed", "thu", "fri"]   # пусто: каждый день
from = "09:00"
to = "17:00"                        # как from: весь день; раньше: через полночь
playlist = "Работа"                 # или wallpaper = "/путь"
screen = 1                          # только на втором экране; без строки: на всех

[[programs]]                        # пока она работает, обои на паузе
program = "blender"

[[programs]]                        # или показаны другие
program = "witcher3.exe"
wallpaper = "/home/me/.local/share/wallkiln/library/Lagoon"   # или playlist = "Работа", или profile = "Вечер"

[[programs]]
program = "konsole"
when = "focused"                    # running (если не указано), focused, maximized, fullscreen
action = "keep"                     # keep, mute, pause (если не указано), stop

[playback]                          # пропущенное остаётся как здесь
focused = "keep"                    # keep, mute, pause, stop
maximized = "pause"
fullscreen = "pause"
battery = "pause"                   # не указано: как говорит pause_on_battery; и при энергосбережении
tell_saving = true                  # уведомление, когда обои из-за этого остановились
busy = "still"                      # компьютер нужен другим программам: keep, slow, still
asleep = "keep"                     # экраны выключены; вживую не проверено
all_screens = false                 # окно действует на все экраны
mute_for_audio = false              # без звука, пока звучит другая программа
audio_except = ["discord"]
fade_ms = 500                       # затухание и возврат звука

[[hotkeys]]
action = "pause"                    # pause, mute, next, wallpaper, playlist, profile
keys = "Ctrl+Alt+P"                 # пусто на Plasma: назначается в Параметрах системы

[[hotkeys]]
action = "playlist"
target = "Work"                     # плейлист, профиль или папка обоев
keys = "Meta+Shift+W"
```

## Папки

| Что | Linux | Windows |
| --- | --- | --- |
| Настройки | `~/.config/wallkiln` | `%APPDATA%\wallkiln` |
| Библиотека, если её не переносили | `~/.local/share/wallkiln/library` | `%APPDATA%\wallkiln\library` |
| Список каталога | `~/.cache/wallkiln` | `%LOCALAPPDATA%\wallkiln` |

## Папка обоев

Любые обои это папка с файлом `project.json`:

```json
{
  "title": "My wallpaper",
  "type": "web",
  "file": "index.html",
  "preview": "preview.jpg",
  "general": {
    "properties": {
      "speed": { "type": "slider", "text": "Speed", "min": 0, "max": 200, "value": 50, "order": 1 },
      "tint": { "type": "color", "text": "Colour", "value": "1 0.33 0.07", "order": 2 }
    }
  }
}
```

`type` это `scene`, `video`, `web`, `image` или `application`. Настройки страница получает так же, как от Wallpaper Engine:

```js
window.wallpaperPropertyListener = {
    applyUserProperties(p) { if (p.speed) speed = p.speed.value; },
};
```

`window.wallkilnLanguage` это язык WallKiln: `en-AU`, `en-GB`, `en-US`, `es`, `it`, `zh`, `uk` или `ru`. Если его нет, говорите по-английски. На Linux при смене языка
окно получает событие `wallkilnlanguage`, на Windows страница узнаёт о ней, когда её поставят заново.

Настройка вида `directory` даёт выбрать папку с картинками (`"fileType": "video"`: с видео). Страница берёт файлы по одному через
`window.wallpaperRequestRandomFileForProperty(name, (name, file) => ...)`, и каждый файл приходит один раз, прежде чем какой-то повторится. С `"mode": "fetchall"` ей
сообщают обо всех через `userDirectoryFilesAddedOrChanged` и `userDirectoryFilesRemoved` её `wallpaperPropertyListener`, как в Wallpaper Engine. Перед именем файла пишите
`file:///`.

Страница может красить подсветку клавиатуры, мыши и корпуса, как с LED-плагином Wallpaper Engine. Она задаёт
`window.wallpaperPluginListener = { onPluginLoaded(name) { ... } }`, и когда его вызовут с `"led"`, шлёт маленькие картинки через
`window.wpPlugins.led.setAllDevicesByImageData(text, width, height)`. В `text` по знаку на красный, зелёный и синий каждой точки, ряд за рядом. WallKiln раскладывает картинку по
лампочкам через [OpenRGB](https://openrgb.org), у которого должен работать SDK-сервер, и только если включено **Настройки → Подсветка за обоями** (`lights = true`).

Названия настроек могут быть на нескольких языках: `general.localization` в `project.json` сопоставляет языку (`en-us`, `ru-ru`, `zh-chs`) тексты ключей вроде `ui_speed`, а
`text` настройки или `label` варианта тогда содержит ключ.

`window.wallpaperRegisterAudioListener(f)` вызывает `f` со 128 числами играющего звука: 64 для левой стороны, потом 64 для правой.

`window.wallkilnRegisterSystemListener(f)` каждую секунду вызывает `f` с нагрузкой компьютера:

| Имя | Что это |
|---|---|
| `cpu`, `cores` | проценты всех процессоров вместе и список с каждым из них |
| `cpuFrequency` | средняя частота ядер, в МГц |
| `cpuTemperature` | °C, только на Linux |
| `memory` | `{ used, total }` в байтах |
| `gpu`, `gpuMemory`, `gpuTemperature` | проценты, `{ used, total }` в байтах, °C; у карты в процессоре — та память, которую она занимает у компьютера |
| `network` | `{ received, sent }`, байт в секунду |
| `disk` | `{ read, written }`, байт в секунду, все диски вместе |
| `storage` | `{ used, total }` в байтах, диск с папкой пользователя |
| `battery` | `{ level, charging }`: проценты и `true`, пока заряжается |
| `uptime` | сколько секунд назад включён компьютер |

Неизвестное равно `null`: батарея, которой у компьютера нет, на Linux видеокарта с драйвером Intel, на Windows температура видеокарты,
встроенной в процессор. Сначала проверьте, есть ли эта функция: у других движков её нет. В WallKiln 0.23 и старше она есть только на Linux, вызывается каждые
две секунды и знает только `cpu`, `cores`, `memory` и `gpu`.

На Linux `window.wallkilnFree` говорит, сколько пикселей закрывают панели Plasma с каждой стороны: `{ top, right, bottom, left }`. Когда они меняются, окно получает событие
`wallkilnpanels`, и `screen.availHeight` и подобные следуют за ними.

Страница, которая задала `window.wallkilnWantsKeys = true`, получает события `keydown` и `keyup`, пока клавиатура у самого рабочего стола, то есть после клика по пустому месту
на нём. Сочетания с Ctrl, Alt и Meta, Esc, Tab, Delete и F1–F12 не приходят.

На Linux страница с игрой может по клику попросить своё окно на весь экран, где ей принадлежат клавиатура, колесо и правая кнопка. `window.wallkilnPlay(query, data)` открывает
там страницу с `?query`, а `data` это объект, который станет её `localStorage`. В том окне `window.wallkilnWindow` равно true, а закрывают его `window.wallkilnQuit()` или Esc.
Страница на рабочем столе потом получает то, что окно сохранило: `window.wallkilnPlayed(kept)`, или `null`, если окно не открылось.

Исходники обоев из каталога лежат в [`demo/`](../demo).

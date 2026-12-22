# ElectricCraft и экосистема ArtCraft: готовность к community app

Проверено 21 декабря 2026 по публичным репозиториям `storytold/craft-launcher`,
`storytold/craft-wiki` и сайту `craft.ing`.
Английская версия: [`ARTCRAFT.md`](ARTCRAFT.md).

## Короткий вывод

Да, ElectricCraft можно предложить как community-проект/приложение, но есть два
уровня, и они требуют разных действий:

1. **Crafting Hub (`craft.ing`) — можно отправлять уже сейчас.** На
   `https://craft.ing/submit` есть варианты начать из публичного GitHub-репозитория
   («GitHub» / GitCraft), загрузить файл или указать ссылку на внешний проект.
   ElectricCraft публичный, под MPL-2.0, с README, скриншотами, иконкой и
   релизами — он подходит для листинга в Hub/Extensions. Для отправки нужен вход
   в аккаунт Crafting Hub через браузер; публичного токена для отправки в
   репозитории нет, поэтому форма автоматически не отправлялась.
2. **ArtCraft Launcher как community app — возможно после ревью мейнтейнеров.**
   Текущие community-приложения (SolidCraft, MailCraft, NoteCraft) — это
   закреплённые записи в `storytold/craft-launcher` (`crates/core/src/catalog.rs`,
   `CraftApp` с `AppKind::Community`). Документация подписанного/хостового
   каталога (`docs/hosted-catalog.md`) прямо говорит, что добавление или
   изменение community app требует ревью мейнтейнеров и релиза Launcher.
   Самостоятельно добавить запись одними метаданными нельзя; нужно подготовить
   пакеты и связаться с мейнтейнерами ArtCraft (issue/PR в
   `storytold/craft-launcher` или Discord `discord.gg/artcraft`).

## Что требует ArtCraft Launcher от community app

По `docs/install-sources.md`, `docs/hosted-catalog.md`, `docs/releasing.md` и
`crates/core/src/catalog.rs`:

- **Свой публичный GitHub-репозиторий** (не `storytold/*`); релизы читаются с
  `https://github.com/<owner>/<repo>/releases`. ElectricCraft —
  `TurboSosiska304/ElectricCraft`.
- **`SHA256SUMS.txt` в каждом GitHub Release.** Лаунчер сверяет каждый
  скачиваемый файл с контрольной суммой, включая community app. Наш
  release-workflow создаёт и публикует его при каждом теге `v*`.
- **Поддерживаемые установщики по платформам.** Лаунчер устанавливает
  официальные или одобренные community-пакеты: MSI в Windows,
  `.deb`/`.rpm`/AppImage/Flatpak/tar.gz в Linux и DMG в macOS, если
  зарегистрирована подпись Developer ID:
  - Windows — MSI; издатель `TurboSosiska304` (`msi_publisher`), проверка
    контрольной суммы;
  - Linux — `.deb` и `.rpm` (плюс переносимый `.tar.gz`);
  - macOS — DMG должен быть подписан командой из `CraftApp::mac_team`. Если
    `mac_team = None` (как у MailCraft и NoteCraft), лаунчер **не
    устанавливает** приложение на macOS, а только открывает уже установленную
    вручную копию и даёт ссылки на релизы. Мы намеренно используем
    `mac_team = None` (**open-only**), пока нет сертификата Apple Developer ID.
- **Иконка и материалы листинга** — PNG до 512×512 и до 256 KiB, скриншоты,
  описание, издатель, категория, bundle id, опционально сайт. Метаданные
  ElectricCraft лежат в [`../artcraft/listing.json`](../artcraft/listing.json),
  предлагаемые значения для Launcher — в
  [`../artcraft/launcher-entry.toml`](../artcraft/launcher-entry.toml).
- **Ревью и релиз Launcher.** Мейнтейнер добавляет запись `CraftApp` в набор
  Launcher; подписанный hosted-каталог затем включает её. Поля идентичности
  (repo, bundle id, publisher, macOS team) фиксируются после онбординга.

## Текущие релизные файлы ElectricCraft

Начиная с релиза с установщиками (`v0.0.2`), каждый релиз `v*` содержит:

| Платформа | Файлы |
|---|---|
| Linux x86_64 | `ElectricCraft-<ver>-linux-x86_64.tar.gz`, `.deb`, `.rpm` |
| Windows x86_64 | `ElectricCraft-<ver>-windows-x64-portable.zip`, `.msi` |
| macOS universal | `ElectricCraft-<ver>-macos-universal.tar.gz`, `.dmg` (open-only, ad-hoc подпись) |
| Все | `SHA256SUMS.txt` |

Подробности:

- Linux `.deb`/`.rpm` устанавливают `/usr/bin/electriccraft`, `/usr/bin/ec`,
  desktop-файл, иконку 512×512, документацию и примеры.
- Windows `.msi` — per-user установщик в `%LOCALAPPDATA%\Programs\ElectricCraft`
  с ярлыками в меню «Пуск»/на рабочем столе, `ec.exe`, README, LICENSE и
  примерами. Не подписан Authenticode; издатель в метаданных — `TurboSosiska304`.
- macOS `.dmg` содержит универсальный `ElectricCraft.app` с `Info.plist`,
  иконкой, ad-hoc подписью и ярлыком Applications. Он **не подписан Developer ID
  и не нотаризован**; пользователь открывает его вручную (правый клик →
  «Открыть»). `mac_team = None` в `launcher-entry.toml` помечает его как
  open-only.
- `SHA256SUMS.txt` покрывает все семь файлов.
- Имена файлов соответствуют правилам `parse_asset_name` Launcher: Windows
  использует токен `windows-x64` и суффикс переносимого архива
  `-portable.zip` (`ElectricCraft-<ver>-windows-x64.msi` /
  `ElectricCraft-<ver>-windows-x64-portable.zip`), поэтому распознаются и MSI,
  и portable-пакет.

## Варианты иконки

Четыре концепта 512×512 лежат в
[`../assets/icons/proposals/`](../assets/icons/proposals/README_ru.md), контактный
лист — `preview.png`:

- **A — Circuit Bolt**: сине-голубой скруглённый квадрат, белая молния и
  дорожки цепи.
- **B — Chip & Bolt**: индиго-голубой чип с жёлтой молнией.
- **C — Terminal E**: буква E из печатных дорожек с терминалами и
  оранжево-жёлтой искрой.
- **D — Signal Probe** (выбран иконкой пакетов по умолчанию): сетка
  осциллографа, прямоугольный импульс без промежутка перетекает в полуволну
  синусоиды (вместе — стилизованная E), красно-синие точки пробников.

Выбранные по умолчанию файлы для установщиков и метаданных Launcher:
`assets/icons/electriccraft.png` (512×512), `assets/icons/electriccraft-1024.png`
(для `.icns`) и `assets/icons/electriccraft.ico` (ярлыки/MSI Windows). Замена на
другой вариант требует только перепаковки.

## Метаданные для отправки

Готовые файлы:

- [`../artcraft/listing.json`](../artcraft/listing.json) — название, краткое и
  полное описание, категория `developer-tools`, версия, лицензия, издатель,
  ссылки, платформы, теги, иконка, скриншоты, имена установщиков,
  `mac_team: null`, `open_only: true`.
- [`../artcraft/launcher-entry.toml`](../artcraft/launcher-entry.toml) —
  предлагаемые поля `CraftApp` (`kind = "community"`, repo, bundle id, цвета,
  `mac_team = ""` / open-only).
- [`../artcraft/SUBMISSION.md`](../artcraft/SUBMISSION.md) и
  [`../artcraft/SUBMISSION_ru.md`](../artcraft/SUBMISSION_ru.md) — готовые тексты
  заявки и пошаговая инструкция.
- [`../scripts/check-artcraft.py`](../scripts/check-artcraft.py) — проверяет
  версию/имена ассетов листинга, лимиты иконки/скриншотов, обязательные поля
  издателя и лицензии, а также open-only флаги macOS; запускается в CI.

## Рекомендуемый план

1. Открыть последний релиз `v*` и проверить `SHA256SUMS.txt`, Linux
   `.deb`/`.rpm`, Windows `.msi`, macOS open-only `.dmg` и выбранную иконку.
2. Войти на `https://craft.ing/submit`, выбрать импорт из GitHub / «List a
   project» и отправить листинг по полям `artcraft/listing.json` (исходники,
   лицензия, иконка, скриншоты, теги, описание). Это создаст листинг в Crafting
   Hub, а не автоматическую установку через Launcher.
3. Для онбординга в Launcher открыть issue/обсуждение или PR в
   `storytold/craft-launcher` (или спросить в Discord) со ссылками на
   репозиторий, релизы, `SHA256SUMS.txt`, предлагаемой записью `CraftApp` и
   явной пометкой, что macOS — open-only (`mac_team = None`). Опционально можно
   предложить добавление в раздел «Third-Party Apps» в `storytold/craft-wiki`.
4. В будущем при наличии Apple Developer ID подписать/нотаризовать macOS
   приложение и обновить `mac_team` + метаданные; тогда можно включить установку
   на macOS через Launcher.

## Ссылки

- Отправка проекта в Crafting Hub: https://craft.ing/submit
- ArtCraft: https://getartcraft.com/
- ArtCraft Launcher: https://github.com/storytold/craft-launcher
- Правила источников и подписанного каталога: `docs/install-sources.md`,
  `docs/hosted-catalog.md` в `storytold/craft-launcher`
- Вики Craft Apps: https://github.com/storytold/craft-wiki
- Discord ArtCraft: https://discord.gg/artcraft

# ElectricCraft и экосистема ArtCraft: что нужно для community app

Проверено 21 декабря 2026 по публичным репозиториям `storytold/craft-launcher`,
`storytold/craft-wiki` и сайту `craft.ing`.

## Короткий вывод

Да, предложить ElectricCraft как community-проект/приложение можно, но есть два
разных уровня, и они требуют разных действий:

1. **Crafting Hub (`craft.ing`) — можно предложить уже сейчас.** На
   `https://craft.ing/submit` есть варианты «GitHub» (заполнить листинг из
   публичного GitHub-репозитория), «GitCraft», «Upload a file» и «List a project»
   (ссылка на проект). ElectricCraft — публичный репозиторий с MPL-2.0, README и
   скриншотами, так что он подходит для листинга в Hub/Extensions. Для отправки
   нужен вход в аккаунт Crafting Hub через браузер; автоматического API-токена
   для отправки у нас нет, поэтому заявку нужно отправить вручную (или дать
   доступ к аккаунту).
2. **ArtCraft Launcher — только после ревью мейнтейнеров.** Community-приложения
   (сейчас SolidCraft, MailCraft, NoteCraft) не добавляются автоматически:
   их записи (`CraftApp { kind: Community, repo: "...", ... }`) лежат в
   `crates/core/src/catalog.rs` репозитория `storytold/craft-launcher`, а
   подписанный каталог и правила `hosted-catalog.md` прямо говорят, что
   добавление/изменение community-приложения требует ревью мейнтейнеров и
   релиза лаунчера (`storytold/craft-launcher`). То есть нужно подготовить
   релизы/упаковку/иконку и связаться с командой ArtCraft (issue/PR в
   `craft-launcher` или Discord `discord.gg/artcraft`).

## Что требует ArtCraft Launcher от community app

По `docs/install-sources.md`, `docs/hosted-catalog.md`, `docs/releasing.md` и
`crates/core/src/catalog.rs` лаунчера:

- **Свой публичный GitHub-репозиторий** (не `storytold/*`), релизы берутся с
  `https://github.com/<owner>/<repo>/releases`. У ElectricCraft уже есть
  `TurboSosiska304/ElectricCraft`.
- **`SHA256SUMS.txt` в каждом GitHub Release.** Лаунчер сверяет каждый
  скачиваемый файл с контрольной суммой, в том числе для community app. Наш
  release-workflow уже генерирует `SHA256SUMS.txt` при пуше тега `v*`.
- **Платформенные пакеты.** Сейчас наш workflow даёт переносимые архивы
  (`tar.gz` для Linux/macOS, `zip` для Windows). Для полноценной установки
  через лаунчер понадобятся как минимум поддерживаемые им форматы:
  - Windows — MSI (с publisher-информацией; для community app проверяется
    подпись/издатель по правилам лаунчера);
  - Linux — `.deb` / `.rpm` / AppImage / Flatpak / `tar.gz` (tarball в основном
    используется внутри sandbox-сценария Flatpak-лаунчера);
  - macOS — DMG с Developer ID-подписью команды (`CraftApp::mac_team`). Если
    `mac_team = None`, лаунчер не устанавливает приложение на macOS, а только
    открывает уже установленную копию (так сейчас у MailCraft и NoteCraft).
    У ElectricCraft пока нет Apple Developer ID, поэтому на первом этапе
    возможен вариант «macOS open-only» или подпись/нотаризация в будущем.
- **Иконка приложения** PNG до 512×512 и до 256 KiB (для hosted-каталога
  используются имена с SHA-256), скриншоты/описание, издатель, категория,
  bundle id (например `io.github.turbosos...` или собственный), опционально
  сайт. Сейчас в репозитории есть скриншоты и README, но нет отдельной
  иконки приложения и метаданных пакетов.
- **Ревью и релиз лаунчера.** Запись в `SUITE` и подписанный
  `launcher-catalog.toml` меняют мейнтейнеры; идентичность community app
  (repo, bundle id, publisher, macOS team) фиксируется после одобрения.

## Что уже готово у ElectricCraft

- Публичный GitHub-репозиторий `TurboSosiska304/ElectricCraft`, лицензия
  MPL-2.0, автор указан, README/TESTING/AGENTS и скриншоты в репозитории.
- CI на Linux/Windows/macOS и кросс-проверка компиляции под
  Windows/macOS-цели (`.github/workflows/ci.yml`).
- Release-workflow (`.github/workflows/release.yml`): при теге `v*` собирает
  `linux-x86_64.tar.gz`, `windows-x86_64.zip`, `macos-universal.tar.gz` и
  `SHA256SUMS.txt`, публикует GitHub Release.
- CLI `ec` и экспериментальный `ec mcp` (stdio JSON-RPC) — полезно для
  интеграции с Crafting Hub / агентными инструментами, но MCP пока preview.

## Чего не хватает для Launcher community app

1. Иконка приложения (PNG 512×512) и метаданные листинга (название, краткое
   описание, категория, теги, ссылки, скриншоты).
2. Установочные пакеты: Windows MSI, Linux `.deb`/`.rpm` или AppImage/Flatpak,
   macOS DMG (и, для установки на macOS, Developer ID-подпись/нотаризация).
3. Проверка, что релизные asset-имена и структура пакетов соответствуют
   ожиданиям лаунчера (лаунчер определяет пакет по релизу и `SHA256SUMS.txt`).
4. Заявка/PR мейнтейнерам ArtCraft: issue или PR в
   `storytold/craft-launcher` с записью `CraftApp` (или предварительный запрос
   в Discord/обсуждении), плюс при желании страница в `storytold/craft-wiki`
   в блоке «Third-Party Apps» (сейчас там SolidCraft и MailCraft).

## Практический план

1. **Сейчас:** отправить проект на `https://craft.ing/submit` через
   GitHub-импорт (нужен вход в Crafting Hub). Это даёт листинг в Crafting
   Hub/Extensions, но не установку через Launcher.
2. **Параллельно:** подготовить иконку и описание, добавить в release-workflow
   сборку MSI/DEB/RPM/AppImage (и DMG, если появится подпись Apple), проверить
   `SHA256SUMS.txt` в первом тестовом релизе `v0.0.1`.
3. **После этого:** открыть issue/обсуждение с мейнтейнерами ArtCraft
   (`storytold/craft-launcher` или Discord) с предложением добавить
   ElectricCraft в community-каталог; приложить ссылки на репозиторий,
   релизы, `SHA256SUMS.txt`, иконку и скриншоты.

## Полезные ссылки

- Crafting Hub / отправка проекта: https://craft.ing/submit
- ArtCraft: https://getartcraft.com/
- ArtCraft Launcher: https://github.com/storytold/craft-launcher
- Правила источников и подписанного каталога:
  `docs/install-sources.md`, `docs/hosted-catalog.md` в `storytold/craft-launcher`
- Вики Craft Apps: https://github.com/storytold/craft-wiki
- Discord ArtCraft: https://discord.gg/artcraft

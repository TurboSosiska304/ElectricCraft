# Отправка ElectricCraft в Crafting Hub и ArtCraft Launcher

Английская версия: [`SUBMISSION.md`](SUBMISSION.md).

Машиночитаемые метаданные лежат в [`listing.json`](listing.json), предлагаемая
запись каталога Launcher — в [`launcher-entry.toml`](launcher-entry.toml). Оба
файла рассчитаны на релиз `v0.0.7`: Linux `.deb`/`.rpm`/`.tar.gz`, Windows
`.msi`/`.zip`, macOS universal open-only `.dmg`/`.tar.gz` и `SHA256SUMS.txt`.
## 1. Crafting Hub (`craft.ing`) — нужен вход через браузер

Публичного API-токена для отправки в этом репозитории нет, поэтому финальную
кнопку «Отправить» должен нажать автор проекта под своей учётной записью.

1. Войти на <https://craft.ing/submit> под аккаунтом Crafting Hub.
2. Выбрать **GitHub** (или **GitCraft**) и указать
   `https://github.com/TurboSosiska304/ElectricCraft`; если импортёр спрашивает
   релиз, взять последний тег `v*`. Либо выбрать **List a project** и вставить
   URL репозитория.
3. Заполнить поля по `listing.json`:
   - **Название:** `ElectricCraft`
   - **Краткое описание:** `Schematic editor and circuit simulator`
   - **Категория:** `developer-tools`
   - **Лицензия:** `MPL-2.0` — `https://github.com/TurboSosiska304/ElectricCraft/blob/main/LICENSE`
   - **Издатель / автор:** `TurboSosiska304`
   - **Исходники / сайт:** `https://github.com/TurboSosiska304/ElectricCraft`
   - **Релизы:** `https://github.com/TurboSosiska304/ElectricCraft/releases`
   - **Теги:** `electronics`, `schematic-editor`, `circuit-simulator`, `ewb`,
     `electronics-workbench`, `spice`, `rust`, `cli`, `mcp`
   - **Иконка:** `assets/icons/electriccraft.png` (RAW-URL в `listing.json` —
     `icon_url`; 512×512, ≤256 KiB)
   - **Скриншоты:** пять записей из `listing.json` (`screenshots[]`)
   - **Описание:** строка `description` из `listing.json`
   - **Платформы:** Linux, Windows, macOS
4. Упомянуть, что пакеты macOS сейчас **open-only** (ad-hoc подпись, без
   Developer ID/notarization) и DMG устанавливается вручную.
5. Отправить и сохранить ссылку на листинг для release notes.

Это создаёт листинг в Crafting Hub, но **не** добавляет ElectricCraft
автоматически в каталог ArtCraft Launcher.

## 2. ArtCraft Launcher как community app — нужно ревью мейнтейнеров

Community-приложения — это закреплённые записи `CraftApp` с
`AppKind::Community` в `storytold/craft-launcher` (`crates/core/src/catalog.rs`).
Добавление или изменение такой записи требует ревью мейнтейнеров и нового
релиза Launcher, поэтому её нельзя опубликовать самостоятельно через метаданные
этого репозитория.

Откройте issue (или сначала спросите мейнтейнера) в
<https://github.com/storytold/craft-launcher> с текстом ниже:

```text
Title: Community app proposal: ElectricCraft

ElectricCraft is a native Rust schematic editor and mixed-mode circuit
simulator for Electronics Workbench 5.12 (.ewb) files, with an ewb-style
symbol set, virtual Word Generator / Logic Analyzer windows, a CLI (`ec`) and
an experimental stdio MCP server.

- Repository: https://github.com/TurboSosiska304/ElectricCraft
- License: MPL-2.0
- Author / publisher: TurboSosiska304
- Releases: https://github.com/TurboSosiska304/ElectricCraft/releases
- Checksums: every release ships SHA256SUMS.txt covering all seven assets.
- Proposed id: electriccraft
- Bundle id: io.github.turbososka304.electriccraft
- Category: developer-tools

Release assets (v0.0.7):
- Linux x86_64: ElectricCraft-0.0.7-linux-x86_64.deb / .rpm / .tar.gz
- Windows x86_64: ElectricCraft-0.0.7-windows-x64.msi (publisher
  TurboSosiska304, unsigned) / ElectricCraft-0.0.7-windows-x64-portable.zip
- macOS universal: ElectricCraft-0.0.7-macos-universal.dmg / .tar.gz

macOS is intentionally OPEN-ONLY: the .app is ad-hoc signed only, without an
Apple Developer ID or notarization. Proposed CraftApp values use
kind = community and mac_team = None; the DMG is for manual installation and
should not be auto-installed by the Launcher until a Developer ID exists.

Metadata and proposed catalog fields:
https://github.com/TurboSosiska304/ElectricCraft/tree/main/artcraft

Happy to adjust packaging or metadata to match Launcher requirements.
```

Приложите или укажите ссылки на эти файлы:

- `artcraft/listing.json`
- `artcraft/launcher-entry.toml` (предлагаемые значения `CraftApp`:
  `kind = "community"`, `repo = "TurboSosiska304/ElectricCraft"`,
  `bundle = "io.github.turbososka304.electriccraft"`,
  `msi_publisher = "TurboSosiska304"`, `mac_team = None` / пусто = open-only)
- `assets/icons/electriccraft.png` (вариант D, 512×512; варианты A–D — в
  `assets/icons/proposals/preview.png`)

Дополнительно можно предложить добавление в раздел **Third-Party Apps** в
<https://github.com/storytold/craft-wiki> или спросить в Discord ArtCraft
(<https://discord.gg/artcraft>).

## 3. Чек-лист мейнтейнера при онбординге

- [ ] Проверить метаданные Windows MSI (издатель `TurboSosiska304`) и учесть,
      что он не подписан.
- [ ] Подтвердить, что `mac_team = None` означает **open-only**: Launcher
      открывает уже установленную копию и даёт ссылки на релизы, но не
      устанавливает macOS DMG автоматически.
- [ ] Подтвердить `kind = community` и закрепить запись `CraftApp` в
      `crates/core/src/catalog.rs`.
- [ ] Проверить, что `SHA256SUMS.txt` покрывает все семь файлов релиза.
- [ ] Добавить иконку (PNG ≤512×512, ≤256 KiB), скриншоты и описание в
      каталог/UI Launcher.
- [ ] Выпустить релиз Launcher с новым каталогом и анонсировать его.

## Что остаётся ручным / на будущее

- Нажатие «Отправить» на `craft.ing/submit` требует входа в браузере под
  аккаунтом автора.
- Включение в каталог Launcher требует ревью мейнтейнеров и релиза Launcher.
- Автоматическая установка на macOS станет возможна только после
  подписи/нотаризации с Apple Developer ID и обновления `mac_team` + метаданных.
- Windows MSI не подписан Authenticode; macOS-приложение не подписано
  Developer ID и не нотаризовано.

# Метаданные листинга ArtCraft / Crafting Hub

В этой папке лежат готовые метаданные для предложения ElectricCraft в
экосистеме ArtCraft:

- `listing.json` — структурированные метаданные для Crafting Hub (`craft.ing`) и
  для заявки в community-каталог ArtCraft Launcher.
- `launcher-entry.toml` — предлагаемые значения `CraftApp` для
  `storytold/craft-launcher` (`AppKind::Community`, `mac_team = None`,
  macOS в режиме open-only).
- `SUBMISSION.md` — заметки и точные шаги для отправки в Crafting Hub и
  ArtCraft Launcher (English). Русская версия: [`SUBMISSION_ru.md`](SUBMISSION_ru.md).

Проверить метаданные локально (также запускается в CI):

```bash
python3 scripts/check-artcraft.py
```

## Состав релиза

Начиная с релиза с установочными пакетами, каждый тег `v*` содержит:

| Платформа | Файлы |
|---|---|
| Linux x86_64 | `ElectricCraft-<ver>-linux-x86_64.tar.gz`, `.deb`, `.rpm` |
| Windows x86_64 | `ElectricCraft-<ver>-windows-x64-portable.zip`, `.msi` (токен `windows-x64` и `-portable.zip` по правилам Launcher) |
| macOS universal | `ElectricCraft-<ver>-macos-universal.tar.gz`, `.dmg` (open-only, ad-hoc подпись, без notarization) |
| Все | `SHA256SUMS.txt` |

DMG для macOS намеренно помечен как **open-only**: `mac_team` остаётся `None`,
пока нет сертификата Apple Developer ID. Лаунчер сможет открыть уже
установленную копию, но не будет устанавливать её автоматически; ручная
установка DMG описана в основном README.

## Заметка для мейнтейнеров

`mac_team = None` и `kind = community` — два пункта, которые требуют внимания
мейнтейнеров при онбординге. Всё остальное (репозиторий, bundle id, издатель,
иконка, скриншоты, `SHA256SUMS.txt`, установочные пакеты) уже подготовлено в
этом репозитории. Полные заметки и чек-лист — в
[`../docs/ARTCRAFT_ru.md`](../docs/ARTCRAFT_ru.md).

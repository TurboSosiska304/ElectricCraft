# Сборка и релизы ElectricCraft

ElectricCraft собирается как обычный Cargo workspace. Linux, Windows и macOS
используют один и тот же исходный код; платформенные зависимости ограничены
требованиями `eframe`/`wgpu`/`winit`.

Английская версия: [`BUILDING.md`](BUILDING.md).

## Требования

- Rust stable (проверено на `rustc 1.98.1`), `cargo` и `rustup`.
- **Linux (Ubuntu/Debian):**
  ```bash
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
    libxcursor-dev libxi-dev libxrandr-dev libxinerama-dev \
    libgl1-mesa-dev
  ```
  В зависимости от сессии нужны runtime-библиотеки Wayland/X11; `wgpu`
  использует Vulkan или программный Vulkan (`mesa-vulkan-drivers`).
- **Windows:** Rust MSVC toolchain (`x86_64-pc-windows-msvc`) и Visual Studio
  Build Tools с Windows SDK. Для сборки MSI нужен WiX Toolset v3
  (`candle.exe`/`light.exe`; есть на GitHub `windows-latest`).
- **macOS:** Xcode Command Line Tools (`xcode-select --install`) и Rust stable.
  Универсальная сборка (`aarch64-apple-darwin` + `x86_64-apple-darwin`)
  объединяется через `lipo`.

## Локальная сборка

```bash
# тесты всего workspace (96 тестов; корпусные тесты пропускаются без ../EWB512)
cargo test --locked --workspace

# отладочная сборка
cargo build --locked --workspace

# релизная сборка
cargo build --release --locked --workspace
cargo build --release --locked --workspace --target x86_64-unknown-linux-gnu
cargo build --release --locked --workspace --target x86_64-pc-windows-msvc
```

Расположение бинарников после `cargo build --release`:

| Платформа | Приложение | CLI |
|---|---|---|
| Linux | `target/release/electriccraft` | `target/release/ec` |
| Windows | `target\x86_64-pc-windows-msvc\release\electriccraft.exe` | `target\x86_64-pc-windows-msvc\release\ec.exe` |
| macOS | `target/<target>/release/electriccraft` | `target/<target>/release/ec` |

В репозитории уже лежат Linux x86_64 бинарники в `dist/electriccraft` и
`dist/ec`; `./run-electriccraft.sh <файл>` запускает приложение из `dist/`.

### Кросс-проверка компиляции

На Linux-хосте можно проверить остальные цели без линковки:

```bash
rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-apple-darwin
cargo check --locked --workspace --target x86_64-pc-windows-msvc
cargo check --locked --workspace --target aarch64-apple-darwin
cargo check --locked --workspace --target x86_64-apple-darwin
```

Именно эти команды выполняет job `cross-check` в CI.

## Упаковка

### Переносимые архивы

```bash
python3 scripts/package.py --platform linux-x86_64 --bin-dir target/release
python3 scripts/package.py --platform windows-x64 \
  --bin-dir target/x86_64-pc-windows-msvc/release --ext .exe
python3 scripts/package.py --platform macos-universal --bin-dir dist/macos-universal-bin
```

В архивы входят `electriccraft`, `ec`, README/LICENSE/TESTING/AGENTS,
`docs/format-notes.md` и `samples/`; в Linux/macOS также `run-electriccraft.sh`.
Результат по умолчанию — в `dist/release/`.

### Linux `.deb` и `.rpm`

Упаковка использует [nFPM](https://nfpm.goreleaser.com/) (`nfpm` в `PATH` или
`NFPM_BIN=/путь/к/nfpm`):

```bash
scripts/package-linux.sh target/x86_64-unknown-linux-gnu/release dist/release
```

Результат:

- `ElectricCraft-<ver>-linux-x86_64.deb`
- `ElectricCraft-<ver>-linux-x86_64.rpm`

Оба пакета ставят `/usr/bin/electriccraft`, `/usr/bin/ec`, desktop-файл
(`/usr/share/applications/electriccraft.desktop`), иконку 512×512
(`/usr/share/icons/hicolor/512x512/apps/electriccraft.png`), README, LICENSE и
`samples/` в `/usr/share/doc/electriccraft/`. Зависимость: только `libc6`.

### Windows `.msi`

```powershell
pwsh scripts/package-windows.ps1 -BinDir target\x86_64-pc-windows-msvc\release -OutDir dist\release
```

Исходник WiX v3 — `installer/windows/product.wxs`. Собирается per-user MSI
(`InstallScope="perUser"`, без UAC) в `%LOCALAPPDATA%\Programs\ElectricCraft`,
с ярлыками в меню «Пуск» и на рабочем столе с иконкой
`assets/icons/electriccraft.ico`, а также `ec.exe`, README, LICENSE и примерами
схем. Удаление — через «Приложения и возможности Windows». MSI не подписан
Authenticode; издатель в метаданных — `TurboSosiska304`.

### macOS DMG (open-only)

```bash
scripts/package-macos.sh dist/macos-universal-bin dist/release
```

Создаёт `ElectricCraft.app` с универсальными бинарниками `electriccraft` и `ec`,
`Info.plist` (bundle id `io.github.turbososka304.electriccraft`), `.icns` из
`assets/icons/electriccraft-1024.png` и DMG с ярлыком `Applications`. Приложение
подписано только **ad-hoc, без Developer ID и notarization**. Для ArtCraft
Launcher оно намеренно в режиме **open-only** (`mac_team = None`): пользователь
устанавливает DMG вручную и открывает через «Открыть» в контекстном меню (или
снимает quarantine), если Gatekeeper предупреждает.

## CI: `.github/workflows/ci.yml`

Запускается на push/PR в `main` и `dev`, а также вручную
(`workflow_dispatch`):

- `test` — матрица `ubuntu-latest`, `windows-latest`, `macos-latest`:
  `cargo test --locked --workspace`, `cargo check --locked --workspace
  --all-targets`, release-сборка и CLI smoke-тесты (`ec --version` и DC-расчёт
  `samples/divider.ecsch`); на Linux ставятся зависимости X11/Wayland/GL.
- `cross-check` — на `ubuntu-latest` проверяет компиляцию `--all-targets` под
  `x86_64-pc-windows-msvc`, `aarch64-apple-darwin` и `x86_64-apple-darwin`.

## CD: `.github/workflows/release.yml`

Запускается по тегу `v*` или вручную (`workflow_dispatch`; ручной запуск
собирает только артефакты, без релиза).

Сборка идёт на нативных runner'ах:

| Платформа | Runner | Сборка | Файлы релиза |
|---|---|---|---|
| Linux x86_64 | `ubuntu-latest` | `cargo build --release --locked --workspace --target x86_64-unknown-linux-gnu` | `ElectricCraft-<ver>-linux-x86_64.tar.gz`, `.deb`, `.rpm` |
| Windows x86_64 | `windows-latest` | `cargo build --release --locked --workspace --target x86_64-pc-windows-msvc` | `ElectricCraft-<ver>-windows-x64-portable.zip`, `.msi` |
| macOS universal | `macos-latest` | сборка `aarch64-apple-darwin` + `x86_64-apple-darwin`, `lipo -create` | `ElectricCraft-<ver>-macos-universal.tar.gz`, `.dmg` |

Linux дополнительно скачивает nFPM 2.49.2 и запускает
`scripts/package-linux.sh`. Windows запускает `scripts/package-windows.ps1` с
предустановленным WiX v3. macOS запускает `scripts/package-macos.sh`. Каждый
нативный job прогоняет smoke-тест release-CLI перед упаковкой и проверяет, что
созданные файлы непустые.

При пуше тега `v*` job `release` скачивает все архивы/установщики, проверяет
совпадение версии тега с `[workspace.package].version` в `Cargo.toml`, создаёт
`SHA256SUMS.txt`, проверяет все ассеты/контрольные суммы/архивы и версию в
`artcraft/listing.json` через `scripts/verify-release.py` и публикует GitHub
Release `ElectricCraft v<version>` (повторный запуск обновляет существующий
релиз).

### Как выпустить версию

1. Поднять `[workspace.package] version` в `Cargo.toml` (и `Cargo.lock`),
   обновить имена файлов/версию в `artcraft/listing.json` и документацию.
2. Прогнать `cargo test --locked --workspace` и
   `cargo build --release --locked --workspace`; обновить Linux-бинарники
   `dist/electriccraft` и `dist/ec`.
3. Закоммитить, поставить тег и запушить:
   ```bash
   git tag v0.0.7
   git push origin v0.0.7
   ```
4. Дождаться job'а `Release`; проверить, что в релизе есть все семь
   архивов/установщиков и `SHA256SUMS.txt`.

## Манифесты пакетных менеджеров (AUR / Homebrew / winget / Scoop)

`scripts/gen-package-manifests.py` превращает `SHA256SUMS.txt` релиза в
готовые манифесты, беря версию из `Cargo.toml` (или `--version`):

```bash
python3 scripts/gen-package-manifests.py \
  --sums release-assets/SHA256SUMS.txt \
  --out release-assets/manifests
```

На каждом теге `v*` release-workflow запускает скрипт автоматически и
загружает результат артефактом `ElectricCraft-manifests-v<ver>`. Автоматической
публикации в репозитории пакетных менеджеров нет — для них нужны аккаунты
мейнтейнера:

- `aur/PKGBUILD` и `aur/.SRCINFO` — для AUR-репозитория
  `ssh://aur@aur.archlinux.org/electriccraft-bin.git` (нужны аккаунт Arch и
  SSH-ключ). Пользователи ставят `yay -S electriccraft-bin` или
  `paru -S electriccraft-bin`; зависимости стоит проверить `namcap` в Arch.
- `homebrew/Casks/electriccraft.rb` — положить в репозиторий
  `TurboSosiska304/homebrew-tap` в `Casks/`; пользователи выполняют
  `brew tap turbososka304/tap` и `brew install --cask electriccraft`. В cask
  есть open-only caveats, так как DMG подписан ad-hoc и не нотаризован.
- `winget/manifests/t/TurboSosiska304/ElectricCraft/<ver>/` — скопировать в
  форк `microsoft/winget-pkgs` по тому же пути, проверить
  `winget validate --manifest <dir>` и открыть PR. Установка:
  `winget install --id TurboSosiska304.ElectricCraft -e`.
- `scoop/electriccraft.json` — добавить в репозиторий Scoop bucket.

При изменении иконки или desktop-файла перегенерируйте манифесты для нового
тега, чтобы `sha256sums` в AUR оставались актуальными.

## Ограничения текущей упаковки

- Windows-пакеты не подписаны (нет сертификата Authenticode).
- macOS DMG/приложение подписаны ad-hoc и работают в режиме open-only (без
  Developer ID/notarization). В заявке Launcher используется `mac_team = None`,
  пока нет Developer ID.
- Linux-пакеты — x86_64 `.deb`/`.rpm`/`.tar.gz`; AppImage/Flatpak/arm64 Linux
  пока не собираются.
- Метаданные в `artcraft/listing.json` / `launcher-entry.toml` описывают
  предложение community app; для реального онбординга в Launcher нужно ревью
  мейнтейнеров — см. [`ARTCRAFT_ru.md`](ARTCRAFT_ru.md).

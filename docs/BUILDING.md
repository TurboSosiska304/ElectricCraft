# Сборка и релизы ElectricCraft

Проект собирается как обычный Cargo workspace и не требует системных библиотек
кроме тех, что нужны `eframe`/`wgpu`/`winit` на Linux. Один и тот же код
собирается под Linux, Windows и macOS.

## Требования

- Rust stable (проверено на `rustc 1.98.1`), компоненты `rustup` и `cargo`.
- **Linux (Ubuntu/Debian):**
  ```bash
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
    libxcursor-dev libxi-dev libxrandr-dev libxinerama-dev \
    libgl1-mesa-dev
  ```
  На системах с Wayland/X11 нужны соответствующие runtime-библиотеки; Vulkan
  или программный лавапайп (`mesa-vulkan-drivers`) используются через `wgpu`.
- **Windows:** Rust MSVC toolchain (`x86_64-pc-windows-msvc`) и Build Tools for
  Visual Studio с Windows SDK. Дополнительные библиотеки не требуются.
- **macOS:** Xcode Command Line Tools (`xcode-select --install`), Rust stable.
  Универсальная сборка (`aarch64-apple-darwin` + `x86_64-apple-darwin`)
  собирается через `lipo` на Apple Silicon runner.

## Локальная сборка

```bash
# тесты всего workspace (72 теста; корпусные тесты пропускаются, если нет ../EWB512)
cargo test --locked --workspace

# отладочная сборка
cargo build --locked --workspace

# релизная сборка
cargo build --release --locked --workspace
```

Бинарники после `cargo build --release`:

| Платформа | Приложение | CLI |
|---|---|---|
| Linux | `target/release/electriccraft` | `target/release/ec` |
| Windows | `target\x86_64-pc-windows-msvc\release\electriccraft.exe` | `target\x86_64-pc-windows-msvc\release\ec.exe` |
| macOS | `target/<target>/release/electriccraft` | `target/<target>/release/ec` |

В репозитории уже лежат готовые бинарники Linux x86_64 в `dist/electriccraft`
и `dist/ec`; `./run-electriccraft.sh <файл>` запускает приложение из `dist/`.

### Кросс-проверка компиляции

На Linux-хосте можно проверить остальные цели без линковки:

```bash
rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-apple-darwin
cargo check --locked --workspace --target x86_64-pc-windows-msvc
cargo check --locked --workspace --target aarch64-apple-darwin
cargo check --locked --workspace --target x86_64-apple-darwin
```

Именно эти команды выполняет job `cross-check` в CI.

## CI: `.github/workflows/ci.yml`

Запускается на push и pull request в `main` и `dev`, а также вручную
(`workflow_dispatch`):

- `test` — матрица `ubuntu-latest`, `windows-latest`, `macos-latest`:
  `cargo test --locked --workspace` и
  `cargo check --locked --workspace --all-targets`; на Linux доустанавливаются
  зависимости X11/Wayland/GL.
- `cross-check` — на `ubuntu-latest` проверяет компиляцию под
  `x86_64-pc-windows-msvc` и обе macOS-цели (`aarch64-apple-darwin`,
  `x86_64-apple-darwin`).

## CD: `.github/workflows/release.yml`

Запускается по тегу `v*` (например `v0.0.1`) или вручную через
`workflow_dispatch` (в ручном режиме только собирает артефакты, без создания
релиза).

Сборка идёт на нативных runner'ах:

| Платформа | Runner | Команда | Архив |
|---|---|---|---|
| Linux x86_64 | `ubuntu-latest` | `cargo build --release --locked --workspace --target x86_64-unknown-linux-gnu` | `ElectricCraft-<ver>-linux-x86_64.tar.gz` |
| Windows x86_64 | `windows-latest` | `cargo build --release --locked --workspace --target x86_64-pc-windows-msvc` | `ElectricCraft-<ver>-windows-x86_64.zip` |
| macOS universal | `macos-latest` | сборка под `aarch64-apple-darwin` и `x86_64-apple-darwin`, затем `lipo -create` | `ElectricCraft-<ver>-macos-universal.tar.gz` |

Упаковка выполняется скриптом `scripts/package.py`: внутрь архива попадают
`electriccraft`, `ec`, `README.md`, `LICENSE`, `TESTING.md`, `AGENTS.md`,
`docs/format-notes.md` и `samples/`. На Linux/macOS добавляется
`run-electriccraft.sh`. Проверить упаковку локально:

```bash
python3 scripts/package.py --platform linux-x86_64 --bin-dir target/release --out-dir /tmp/ec-pkg
```

При пуше тега `v*` job `release`:

1. скачивает все архивы;
2. проверяет, что версия тега совпадает с `[workspace.package].version` в
   `Cargo.toml`;
3. создаёт `SHA256SUMS.txt`;
4. публикует GitHub Release `ElectricCraft v<version>` с архивами и
   контрольными суммами (повторный запуск обновляет существующий релиз).

### Как выпустить новую версию

1. Обновить версию в `Cargo.toml` (`[workspace.package] version`), при
   необходимости `Cargo.lock`.
2. Прогнать `cargo test --locked --workspace` и `cargo build --release --locked --workspace`.
3. Закоммитить изменения и поставить тег:
   ```bash
   git tag v0.0.1
   git push origin v0.0.1
   ```
4. Дождаться job'ов `Release` в GitHub Actions; проверить, что в релизе есть три
   архива и `SHA256SUMS.txt`.

## Ограничения текущей упаковки

- Windows-архив — переносимый `.zip` с `.exe`, без MSI/подписи Authenticode.
- macOS-архив — неподписанный универсальный бинарник (без Developer ID /
  notarization); Gatekeeper может попросить подтверждение при первом запуске.
- Linux-архив — `tar.gz`; `.deb`/`.rpm`/AppImage/Flatpak пока не собираются.
- Это важно для добавления в каталог ArtCraft Launcher — см.
  [`ARTCRAFT.md`](ARTCRAFT.md).

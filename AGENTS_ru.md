# AGENTS.md — заметки для разработчиков и кодинг-агентов

Проект: **ElectricCraft** — нативное Rust-приложение (eframe/egui/wgpu) для
просмотра и редактирования электрических схем, совместимое с файлами
Electronics Workbench 5.12 (`.ewb`), с собственным форматом `.ecsch`,
смешанным симулятором и виртуальными приборами.

Автор и правообладатель: **TurboSosiska304**.
Лицензия: **MPL-2.0** (см. `LICENSE`).
Английская версия: [`AGENTS.md`](AGENTS.md).

## Статус

Ранняя предрелизная версия `0.0.3`. Это не стабильный релиз: формат `.ecsch`,
поведение UI, CLI и экспериментальный MCP-сервер могут меняться без обратной
совместимости. Не обещайте пользователям стабильность или полноту поддержки
EWB 5.12.

## Быстрые команды

```bash
cargo test                       # все тесты workspace
cargo build --release            # релизная сборка
cargo run -p ec-app -- <file>    # запустить GUI с .ewb / .ecsch
cargo run -p ec-cli -- --help    # CLI
dist/ec check <dir> -v           # проверить корпус .ewb
dist/ec mcp                      # экспериментальный MCP over stdio (preview)
./run-electriccraft.sh <file>    # запуск из dist/
```

Релизные бинарники кладутся в `dist/electriccraft` и `dist/ec`. Если старый
бинарник запущен, заменяйте файл атомарно: копия в `.new`, затем `mv -f`.

## Структура

```text
crates/
  ec-core/  модель схемы, каталог компонентов, геометрия выводов,
            форматирование номиналов, формат проекта .ecsch, net extraction
  ec-ewb/   контейнер .ewb (EncryptionType 0/1/2, PKWARE DCL, CRC-32),
            дерево Project_5_1 и конвертация в/из модели
  ec-sim/   MNA-солвер DC/transient, нелинейные элементы, цифровая логика
  ec-cli/   бинарник `ec`: импорт/экспорт, проверка корпуса, симуляция, MCP
  ec-app/   бинарник `electriccraft`: egui-интерфейс, отрисовка символов,
            редактор, приборные окна Word Generator / Logic Analyzer,
            настройки и локализация (settings.rs)
samples/    стартовые .ecsch-схемы
docs/       заметки о формате, сборке/ArtCraft и скриншоты
artcraft/   метаданные листинга Crafting Hub / ArtCraft Launcher
assets/     варианты иконки и выбранная иконка приложения по умолчанию
installer/  Linux .desktop, Windows WiX .wxs, macOS Info.plist
scripts/    скрипты упаковки релизов
dist/       собранные релизные бинарники
```

## Правила изменений

- Сначала запускайте `cargo test`; меняйте код небольшими проверяемыми шагами.
- Не ломайте побайтовый round-trip документа `.ewb`: тесты корпуса должны
  оставаться зелёными. Неизвестные поля дерева `Project_5_1` сохраняются.
- Символы и геометрия выводов сверяются с оригинальным EWB 5.12 (скриншоты
  под Wine), а не только с JSON-корпусом. При проверке открывайте не больше
  1–2 окон EWB одновременно и закрывайте Wine после съёмки. Синие подписи
  EWB — `rgb(127,127,255)`; у лампы `values[0]` — мощность (W), `values[1]` —
  напряжение (V); у ключа `status` 1/2 выбирает pin 1/pin 2.
- Новые UI-строки, которые видит пользователь, добавляйте с парой
  English/Русский через `settings::tr(lang, en, ru)`. Язык и стиль символов
  сохраняются в `$XDG_CONFIG_HOME/electriccraft/settings.json` (или
  `~/.config/electriccraft/settings.json`; путь можно переопределить
  `EC_CONFIG`).
- Настройки и язык должны применяться сразу, без перезапуска. В настройках
  есть режим управления схемой: `Separate` (Выбор двигает/разводит провода,
  Провод соединяет) и `Combined` (в Выборе можно и двигать корпуса, и кликать
  вывод→вывод для проводов). Питание схемы — переключатель `ON/OFF` в правом
  верхнем углу; `ON` запускает выбранный режим симуляции (чисто цифровая схема
  автоматически получает `Digital`), `OFF` очищает результат.
- Виртуальные приборы: Function Generator (`Instrument(2)`) хранит настройки в
  `Component.values = [форма(0 синус,1 прямоугольник,2 треугольник), амплитуда,
  частота, DC-смещение]` (COM = pin1, + = pin2, − = pin0); MultiMeter
  (`Instrument(3)`) хранит режим в `values[0]` (`0` В, `1` А, `2` Ом) и в
  режиме тока добавляет ветвь амперметра; Oscilloscope (`Instrument(4)`)
  использует выводы 0..3 как каналы пробников. Сохраняйте эти соглашения в
  `.ecsch` при доработке netlist/UI.
- MCP-сервер (`ec mcp`) — экспериментальный preview для агентных интеграций.
  В документации явно указывайте его нестабильность и не обещайте SLA.
- Не добавляйте в репозиторий проприетарные бинарники EWB, ключи или
  извлечённые ресурсы; `.ewb`-корпус для проверки лежит вне проекта.
- Автор в Cargo.toml, LICENSE и новых файлах — только `TurboSosiska304`.
- Комментарии и документация — по делу; не оставляйте отладочный вывод.
- Основная документация — на английском (`README.md`, `TESTING.md`,
  `AGENTS.md`, `docs/*.md`); русские версии лежат в `*_ru.md` и должны
  обновляться синхронно при изменении поведения, пакетов или метаданных.

## Релиз и упаковка

- CI: `.github/workflows/ci.yml` (тесты Linux/Windows/macOS и кросс-проверка
  компиляции). CD: `.github/workflows/release.yml` по тегам `v*` собирает
  Linux `tar.gz`/`.deb`/`.rpm`, Windows `zip`/`.msi`, macOS universal
  `tar.gz`/`.dmg` (open-only, без Developer ID), `SHA256SUMS.txt` и публикует
  GitHub Release.
- Перед тегом поднимите `[workspace.package].version` в `Cargo.toml`, прогоните
  тесты, пересоберите бинарники в `dist/`, обновите имена файлов в
  `artcraft/listing.json`.
- macOS остаётся open-only (`mac_team = None` в
  `artcraft/launcher-entry.toml`), пока нет Apple Developer ID. Не заявляйте об
  установке macOS через ArtCraft Launcher.
- См. `docs/BUILDING_ru.md` и `docs/ARTCRAFT_ru.md` (английские версии —
  `docs/BUILDING.md`, `docs/ARTCRAFT.md`).

## Форматы

- `.ewb` — контейнер и дерево `Project_5_1`/`Project`; ось Y направлена вверх,
  рендерер переворачивает её через `Xf`.
- `.ecsch` — JSON `electriccraft-schematic` v1; `pins` хранит явные смещения
  выводов после редактирования/поворота, `custom_color` — необязательный RGB.
  `Wire` может иметь `free_from`/`free_to: Option<Point>` — отсоединённый конец
  провода (провод остаётся, но не даёт соединения в `nets()`/симуляторе;
  `.ewb`-экспорт такие провода пропускает).
- Инструменты EWB: `2` Function Generator, `3` MultiMeter, `4` Oscilloscope,
  `5` Bode Plotter, `6` Word Generator, `7` Logic Analyzer.
- Цвета пробников: `ProbeR` красный, `Probe` зелёный, `ProbeB` синий.

## Известные ограничения

- Не моделируются `ANALOG:*` макроблоки (555, макромодели ОУ), MOSFET/JFET,
  управляемые источники и последовательностные цифровые ячейки (`DN`, `JK`,
  счётчики); они выдают предупреждения. Комбинационные `HA`/`FA` работают.
- Интерактивны окна Word Generator, Logic Analyzer, Function Generator,
  MultiMeter и Oscilloscope; Bode Plotter пока только символ.
- Экспорт `.ewb` проверяется самим ElectricCraft; автоматической проверки
  открытия в оригинальном EWB 5.12 нет.
- Перенесены и сверены с EWB библиотечные символы `AD/DA/VDA`, `Seg7D`, `Mono`,
  `POT`, `FWB`, `POLY`, `MULT`, `BEEPER`, `POLCAP`, `DIAC`, `TRIAC`, `SCR`,
  `AM`, `BAR`, `DBAR`, `VARL`, `LOTRA`, `TRANS`, `CHIP:74151/7493/74181/count`,
  а также встроенные `Switch/Time-delay/Transformer/Relay/Diode/Zener/LED/
  Ampere/Voltmeter/Bulb`, JFET `22/23`, MOSFET `24..=31` (3- и 4-выводные) и
  `35` CCVS. Остальные `CHIP:*`/`ANALOG:*`, управляемые источники `32..=34`,
  управляемые ключи `36/37` и часть экзотических встроенных элементов ещё
  требуют отдельной сверки.
- Экспериментальные CLI/MCP-интерфейсы могут меняться.

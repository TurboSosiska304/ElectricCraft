# Заметки о формате `.ewb` (EWB 5.12)

Английская версия: [`format-notes.md`](format-notes.md).

Сводка знаний, по которым реализован `ec-ewb`. Формат восстановлен
реверс-инжинирингом; реализация в проекте — собственная, на Rust.

## Контейнер

Заголовок — текст Latin-1 с CRLF:

```text
Electronics Workbench Circuit File
Version: 5
Charset: ANSI
Description:
"<описание>" 
<пустая строка>
EncryptionType: 2
UsingVectorGraphics: 0
```

Для `EncryptionType` 1 и 2 сразу после заголовка идёт `/` и закодированное
тело. Для `EncryptionType: 0` тела идёт сразу открытым текстом без `/`.

### EncryptionType 0

Дерево `Project_5_1` / `Project` в открытом виде.

### EncryptionType 1

Тело разбито на строки; каждая строка — hex-подобные пары символов
`((b >> 4) + 'A', (b & 15) + 'A')`. Блок до 32 байт (сначала хвостовой
остаток длины `len % 32`, затем блоки по 32 байта) преобразуется так:

1. байты блока переворачиваются;
2. каждое 32-битное little-endian слово XOR-ится с `len(файла)` и 4-байтным
   словом скользящего ключа `"In the Big Inning, the Jays hit a homer\0"`;
   смещение ключа увеличивается на 1 на слово и сбрасывается после 36 (0..36).

### EncryptionType 2

1. Документ режется на куски по 1024 байта.
2. Каждый кусок сжимается PKWARE DCL (`implode`, 2 байта заголовка:
   literal mode 0, dictionary code 4; биты LSB-first; literal — флаг 0 + 8 бит;
   match — флаг 1 + символ длины по таблице + доп. биты + символ расстояния по
   таблице + доп. биты; конец блока — длина 519, т.е. биты `1 0000000 11111111`).
3. Каждый байт сжатого блока кодируется парой:
   `c1 = (b >> 3) + 0x30`, `c2 = ((b & 7) << 2) + 0x30`.
4. После каждого блока — `$`. Потом `!` и 8 hex-цифр контрольной суммы.
5. Строки переносятся после каждых 65 символов (включая `$`, `!` и hex).
6. Контрольная сумма — XOR стандартных CRC-32 (IEEE) каждого распакованного
   куска.

## Документ

Текст Latin-1 с CRLF, отступ — два пробела, у полей и открывающих скобок
есть хвостовой пробел, у закрывающей `}` — нет. Корень `Project_5_1`:

```text
Project_5_1
  CircuitHeader { ... }
  Circuit
    Preferences { ... }
    Elements
      Comp { PartNum, Position, Value, ModelUnits, Common { RefID }, ModelName, Status, ... }
      Instrument { PartNum, Pos }
      ExtComp { Name "ANALOG:clock", Position, Value, ModelUnits, Common { RefID }, Data, ModelName, Status }
    Wires
      wire { pos i:4 a pa b pb, segs i:2N d1 n1 ..., colour, wire_id, node_p, x_factor, y_factor }
```

- `Position`/`Pos`: `i:3 rot x y`; поворот — код 0..7.
- `Value`: массив `r`; смысл и единицы (через `ModelUnits`) зависят от детали:
  резистор `[Ω, kΩ, MΩ]`, конденсатор `[pF, nF, µF, mF]`,
  батарея `[µV, mV, V, kV]`, и т.п.
- `wire.pos`: индексы элементов `(a, pa, b, pb)` в порядке блоков
  `Comp`/`Instrument`/`ExtComp`.
- `segs`: пары `(код направления, длина)`. Направления: 1=+x, 2=+y, 4=-x,
  8=-y; диагонали 3, 6, 9, 12. Маршрут отсчитывается от вывода `a`.
- Абсолютная позиция вывода: `Position + offset(PartNum, rot, pin)`.
  Таблица смещений — в `crates/ec-core/src/catalog.rs`. Для `ExtComp` и
  `Instrument` координаты выводов восстанавливаются из маршрутов проводов
  (`Schematic::derive_pins`).
- `NODE` (PartNum 39) — точка соединения; `CONNECTOR` (PartNum 9) — клемма
  с четырьмя выводами-«ромбом».

## Полезные источники

- `okiner7/ewb-mcp` (MIT) — описание режимов контейнера и кодек.
- `akostt/ewb_mcp` (MIT) — описание дерева `Project_5_1`, каталог PartNum и
  геометрия выводов.
- Файлы `EWB512/`, `labs_for_tests/` — корпус для проверки кодека.


## Собственный формат `.ecsch`

JSON-документ:

```json
{
  "format": "electriccraft-schematic",
  "version": 1,
  "description": "...",
  "schematic": {
    "name": "…",
    "components": [ { "id": 0, "kind": {"Builtin": 1}, "ref_id": "R1",
                      "position": {"x": 100, "y": 100}, "rotation": 0,
                      "pins": [[0, -20, -10], [1, 40, -10]],
                      "values": [1.0, 0, 0, 0, 0], "model_units": [1, 0, 0, 0, 0],
                      "model_name": "", "label": null, "status": 0 } ],
    "wires": [ { "from": {"element": 0, "pin": 0}, "to": {"element": 1, "pin": 1},
                 "segments": [[1, 40], [2, 20]], "color": 0,
                 "wire_id": 0, "node": "0", "x_factor": 1.0, "y_factor": 1.0,
                 "custom_color": 15924971 } ]
  }
}
```

- `pins` присутствует у компонентов, созданных/повёрнутых в редакторе, и
  хранит явные смещения выводов; у импортированных компонентов его нет —
  используются таблица каталога и выводы, восстановленные из проводов.
- `free_from` / `free_to` — необязательные мировые координаты отсоединённого
  конца провода: провод остаётся на листе и хранит маршрут, но его разомкнутый
  конец не участвует в цепях/симуляции. В `.ewb` такие провода не выгружаются.
- `custom_color` — необязательный RGB (`0xRRGGBB`) кастомного цвета провода;
  если задан, он перекрывает индекс `color` (0..9 — базовые цвета, 10 —
  кастомный слот). В `.ewb` произвольный цвет не представим, поэтому при
  экспорте записывается только `colour`.
- `derived_pins` в файл не пишутся и пересчитываются при загрузке.
- Экспорт в `.ewb` собирает минимальный `Project_5_1` (блоки `CircuitHeader`,
  `Circuit/Preferences`, `Elements`, `Wires`) и кодирует его как
  EncryptionType 2. Провода с `free_from`/`free_to` пропускаются.

# Варианты иконки ElectricCraft

Четыре концепта иконки 512×512, нарисованные для ElectricCraft в одном
семействе скруглённых квадратов, чтобы они хорошо смотрелись в меню Linux,
меню «Пуск»/MSI Windows и Dock/Finder macOS. Английская версия:
[`README.md`](README.md).

![Контактный лист вариантов иконки](preview.png)

| Вариант | Файл | Концепция |
|---|---|---|
| A — Circuit Bolt | [`icon-a-circuit-bolt.svg`](icon-a-circuit-bolt.svg) / `.png` | Скруглённый квадрат с градиентом от глубокого синего к голубому, белая молния, светящиеся дорожки цепи с контактными площадками. Хорошо читается в 16–32 px и совпадает с синими подписями/акцентами приложения. |
| B — Chip & Bolt | [`icon-b-chip-bolt.svg`](icon-b-chip-bolt.svg) / `.png` | Индиго-фон, корпус микросхемы с бирюзовой обводкой и выводами, жёлтая молния. Сильный «электронный» образ; мельче выглядит загруженнее. |
| C — Terminal E | [`icon-c-terminal-e.svg`](icon-c-terminal-e.svg) / `.png` | Буква **E** из печатных дорожек с контактными площадками и оранжево-жёлтой искрой. Самый буквальный монограмм «ElectricCraft»; искра ломает силуэт в малом размере. |
| **D — Signal Probe** (выбран по умолчанию) | [`icon-d-signal-probe.svg`](icon-d-signal-probe.svg) / `.png` | Сетка осциллографа, где прямоугольный импульс плавно перетекает в полуволну синусоиды (без промежутка между П-образным участком и синусом; вместе они образуют стилизованную E), красно-синие точки пробников. |

## Выбранная иконка и файлы для пакетов

Вариант **D** используется как иконка упаковки по умолчанию: прямоугольный
импульс и синусоида объединены в одну непрерывную волну без промежутка.
Исходные SVG остаются редактируемыми оригиналами; для замены иконки
достаточно заменить `assets/icons/electriccraft*` и перепаковать:

- `assets/icons/electriccraft.png` — PNG 512×512 для Linux `.desktop`, метаданных
  листинга Crafting Hub / Launcher (требование ≤256 KiB).
- `assets/icons/electriccraft-1024.png` — исходник 1024×1024, из которого
  macOS-скрипт упаковки собирает `.icns` через `sips` + `iconutil`.
- `assets/icons/electriccraft.ico` — многоразмерный ICO 256/128/64/48/32/16 для
  Windows MSI и ярлыков в меню «Пуск»/на рабочем столе.

## Пересборка

```bash
for name in icon-a-circuit-bolt icon-b-chip-bolt icon-c-terminal-e icon-d-signal-probe; do
  rsvg-convert -w 512 -h 512 "assets/icons/proposals/$name.svg" \
    -o "assets/icons/proposals/$name.png"
done
magick montage assets/icons/proposals/icon-*.png -tile 2x2 -geometry 256x256+24+24 \
  -background '#0f172a' assets/icons/proposals/preview.png
# иконка по умолчанию:
rsvg-convert -w 512 -h 512 assets/icons/proposals/icon-d-signal-probe.svg \
  -o assets/icons/electriccraft.png
rsvg-convert -w 1024 -h 1024 assets/icons/proposals/icon-d-signal-probe.svg \
  -o assets/icons/electriccraft-1024.png
magick assets/icons/electriccraft.png -define icon:auto-resize=256,128,64,48,32,16 \
  assets/icons/electriccraft.ico
```

`preview.png` нужен только для просмотра и не входит в установочные пакеты.

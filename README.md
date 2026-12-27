# OpenBSS 0.9.0

Ядро HTML, DOM, CSS, разметки и отрисовки на Rust 2024 для Linux. Окно — GTK 4, графика — Cairo, текст — Pango, декодирование PNG/JPEG — GdkPixbuf. На Arch Linux для сборки нужны `rust`, `pkgconf`, `gtk4`, `pango`, `gdk-pixbuf2` и `cairo`, на Debian/Ubuntu — современный Rust, `pkg-config` и `libgtk-4-dev`. Для совпадения с демо нужны шрифты DejaVu.

Из каталога проекта:

```sh
./openbss                     # встроенная страница в окне
./openbss demo.html           # открыть локальный HTML в UTF-8
./openbss https://example.org/
./openbss examples/interactive.html  # изменение DOM, события и адаптивная форма
./openbss --png site.png https://example.org/
./openbss --window --width 800 --height 600 demo.html
./openbss --png page.png --width 1024 demo.html
./openbss --dom demo.html     # дерево DOM
./openbss --tokens demo.html  # список токенов
./openbss --styles            # итоговые стили элементов демо
./openbss --layout --width 360 --height 640 demo.html
./openbss --layout --width 1024 --wireframe схема.svg demo.html
./openbss --styles demo.html --css custom.css  # добавить свой локальный CSS
./openbss --css-tokens src/css/ua.css          # токены CSS
echo '<p>Привет &amp; Rust' | ./openbss -
echo 'function sq(x) { return x*x; } console.log(sq(9));' | ./openbss --js -
```

Сборка: `cargo build --release --locked` или `make release` с тестами и Clippy. Новый исполняемый файл — `target/release/openbss`; для обновления копии в корне выполните `cp target/release/openbss ./openbss`.

## Сеть

Все входные режимы принимают HTTP/HTTPS. Нужны libcurl с TLS и системные корневые сертификаты (Debian: `libcurl4-openssl-dev libssl-dev ca-certificates`). `curl` проверяет сертификат и имя хоста; `url` разрешает ссылки с учётом редиректов и `<base>`, `encoding_rs` учитывает charset из Content-Type. Загрузчик обрабатывает `<link rel=stylesheet>` в порядке документа и PNG/JPEG. Сетевая страница не получает доступ к локальным файлам.

В окне введите адрес и нажмите Enter. Кнопки: назад, вперёд и обновить с очисткой кэша. Загрузка идёт в рабочем потоке; новая навигация отменяет предыдущую. Ошибка ресурса не прерывает показ страницы. История до 100 записей, кэш в памяти до 48 МиБ / 128 ответов (обычно 60 с, учитываются max-age, no-store и no-cache). До 8 перенаправлений, 12 с на цепочку, до 8 МиБ на документ, 2 МиБ на CSS, 24 МиБ на изображение после распаковки HTTP. Бюджет дополнительных ресурсов — 96 запросов, 64 МиБ, 45 с. Cookies и дискового кэша нет.

## Окно и PNG

Клик открывает ссылку или активирует элемент управления. `Ctrl+L` из страницы переводит фокус в адресную строку. `Tab`/`Shift+Tab` обходят ссылки и поля. Ввод и Backspace редактируют конец текста; Enter отправляет GET-форму или активирует кнопку, пробел переключает флажок, клик или стрелки меняют вариант select. Поддерживаются группы radio, `disabled`, `readonly`, `maxlength`, маскирование пароля. Метод POST не поддерживается. У select нет выпадающего меню, у полей нет выделения и буфера обмена.

В API `Page::hit_test` учитывает прокрутку, фиксированные блоки, порядок покраски и обрезку. `Page::interact` принимает `events::Action`, возвращает события `click`, `change`, `submit`, URL перехода и признак изменения. После редактирования вызовите `reflow` перед отрисовкой.

Колесо мыши, полоса прокрутки, стрелки, пробел, Page Up/Down, Home и End перемещают страницу. При изменении размера окна пересчитывается разметка. Для просмотра с дополнительной таблицей стилей используйте `--window --css файл.css`. `--png` работает без дисплея: высота холста не меньше `--height`, длинный документ экспортируется целиком (до 48 Мп и 32767 px на сторону). `--width` без указания режима открывает режим `--layout` для совместимости с 0.3.

`paint::Page` хранит стили и изображения; `layout` учитывает размеры PNG и JPEG, `draw` рисует дерево на Cairo, `raster` возвращает поверхность для экспорта. Изображения загружаются из каталога HTML и подкаталогов. При недоступном файле выводится alt. Размеры задаются CSS или атрибутами width/height в пикселях. Встроенное демо включает обе иллюстрации. Примеры результата: `demo-1024.png` и `demo-360.png`.

## Разметка

`--layout` выводит дерево блоков, строк и фрагментов текста. Координаты x/y отсчитываются от левого верхнего угла окна, w/h включают рамки и padding. Размер области содержимого, если он отличается, указан после `content=`. Размер окна по умолчанию 1024×768 CSS-пикселей. `--wireframe файл.svg` сохраняет диагностическую схему: фиолетовый контур — блок, оранжевый — содержимое, зелёный — строка. Шрифты и переносы зависят от системы. Примеры: `demo-360.svg` и `demo-1024.svg`.

```rust
let doc = openbss::parse("<div style='width:50%'>Привет!</div>");
let styles = openbss::css::compute(&doc, &[]);
let tree = openbss::layout::compute(&doc, &styles, 800., 600.);
println!("{}", tree.dump(&doc));
```

Поддержаны обычный поток, проценты, min/max, box-sizing, рамки, центрирование через auto, схлопывание вертикальных отступов соседних блоков, строки, br, перенос по пробелам и базовый inline-block. Для Flexbox есть row/column и reverse, wrap, grow/shrink/basis, gap, order и выравнивание. Таблицы получают равные ширины ячеек в строке. Реализованы relative/absolute/fixed, z-index среди соседей и обрезка overflow. `input`, `select`, `textarea`, `button` имеют стили браузера. Ограничения: приближённые внутренние размеры flex, без colspan/rowspan, Grid, полной модели контекстов наложения и независимой прокрутки вложенных контейнеров.

`Page::reflow(width, height)` обновляет каскад и геометрию при изменении размеров, `layout` использует текущие стили. В `css::compute_at` можно явно задать viewport. Поддержаны `@media` и атрибут media для screen/all, min/max-width/height, orientation, списки через запятую и and. Фоны: один `url()` с repeat, center, cover/contain; адреса связанного CSS вычисляются относительно итогового URL таблицы. Pango учитывает веса, наклон, letter-spacing и word-spacing, разбирается базовая сокращённая запись `font`.

## Стили

`css::compute` возвращает таблицу свойств для каждого элемента. Сначала применяются правила браузера `src/css/ua.css`, затем блоки `<style>` и файлы `--css` по порядку, а также атрибуты `style`. Каскад учитывает `!important`, источник, специфичность и порядок. Поддержаны `inherit`, `initial`, `unset`, `currentColor`.

Селекторы: тег, `*`, `.class`, `#id`, `[attr]`, `[attr=value]`, `:root`, `:first-child`, `:last-child`, комбинации, списки, пробел, `>`, `+`, `~`. Значения: HEX, RGB/RGBA и часть имён цветов, единицы px, em, rem, %, pt, pc, in, cm, mm. Проценты, зависящие от контейнера, сохраняются до расчёта геометрии. Для `margin` и `padding` порядок сторон: верх, право, низ, лево.

```rust
let doc = openbss::parse("<style>p {color: #abc}</style><p id='msg'>Привет</p>");
let styles = openbss::css::compute(&doc, &[]);
assert_eq!(styles[&doc.get_element_by_id("msg").unwrap()]["color"], "#aabbcc");
```

```rust
let doc = openbss::parse("<p id='msg'>Привет, <b>мир</b>!");
let msg = doc.get_element_by_id("msg").unwrap();
assert_eq!(doc.text_content(msg), "Привет, мир!");
```

`tokenize` выделяет теги, атрибуты, текст, комментарии, инструкции и DOCTYPE. `parse` строит дерево по индексам, добавляет html/head/body, обрабатывает пустые элементы и часть пропущенных закрывающих тегов. `NodeId` используется только в документе, который его создал. `walk` обходит дерево в глубину; `by_tag` ищет по имени. Таблица `src/entities.tsv` получена из https://html.spec.whatwg.org/entities.json (имя без & и десятичные кодовые точки).

## JavaScript

`--js файл.js` и `js::evaluate(source, limits)` выполняют ограниченное подмножество JS с собственным лексером, AST и интерпретатором. Поддержаны let/var/const, числа, строки, булевы значения, null/undefined, выражения, функции и стрелки, if/else, while, for, break, continue, return и console.log. Области видимости упрощены до стека вызовов, нет классов, массивов, произвольных объектов, замыканий, модулей и асинхронности. У кода нет примитивов файловой системы, сети и запуска процессов.

По умолчанию: 64 КиБ исходного текста, 16384 токена, 100000 операций, 100 мс, бюджет 2 МиБ для строк, переменных и кода, ограниченная глубина. Бюджет учитывает выделения интерпретатора, это не лимит RSS всего процесса.

В `Page` после разбора документа выполняются до 32 встроенных классических `<script>` в порядке документа, с общим бюджетом. Внешние скрипты, `type=module` и вставка HTML не поддерживаются. `--dom` показывает исходное дерево, `--styles`, `--layout`, `--png` и окно — страницу после запуска скриптов. Ошибки и `console.log` доступны через `Page::script_messages()`.

Доступны `getElementById`, `querySelector`, `document.body`, `textContent`, `id`, `className`, `classList`, `value`, `checked`, `style.color` и другие свойства стилей, `getAttribute`/`setAttribute`/`removeAttribute`. `addEventListener`, `onclick`, `onchange`, `onsubmit` и одноимённые атрибуты работают с всплытием, `event.target`, `currentTarget`, `preventDefault()`. Новый бюджет на каждое событие, до 128 обработчиков, суммарный бюджет записей DOM — 8 МиБ. После событий GTK вызывает `reflow` при изменениях.

## Проверки

```sh
cargo test
cargo test --bin openbss -- --ignored  # тест окна, нужен графический сеанс
cargo test --test css -- --ignored  # локальные WPT: цвет в specificity-001..004 и 007
cargo clippy --all-targets -- -D warnings
cargo run --example html5lib -- ../LuchEngine/resources/html5lib-tests/tokenizer
```

Последняя команда выводит статистику, `DETAIL=1` включает подробности несовпадений. Используется внешний набор https://github.com/html5lib/html5lib-tests. При сборке 0.1.0 совпали 6649 из 6649 проверенных выходных последовательностей токенов. Пропущен 171 случай с initialStates или doubleEscaped. Адаптер читает массивы tests, не проверяет позиции и коды ошибок, XML-режим или построение DOM.

Ограничения: упрощённое восстановление HTML, глубина стека элементов до 512, без SVG, MathML и полной обработки script. Весь вход и дерево хранятся в памяти. CSS реализован частично: нет переменных и `calc()`. `border-radius` принимает одно значение, сложные рамки упрощаются до сплошных.

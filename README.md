# OpenBSS 0.3.0

Ядро HTML, DOM, CSS и разметки на Rust 2024 для Linux. Для измерения текста используется системный Pango через `pangocairo`. На Arch Linux для сборки нужны `rust`, `pkgconf`, `pango` и `cairo`, на Debian/Ubuntu — современный Rust, `pkg-config`, `libpango1.0-dev` и `libcairo2-dev`. `serde_json` нужен для тестового адаптера.

Из каталога проекта:

```sh
./openbss                     # встроенный пример → DOM
./openbss demo.html           # локальный файл UTF-8 → DOM
./openbss --tokens demo.html  # список токенов
./openbss --styles            # итоговые стили элементов демо
./openbss --layout --width 360 --height 640 demo.html
./openbss --layout --width 1024 --wireframe схема.svg demo.html
./openbss --styles demo.html --css custom.css  # добавить свой локальный CSS
./openbss --css-tokens src/css/ua.css          # токены CSS
echo '<p>Привет &amp; Rust' | ./openbss -
```

Сборка: `cargo build --release --locked`. Новый исполняемый файл находится в `target/release/openbss`. Копия `./openbss` в архиве — готовая сборка версии 0.3.0.

## Разметка

`--layout` выводит дерево блоков, строк и фрагментов текста. Координаты x/y отсчитываются от левого верхнего угла окна, w/h включают рамки и padding. Размер области содержимого, если он отличается, указан после `content=`. Размер окна по умолчанию 1024×768 CSS-пикселей. `--wireframe файл.svg` сохраняет диагностическую схему: фиолетовый контур — блок, оранжевый — содержимое, зелёный — строка. Шрифты и переносы зависят от системы. Примеры: `demo-360.svg` и `demo-1024.svg`.

```rust
let doc = openbss::parse("<div style='width:50%'>Привет!</div>");
let styles = openbss::css::compute(&doc, &[]);
let tree = openbss::layout::compute(&doc, &styles, 800., 600.);
println!("{}", tree.dump(&doc));
```

Поддержаны обычный поток, размеры в процентах, min/max, box-sizing, рамки, центрирование через auto, схлопывание вертикальных отступов соседних блоков, строки, br, перенос по пробелам, базовый inline-block. Строчные элементы представлены фрагментами текста. Выравнивание по базовой линии, отступы строчных фрагментов, схлопывание отступов родителя и потомка, Flexbox, Grid, таблицы и позиционирование пока не реализованы.

## Стили

`css::compute` возвращает таблицу из 37 свойств для каждого элемента. Сначала применяются правила браузера `src/css/ua.css`, затем блоки `<style>` и файлы `--css` по порядку, а также атрибуты `style`. Каскад учитывает `!important`, источник, специфичность и порядок. Поддержаны `inherit`, `initial`, `unset`, `currentColor`.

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

## Проверки

```sh
cargo test
cargo test --test css -- --ignored  # локальные WPT: цвет в specificity-001..004 и 007
cargo clippy --all-targets -- -D warnings
cargo run --example html5lib -- ../LuchEngine/resources/html5lib-tests/tokenizer
```

Последняя команда выводит статистику, `DETAIL=1` включает подробности несовпадений. Используется внешний набор https://github.com/html5lib/html5lib-tests. При сборке 0.1.0 совпали 6649 из 6649 проверенных выходных последовательностей токенов. Пропущен 171 случай с initialStates или doubleEscaped. Адаптер читает массивы tests, не проверяет позиции и коды ошибок, XML-режим или построение DOM.

Ограничения: упрощённое восстановление HTML, глубина стека элементов до 512, без специальных алгоритмов таблиц, SVG, MathML и полной обработки script. Весь вход и дерево хранятся в памяти. CSS реализован частично: нет переменных, `calc()`, медиазапросов и автоматической загрузки `<link>`. Полноценной отрисовки страниц, загрузки URL и исполнения JavaScript пока нет.

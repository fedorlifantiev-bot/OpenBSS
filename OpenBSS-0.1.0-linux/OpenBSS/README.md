# OpenBSS 0.1.0

Ядро HTML на Rust 2024 для Linux. Библиотека и консольная утилита используют только стандартную библиотеку. `serde_json` нужен для тестового адаптера.

Из каталога проекта:

```sh
./openbss                     # встроенный пример → DOM
./openbss demo.html           # локальный файл UTF-8 → DOM
./openbss --tokens demo.html  # список токенов
echo '<p>Привет &amp; Rust' | ./openbss -
```

Сборка: `cargo build --release --locked`. Новый исполняемый файл находится в `target/release/openbss`. Копия `./openbss` в архиве — готовая сборка версии 0.1.0.

```rust
let doc = openbss::parse("<p id='msg'>Привет, <b>мир</b>!");
let msg = doc.get_element_by_id("msg").unwrap();
assert_eq!(doc.text_content(msg), "Привет, мир!");
```

`tokenize` выделяет теги, атрибуты, текст, комментарии, инструкции и DOCTYPE. `parse` строит дерево по индексам, добавляет html/head/body, обрабатывает пустые элементы и часть пропущенных закрывающих тегов. `NodeId` используется только в документе, который его создал. `walk` обходит дерево в глубину; `by_tag` ищет по имени. Таблица `src/entities.tsv` получена из https://html.spec.whatwg.org/entities.json (имя без & и десятичные кодовые точки).

## Проверки

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --example html5lib -- ../LuchEngine/resources/html5lib-tests/tokenizer
```

Последняя команда выводит статистику, `DETAIL=1` включает подробности несовпадений. Используется внешний набор https://github.com/html5lib/html5lib-tests. При сборке 0.1.0 совпали 6649 из 6649 проверенных выходных последовательностей токенов. Пропущен 171 случай с initialStates или doubleEscaped. Адаптер читает массивы tests, не проверяет позиции и коды ошибок, XML-режим или построение DOM.

Ограничения: упрощённое восстановление HTML, глубина стека элементов до 512, без специальных алгоритмов таблиц, SVG, MathML и полной обработки script. Весь вход и дерево хранятся в памяти. CSS, отрисовки, загрузки URL и исполнения JavaScript в этой версии нет.

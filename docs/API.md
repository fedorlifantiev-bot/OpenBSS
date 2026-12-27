# OpenBSS 1.x — публичный API Rust

OpenBSS можно использовать как библиотеку для разбора HTML, расчёта CSS, разметки,
отрисовки и обработки событий. Примеры ниже выполняются командой `cargo test --locked`.
Справочник по типам и методам: `cargo doc --locked --no-deps --open`.

Для приложения в соседнем каталоге добавьте в `Cargo.toml`:

```toml
[dependencies]
openbss = { version = "1", path = "../OpenBSS" }
```

В ветке 1.x публичные типы, поля, варианты перечислений и сигнатуры следуют SemVer.
Изменения с нарушением совместимости требуют новой основной версии. API рассчитан на
компиляцию из исходников. Текст ошибок, `Debug`, диагностические дампы, SVG-схемы,
внутренний протокол рендерера и побайтовое совпадение пикселей между системами
не входят в контракт. Шрифты и версии Pango влияют на метрики текста.

## Разбор без скриптов и ввода-вывода

`tokenize` выдаёт HTML-токены, `parse` строит `Document` из UTF-8 с восстановлением
после ошибок. `css::compute_at` учитывает встроенные и переданные таблицы стилей.
`layout::compute` использует готовые стили. Для собственных размеров изображений
есть `layout::with_images`. Размеры и координаты задаются в CSS-пикселях.

```rust
use openbss::{css, layout, parse};

let doc = parse("<main id='card'>Привет, <b>мир</b>!</main>");
let card = doc.query_selector("body > #card").unwrap();
assert_eq!(doc.text_content(card), "Привет, мир!");
let sheet = css::Stylesheet::parse("main { width: 50vw; color: #123 }");
let styles = css::compute_at(&doc, &[sheet], 640., 480.);
let tree = layout::compute(&doc, &styles, 640., 480.);
assert_eq!(styles[&card]["color"], "#112233");
assert_eq!(tree.element_rect(card).unwrap().width, 320.);
```

`NodeId` действителен только в создавшем его документе. `walk(root)` включает
корень и возвращает узлы в порядке дерева с глубиной от нуля. `set_attr` принимает
`None` для удаления атрибута. `set_text_content` заменяет содержимое текстом без
разбора HTML. Индексы отсоединённых узлов сохраняются, но поиск от корня их не видит.
В `css::StyleMap` есть записи для элементов, а не для текстовых узлов. Для проверки
необязательных ключей используйте `get`. Нельзя смешивать идентификаторы, стили и
деревья разных документов: обращение по неверному индексу может вызвать панику.

## Страница, события и PNG

`paint::Page::new` принимает готовый DOM, дополнительные стили и необязательный
каталог локальных ресурсов. Сеть при таком создании отключена. `Page::new`,
`Page::from_loaded` и `css::compute` используют начальное окно 1024×768. Если известен
другой размер, `Page::from_loaded_at` сразу рассчитывает правильный каскад.
При создании `Page` один раз выполняются поддерживаемые встроенные скрипты.

```rust
use openbss::{events::Action, net::{Loader, Source}, paint::Page};

fn main() -> Result<(), String> {
    let html = r#"<button onclick="this.textContent='Готово'">Старт</button>"#;
    let data = Loader::default().load(Source::inline(html), &|| false)?;
    let mut page = Page::from_loaded_at(data, &[], 320., 180.);
    let mut tree = page.layout(320., 180.);
    let button = page.doc.query_selector("button").unwrap();
    let r = tree.element_rect(button).unwrap();
    let hit = page.hit_test(&tree, r.x + 2., r.y + 2., 0.).unwrap();
    let update = page.interact(Action::Click(hit));
    if let Some(error) = update.error { return Err(error); }
    if update.changed { tree = page.reflow(320., 180.); }
    assert_eq!(page.doc.text_content(button), "Готово");
    let mut png = Vec::new();
    page.raster(&tree)?.write_to_png(&mut png).map_err(|e| e.to_string())?;
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    Ok(())
}
```

- `layout` применяет текущие стили. После изменения DOM, размера окна или при
  `Update::changed` замените дерево результатом `reflow`. Этот метод повторно
  связывает уже загруженные изображения, пересчитывает CSS и геометрию без сети
  и без перезапуска скриптов. Для новых внешних ресурсов заново загрузите документ.
- `draw_scrolled` и `hit_test` принимают одинаковую вертикальную прокрутку.
  Точка указателя задаётся относительно видимого окна. `element_rect` возвращает
  первый фрагмент элемента при нулевой прокрутке. `raster` рисует весь документ.
- `interact` синхронно вызывает обработчики. `Update::events` содержит события в
  порядке отправки, `navigate` — запрос на переход. Библиотека сама по нему не
  переходит. Перед загрузкой следующей страницы проверьте URL через `Source::follow`
  и примените политику приложения. `script_messages()` возвращает журнал скриптов.

## Загрузка и граница доверия

`net::Loader` — блокирующий загрузчик с кэшем на сеанс. `Source::address` проверяет
HTTP(S)-адрес, `Source::file` принимает путь к локальному файлу, `Source::inline` —
строку, `Source::demo` — встроенное демо. `Loader::load` читает документ и доступные
ресурсы. `Loaded::source.url` учитывает редиректы, `Loaded::base` — ещё и `<base>`.
Ошибка документа возвращается через `Err(String)`, ошибки ресурсов — в `warnings`.
Прочитайте предупреждения до передачи `Loaded` в `Page`. Загрузку можно вынести в
рабочий поток и передать `Loaded` в поток отрисовки до создания `Page`.

Для отдельного HTTP-ответа используйте `get` или `fetch` с лимитом в байтах.
Функция отмены `fetch` и `load` возвращает `true` для остановки. При использовании
`with_transport` собственный транспорт отвечает за TLS, редиректы, кэш и тайм-ауты;
проверки отмены выполняются до и после вызова, не прерывая его изнутри.

**Библиотека работает в процессе вызывающего приложения.** `Loader::load` может
запрашивать HTTP(S)-ресурсы, в том числе из локального HTML. Для изолированной
обработки сетевой страницы используйте исполняемый файл `openbss` с HTTP(S)-URL.
Обычные вызовы `parse`, `Page` и `js::evaluate` не запускают Bubblewrap.

## Отдельное выполнение JavaScript

`js::evaluate` создаёт новое окружение без DOM и возвращает строковое представление
последнего результата и сообщения `console.log`. Ошибки разбора, выполнения и выхода
за лимиты возвращаются через `Err(String)`. Для скриптов с DOM используйте `Page`.

```rust
use openbss::js::{Limits, evaluate};

let limits = Limits { steps: 1_000, ..Limits::default() };
let output = evaluate("const sq = x => x*x; console.log('ok'); sq(9)", limits).unwrap();
assert_eq!(output.value, "81");
assert_eq!(output.log, ["ok"]);
assert!(evaluate("while (true) {}", limits).is_err());
```

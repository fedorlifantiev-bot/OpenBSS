# Матрица совместимости OpenBSS 1.0.0

В таблицах перечислено реализованное подмножество стандартов. «Есть» относится к конкретной возможности в строке. «Частично» означает, что поведение отличается от браузерного в указанных случаях. Ссылки на стандарты задают ориентиры реализации, а не заявляют прохождение всех тестов соответствующего стандарта.

## HTML, DOM и загрузка

Ориентиры: [HTML Living Standard](https://html.spec.whatwg.org/multipage/), [DOM](https://dom.spec.whatwg.org/), [URL](https://url.spec.whatwg.org/), [Encoding](https://encoding.spec.whatwg.org/), [HTTP](https://www.rfc-editor.org/rfc/rfc9110) и [HTTP Caching](https://www.rfc-editor.org/rfc/rfc9111).

| Возможность | Статус | Границы реализации | Проверка |
|---|---|---|---|
| Теги, текст, атрибуты, комментарии, DOCTYPE, ссылки на символы | Есть | Весь вход в памяти, имена HTML нормализуются в ASCII | `engine`, html5lib |
| Режимы текста и построение дерева | Частично | Неявные `html`, `head`, `body`, пустые элементы, закрытие `p`, `li`, ячеек и `option`; упрощены восстановление после ошибок и `script`, стек до 512 элементов | `engine` |
| Поиск и изменение DOM | Частично | `id`, тег, первый элемент по CSS-селектору, атрибуты и текст. Удалённые поддеревья сохраняют индексы до уничтожения документа | `engine`, `js_dom`, `advanced` |
| PNG, JPEG и текст `alt` | Есть | Размеры из файла, атрибутов или CSS, до 48 Мп сохранённых изображений на страницу | `paint`, `network` |
| Таблицы | Частично | Ячейкам в строке выделяются равные доли ширины; нет `rowspan`, `colspan` и общего подбора ширин колонок | `advanced` |
| Ссылки, формы и клавиатура | Частично | Ссылки и фрагменты, Tab, поля ввода, `textarea`, checkbox, radio, одиночный `select`, кнопки и GET. Нет POST, загрузки файлов, проверки валидности и выделения текста | `events`, `interactive` |
| HTTP(S), URL и кодировки | Частично | GET, проверка TLS и имени хоста, редиректы, `<base>`, charset из Content-Type и BOM. Нет определения кодировки по `<meta>`, cookies, полноценного HTTP-кэша и политики CORS | `network`, HTTPS-экспорт вручную |
| Изолированный процесс для HTTP(S) | Есть | Только исполняемый файл на Linux; для обработки URL нужны Bubblewrap и `prlimit`. Библиотека выполняется в процессе приложения | `sandbox_cli_fetch_to_layout`, `sandbox_view_events_and_broker` |
| SVG и MathML в документе, вложенные окна, аудио, видео | Нет | `--wireframe` создаёт лишь диагностический SVG | — |

## CSS, геометрия и рисование

Ориентиры: [CSS Syntax](https://www.w3.org/TR/css-syntax-3/), [Selectors](https://www.w3.org/TR/selectors-3/), [Cascade](https://www.w3.org/TR/css-cascade-4/), [Values and Units](https://www.w3.org/TR/css-values-3/), [CSS 2](https://www.w3.org/TR/CSS2/), [Flexbox](https://www.w3.org/TR/css-flexbox-1/), [Media Queries](https://www.w3.org/TR/mediaqueries-4/), [Backgrounds and Borders](https://www.w3.org/TR/css-backgrounds-3/).

| Возможность | Статус | Границы реализации | Проверка |
|---|---|---|---|
| Источники CSS и каскад | Частично | UA, `<style>`, `<link rel=stylesheet>`, дополнительные таблицы и `style`; `!important`, специфичность, порядок, наследование, `initial`, `unset`, `currentColor`. Нет `@import`, слоёв и пользовательского источника | `css`, `network`, WPT |
| Селекторы | Частично | Тег, `*`, `#id`, `.class`, `[attr]`, `[attr=value]`, `:root`, `:first-child`, `:last-child`, списки, пробел, `>`, `+`, `~`. Нет динамических псевдоклассов и псевдоэлементов | `css`, `js_dom` |
| Длины и цвета | Частично | `px`, `%`, `em`, `rem`, `pt`, `pc`, `in`, `cm`, `mm`, `vw`, `vh`, `vmin`, `vmax`; HEX, RGB(A), ограниченный набор именованных цветов | `css`, `advanced` |
| `@media` и атрибут `media` | Частично | `screen`, `all`, ширина, высота, min/max, ориентация, `and`, списки через запятую. Нет диапазонной записи и пользовательских предпочтений | `advanced`, `interactive` |
| Обычный поток и блочная модель | Частично | Блоки, строки, `inline-block`, `br`, размеры и min/max, `box-sizing`, отступы, центрирование, схлопывание соседних вертикальных отступов. Нет `float` и полного алгоритма схлопывания | `layout` |
| Flexbox | Частично | `row`, `column`, reverse, перенос, grow/shrink/basis, `order`, `gap`, выравнивание. Внутренние размеры и распределение с ограничениями min/max приближены | `advanced`, `interactive` |
| Позиционирование и обрезка | Частично | `relative`, `absolute`, `fixed`, `z-index` среди соседей. `overflow` обрезает содержимое, вложенная прокрутка и полные контексты наложения отсутствуют | `advanced`, `events` |
| Текст | Частично | Pango, системные семейства, веса, наклон, размер, `line-height`, интервалы, базовая запись `font`, перенос по пробелам. Нет `@font-face`, полной обработки `white-space` и выравнивания по ширине | `layout`, `advanced` |
| Фоны и рамки | Частично | Один `url()` PNG/JPEG, повторы, позиция, `cover`/`contain`, фон корня, сплошные и простые штриховые рамки, одно значение радиуса | `paint`, `network`, `advanced` |
| Grid, переменные CSS, `calc()`, градиенты, анимации и трансформации | Нет | Распознавание `display:grid` не включает раскладку Grid | — |

## JavaScript и привязки DOM

Ориентиры: [ECMA-262](https://tc39.es/ecma262/), [HTML scripting](https://html.spec.whatwg.org/multipage/scripting.html) и [DOM Events](https://dom.spec.whatwg.org/#events).

| Возможность | Статус | Границы реализации | Проверка |
|---|---|---|---|
| Значения и выражения | Частично | Числа, строки и `length`, bool, `null`, `undefined`, арифметика, сравнения, логические операции, присваивания, `++` и `--`; упрощённое приведение типов | `js` |
| Переменные, функции и управление | Частично | `let`, `var`, `const`, функции и стрелки, `if/else`, `while`, `for`, `break`, `continue`, `return`, `console.log`. Области видимости по стеку вызовов, без замыканий и hoisting | `js`, `js_dom` |
| Встраивание в документ | Частично | До 32 классических встроенных скриптов после разбора всего DOM; нет внешних скриптов, модулей, `async`, `defer` и событий загрузки | `js_dom`, `advanced` |
| Обращение к элементам | Частично | `getElementById`, `querySelector`, `body`, `head`, `documentElement`, чтение `title`, `textContent`, атрибуты, `classList`, `style`, `value`, `checked`, `hidden`, `disabled`. Без `innerHTML`, создания и вставки элементов | `js_dom`, `interactive` |
| События | Частично | `click`, `change`, `submit`, всплытие, `target`, `currentTarget`, `type`, `preventDefault`, `addEventListener`, свойства `on…` и атрибуты. Нет фазы перехвата и `removeEventListener` | `events`, `js_dom`, `interactive` |
| Массивы, произвольные объекты, классы, исключения, Promise, таймеры, Fetch/XHR, Web Storage | Нет | Доступны только явно реализованные встроенные объекты и методы | — |

## Что проверено

- Имена в последнем столбце соответствуют файлам `tests/<имя>.rs`. Например, `cargo test --locked --test interactive` проверяет клик, смену ширины, ввод, отправку формы с `preventDefault`, обновление текста и PNG. Отдельный тест окна запускается через `make gtk-test`, проверки изоляции — `make sandbox-test`.
- `make conformance` запускает две ограниченные внешние выборки. В локальном наборе [html5lib-tests](https://github.com/html5lib/html5lib-tests) совпали **6649 из 6649** выходных последовательностей токенов в режиме Data; ещё 171 случай с `initialStates` или `doubleEscaped` пропущен. Адаптер сравнивает `tests[].output`, не проверяет позиции, коды ошибок, XML и построение дерева.
- В [Web Platform Tests](https://github.com/web-platform-tests/wpt) проверен вычисленный цвет последнего `div` в пяти файлах `css/CSS2/cascade/specificity-{001,002,003,004,007}.xht`. Все пять дали `#008000`. Это проверка свойства, а не пиксельное сравнение с эталоном. Полный набор WPT и Test262 не запускались.

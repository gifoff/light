## UI-тестирование через DevTools

```bash
light dev --agent --detach --no-web   # JSON {ok,pid,devtools_port,web_port,log,log_path,app_pid,supervisor_pid,phase,build_status,app_ready,session_dir}
# подождать 3-5 с, пока откроется окно
light devtools find --tag button --text "+1"   # {key, tag, rect}
light devtools click    --key <key>
light devtools dblclick --key <key>
light devtools mouse-down/ups --key <key> [--button left|right|middle]
light devtools move/move-leave/mouse-move --key <key>
light devtools wheel    --key <key> [--dx N] [--dy N]  # @scroll; +dy = вниз
light devtools type --key <key> "Hello"
light devtools key  --key <key> Enter   # регистр не важен; --named <name> (Space, ArrowUp, …)
light devtools windows / focus <id>     # список окон / активация окна
light devtools select --key <key> --value <v>  # <select>
light devtools set-state <field> <json>
light devtools wait --node <key> / --state <field>=<json>
light devtools find --role <role> --within <key>  # фильтры
light devtools state / tree
light devtools shot --path shots        # shots/<YYYYMMDD_HHMMSS>.png
light devtools session stop             # summary.md
light dev --stop                        # supervisor + приложение + закрыть сессию
```

- **Ключи в runtime-режиме:** ключ = имя обработчика по приоритету `@click` →
  `@dblclick` → `@mousedown` → `@mouseup` → `@mouseenter` → `@mouseleave` →
  `@mousemove` → `@keydown` → `@keyup` → `@scroll` (литеральный `key="…"`
  выигрывает). Позиционные `.0.1` для `click`/`move`/`type` не работают —
  брать ключ из `find`/`tree` (ошибка `type` подсказывает имя обработчика /
  литеральный `key="..."`).
- **Коды возврата:** `ok:false`, неизвестный ключ, нет обработчика, таймаут —
  exit 1 (JSON `error.code`); `find` без совпадений — exit 1
  (`devtools_not_found`); ошибки сервера на `find` — exit 1. Успех — exit 0.
  `find` — AND всех фильтров
  (`--tag`/`--text`/`--role`/`--attr`/`--key`/`--within`). `dev --detach
  --timeout` — жёсткая верхняя граница ожидания готовности.
- **Снимок:** `state`/`tree` — `schema_version`, `windows`, `a11y`, `widgets`,
  `layout`, `select` options (`label`/`value`/`selected`).
- **Сложный обработчик** (`save('x')`, `Dom::…`) без `key="..."` откатывает
  шаблон на static-дерево (hot-reload разметки не работает).
- **`click` — настоящий клик:** невалидная форма поглощает `@click`; сначала
  сделать форму валидной. **`find --tag` не находит Custom-корни** (`<icon>`,
  `<progress>`: `tag == ""`) — искать по `--attr aria-label=…` или глифу.
- **`--detach` без редиректа вывода** (PS 5.1 с `>`/`Tee` вешает пайп); статус —
  `.light/dev-instance.json`; порты фиксированы: DevTools 9229, Web UI 9228.
- **`light dev` и CWD:** бинарник резолвится по имени пакета (`[[bin]]` с другим
  именем ломает hot-reload); процесс наследует CWD запуска —
  `light.config.json`, `assets/`, runtime `<image src>` ищутся от каталога
  запуска, запускать из каталога проекта/примера.
- **`<text>` — поле ввода:** требует `v-model`, не содержит детей; для вывода —
  `<div>`/`<span>` с `{{ поле }}`. **Web UI:** `http://127.0.0.1:9228`
  (`--no-web`, `--web-port`), SSE каждые 500 мс.

### Известные ограничения (актуализировать при изменениях)

- **Данные (`<table>`/`<list>`, v1):** только текст (`Vec<String>`); `source`
  уникален в пределах UI-потока; при смене фильтра скролл клампится; `widget-
  table`/`widget-list` не входят в default-фичи `light-fw-ui`.
- **UI/CLI:** `aria-label` на кастомных элементах теряется;
  `<tooltip>`/`<dialog>`/`<progress>`/`<toast-container>` игнорируют
  `pointer-events`; `<progress>` игнорирует `width`; невалидные `size`/`color`
  у `<icon>` молча игнорируются. (`select` переключается через
  `light devtools select` — ограничение снято в 0.25.0.)

Это ограничения, а не образец для новых фич: фиксировать в отчёте, не «чинить
молча» вне ТЗ.

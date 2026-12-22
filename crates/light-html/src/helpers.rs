use super::parser::validate_path;
use super::types::{Expression, Node, Position, Segment};

/// Разбирает текстовый узел на сегменты, выделяя `{{ ... }}`-интерполяцию.
///
/// Простые пути (`{{ count }}`, `{{ state.count }}`) становятся
/// `Segment::Path`; всё остальное (включая `null`, `true`, `false`) —
/// `Segment::Expression` с позицией начала интерполяции.
///
/// Возвращает `Ok(None)`, если узел состоит только из пробелов.
pub(crate) fn split_interpolation(raw: &str, start: Position) -> Result<Option<Node>, String> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut rest = raw;
    let mut offset = 0;
    loop {
        let Some(open) = rest.find("{{") else {
            segments.push(Segment::Literal(rest.to_string()));
            break;
        };
        // Абсолютный смещение `{{` в `raw` (`rest` — сужающийся суффикс).
        let open_abs = offset + open;
        segments.push(Segment::Literal(rest[..open].to_string()));
        let after = &rest[open + 2..];
        let open_pos = position_at(start, open_abs, raw);
        let line_here = open_pos.line;
        let Some(close) = after.find("}}") else {
            return Err(format!(
                "строка {line_here}: не закрыта конструкция интерполяции «{{{{»"
            ));
        };
        let expr = after[..close].trim();
        // `null`, `true`, `false` — не пути (иначе стали бы `self.null()`,
        // `self.true()`), а отдельные выражения: макрос компилирует их как
        // литералы, runtime интерпретирует.
        if matches!(expr, "null" | "true" | "false") || !validate_path(expr) {
            segments.push(Segment::Expression(Expression {
                raw: expr.to_string(),
                position: open_pos,
            }));
        } else {
            segments.push(Segment::Path(expr.to_string()));
        }
        rest = &after[close + 2..];
        offset = open_abs + 2 + close + 2;
    }

    normalize_segments(segments)
}

/// Позиция байтового смещения `offset` внутри `raw` (относительно начала
/// интерполяционного узла `start`). Колонка — в байтах от начала строки.
fn position_at(start: Position, offset: usize, raw: &str) -> Position {
    let prefix = &raw[..offset];
    let line = start.line + prefix.matches('\n').count();
    let col = if prefix.rfind('\n').is_none() {
        // Нет перевода строк до смещения: продолжение текущей строки узла.
        start.col + offset
    } else {
        // Переход на новую строку: отступ от её начала.
        let line_start = prefix.rfind('\n').unwrap() + 1;
        offset - line_start + 1
    };
    Position {
        byte_offset: start.byte_offset + offset,
        line,
        col,
    }
}

/// Нормализует сегменты: убирает краевые переводы строк, схлопывает
/// оставшиеся переводы в пробелы, обрезает края, удаляет пустые литералы.
/// Возвращает `None`, если нечего отображать.
fn normalize_segments(mut segments: Vec<Segment>) -> Result<Option<Node>, String> {
    for segment in &mut segments {
        if let Segment::Literal(text) = segment {
            *text = collapse_newlines(&trim_edge_newlines(text));
        }
    }
    if let Some(Segment::Literal(first)) = segments.first_mut() {
        *first = first.trim_start().to_string();
    }
    if let Some(Segment::Literal(last)) = segments.last_mut() {
        *last = last.trim_end().to_string();
    }
    segments.retain(|segment| !matches!(segment, Segment::Literal(text) if text.is_empty()));
    if segments.is_empty() {
        return Ok(None);
    }
    Ok(Some(Node::Text(segments)))
}

/// Удаляет пробельные строки на краях, содержащие перевод строки:
/// оформление шаблона вокруг `{{ … }}` не должно попадать в вывод.
fn trim_edge_newlines(text: &str) -> String {
    let mut start = 0;
    for (index, ch) in text.char_indices() {
        if !ch.is_whitespace() {
            break;
        }
        start = index + ch.len_utf8();
    }
    if !text[..start].contains('\n') {
        start = 0;
    }
    let mut end = text.len();
    for (index, ch) in text.char_indices().rev() {
        if index < start || !ch.is_whitespace() {
            break;
        }
        end = index;
    }
    if !text[end..].contains('\n') {
        end = text.len();
    }
    text[start..end].to_string()
}

/// Заменяет пробельные последовательности, содержащие перевод строки, одним пробелом.
fn collapse_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            run.push(c);
        } else {
            flush_run(&mut out, &run);
            run.clear();
            out.push(c);
        }
    }
    flush_run(&mut out, &run);
    out
}

fn flush_run(out: &mut String, run: &str) {
    if run.is_empty() {
        return;
    }
    if run.contains('\n') {
        out.push(' ');
    } else {
        out.push_str(run);
    }
}

//! Адаптер интерактивного промпта (C2, 0.25.0).
//!
//! Ядро (`light_fw_cli_core::check::interaction`) принимает решение, какой
//! режим нужен; этот модуль реализует **как** спросить пользователя:
//!
//! * чтение stdin идёт в отдельном потоке + канал + `recv_timeout`, поэтому
//!   основной поток не блокируется дольше `prompt_timeout`;
//! * без новых зависимостей (никакого `dialoguer`/`crossterm`);
//! * [`wait_for_line`] обобщён под произвольный [`Read`], чтобы тайм-аут был
//!   покрыт юнит-тестом без реального TTY.
//!
//! Чтение строки вручную через [`Read::read`] (а не `BufRead::read_line`),
//! потому что `Stdin` реализует только `Read` и является `Send` — а
//! `StdinLock`/`BufReader<StdinLock>` не могут быть переданы в поток.

use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use light_fw_cli_core::check::interaction::PromptAnswer;

/// Читает одну строку из `reader` в отдельном потоке и возвращает
/// [`PromptAnswer`].
///
/// * если `reader` вернёт EOF до ответа — [`PromptAnswer::Eof`];
/// * если `timeout` истечёт до ответа — [`PromptAnswer::Timeout`];
/// * иначе разбирать ответ через [`light_fw_cli_core::check::parse_yn`]
///   (`y`/`yes`/пустая строка → [`PromptAnswer::Yes`]).
///
/// `reader` должен быть `Send + 'static`, чтобы передать его в поток.
pub fn wait_for_line<T: Read + Send + 'static>(reader: T, timeout: Duration) -> PromptAnswer {
    let (tx, rx) = mpsc::channel::<PromptAnswer>();
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut line = String::new();
        let mut buf = [0u8; 1024];
        let answer = loop {
            match reader.read(&mut buf) {
                Ok(0) => {
                    // EOF: stdin закрылся до ответа.
                    break PromptAnswer::Eof;
                }
                Ok(n) => {
                    line.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if line.contains('\n') {
                        // Строка получена — разбираем ответ.
                        break if light_fw_cli_core::check::parse_yn(&line) {
                            PromptAnswer::Yes
                        } else {
                            PromptAnswer::No
                        };
                    }
                }
                Err(_) => {
                    // Ошибка чтения — считаем закрытым/недоступным.
                    break PromptAnswer::Eof;
                }
            }
        };
        tx.send(answer).ok();
    });
    match rx.recv_timeout(timeout) {
        Ok(answer) => answer,
        Err(_) => PromptAnswer::Timeout,
    }
}

/// Читает одну строку из stdin с тайм-аутом (обёртка над [`wait_for_line`]).
pub fn wait_for_stdin(timeout: Duration) -> PromptAnswer {
    wait_for_line(io::stdin(), timeout)
}

/// Спрашивает пользователя, установить ли перечисленные компоненты.
///
/// Печать вопроса идёт в stdout (как в легаси-промпте); ответ — через
/// [`wait_for_stdin`] с тайм-аутом.
pub fn prompt_install(names: &[String], timeout: Duration) -> PromptAnswer {
    let list = names.join(", ");
    print!("Установить {list}? (Y/n): ");
    io::stdout().flush().ok();
    wait_for_stdin(timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_for_line_timeout() {
        // Writer жив, но ничего не пишет — read блокируется, и через короткий
        // timeout должен вернуться Timeout.
        let Ok((reader, writer)) = std::io::pipe() else {
            panic!("io::pipe() не должно падать");
        };
        // `writer` держим живым и не пишем ничего.
        let _ = writer;
        let result = wait_for_line(reader, Duration::from_millis(50));
        assert_eq!(result, PromptAnswer::Timeout);
    }

    #[test]
    fn wait_for_line_eof() {
        // writer сразу закрыт → reader получает EOF.
        let Ok((reader, writer)) = std::io::pipe() else {
            panic!("io::pipe() не должно падать");
        };
        drop(writer);
        let result = wait_for_line(reader, Duration::from_secs(1));
        assert_eq!(result, PromptAnswer::Eof);
    }

    #[test]
    fn wait_for_line_yes() {
        let Ok((reader, mut writer)) = std::io::pipe() else {
            panic!("io::pipe() не должно падать");
        };
        writer.write_all(b"y\n").unwrap();
        drop(writer);
        let result = wait_for_line(reader, Duration::from_secs(1));
        assert_eq!(result, PromptAnswer::Yes);
    }

    #[test]
    fn wait_for_line_no() {
        let Ok((reader, mut writer)) = std::io::pipe() else {
            panic!("io::pipe() не должно падать");
        };
        writer.write_all(b"no\n").unwrap();
        drop(writer);
        let result = wait_for_line(reader, Duration::from_secs(1));
        assert_eq!(result, PromptAnswer::No);
    }

    #[test]
    fn wait_for_line_empty_is_yes() {
        let Ok((reader, mut writer)) = std::io::pipe() else {
            panic!("io::pipe() не должно падать");
        };
        writer.write_all(b"\n").unwrap();
        drop(writer);
        let result = wait_for_line(reader, Duration::from_secs(1));
        assert_eq!(result, PromptAnswer::Yes);
    }
}

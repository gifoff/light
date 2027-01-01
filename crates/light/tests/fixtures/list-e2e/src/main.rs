//! Фикстура E2E для `<list>` (0.25.0 S1.7, BUG-09): реальное приложение
//! поверх `light-fw` + `light-fw-ui/widget-list`, которое компилирует
//! `<list>` в шаблоне и выполняет DevTools handshake.
//!
//! Окно намеренно НЕ создаётся (`light_fw::run` не вызывается): вместо
//! фреймворкового DevTools-сервера приложение поднимает простой TCP-сервер на
//! `127.0.0.1:9229` (протокол `PING` → `PONG`, `SHUTDOWN` → `ok` + exit),
//! как фикстура `dev-dummy`. Это делает `light dev` детерминированным на
//! headless-CI (без winit-окна) и гарантирует чистый stop. `<list>` всё
//! равно компилируется через `#[template]` — это и есть проверяемый регресс
//! BUG-09 (макрос валидирует тег, build линкует `light-fw-ui/widget-list`).
use light_fw::prelude::*;
use light_fw_ui as _;
use std::io::{BufRead, Write};
use std::net::{TcpListener, TcpStream};

#[template("templates/list.html")]
#[proxy]
struct App {}

fn main() {
    let listener = match TcpListener::bind("127.0.0.1:9229") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("list-e2e: bind failed: {e}");
            std::process::exit(2);
        }
    };
    eprintln!("list-e2e: listening on 127.0.0.1:9229");
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };
        handle(stream);
    }
}

/// Обработка одного подключения: читает команды по строкам и отвечает.
fn handle(mut stream: TcpStream) {
    let mut reader = match stream.try_clone() {
        Ok(s) => std::io::BufReader::new(s),
        Err(_) => return,
    };
    let mut line = String::new();
    loop {
        let n = match reader.read_line(&mut line) {
            Ok(n) => n,
            Err(_) => return,
        };
        if n == 0 {
            return;
        }
        let cmd = line.trim().to_owned();
        line.clear();
        let resp: &str = match cmd.as_str() {
            "HELLO" => "LIGHT-DEVTOOLS 1",
            "PING" => "PONG",
            "SHUTDOWN" => "ok",
            "SAVE_ALL" => "ok",
            _ => "null",
        };
        let _ = stream.write_all(format!("{resp}\n").as_bytes());
        let _ = stream.flush();
        if cmd == "SHUTDOWN" {
            // Завершаем процесс: слушатель закрывается, порт освобождается.
            std::process::exit(0);
        }
    }
}

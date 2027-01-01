//! Минимальное «приложение Light» для E2E-тестов `light dev`.
//!
//! Не имеет ни UI, ни зависимостей от crates.io: это просто TCP-сервер на
//! `127.0.0.1:9229`, который отвечает по протоколу DevTools:
//!   * `HELLO` → `LIGHT-DEVTOOLS 1` (handshake, ТЗ 0.25.0 S2.1);
//!   * `PING` → `PONG` (handshake готовности);
//!   * `SHUTDOWN` → `ok`, затем процесс завершается (порт освобождается);
//!   * всё остальное (`SAVE_ALL`, `tree`, …) → `null` (валидный JSON).
//!
//! Так `light dev` может пройти честный warm-up build + spawn + handshake без
//! сети, окон и фреймворка.
//!
//! Зависимость от `light-fw` нужна, чтобы `--features light-fw/dev-mode`
//! проходил (фича существует у `light-fw`).
use light_fw as _;
use std::io::{BufRead, Write};
use std::net::{TcpListener, TcpStream};

fn main() {
    let listener = match TcpListener::bind("127.0.0.1:9229") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("dev-dummy: bind failed: {e}");
            std::process::exit(2);
        }
    };
    eprintln!("dev-dummy: listening on 127.0.0.1:9229");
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

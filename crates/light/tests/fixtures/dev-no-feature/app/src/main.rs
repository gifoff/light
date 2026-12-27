//! Минимальное «приложение Light» для E2E-тестов `light dev` (провал сборки).
//!
//! Точное же, что и `dev-dummy`, но у `light-fw` нет фичи `dev-mode` — поэтому
//! `cargo build --features light-fw/dev-mode` падает быстро и офлайн
//! (аналог headless-проекта без dev-mode).
use light_fw as _;
use std::io::{BufRead, Write};
use std::net::{TcpListener, TcpStream};

fn main() {
    let listener = match TcpListener::bind("127.0.0.1:9229") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("dev-no-feature: bind failed: {e}");
            std::process::exit(2);
        }
    };
    eprintln!("dev-no-feature: listening on 127.0.0.1:9229");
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
            std::process::exit(0);
        }
    }
}

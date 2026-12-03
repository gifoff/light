//! Robustness: `parse` и `parse_recover` не должны падать с паникой на
//! повреждённых входах.
//!
//! * Обрезки валидного stylesheet (все префиксы по байтам + 6 явных точек).
//! * 20 000 детерминированных случайных строк (LCG, фиксированный seed).

use light_css::{parse, parse_recover};

/// Валидный stylesheet (без at-правил): `parse` возвращает `Ok`.
const VALID_STYLESHEET: &str = "div.card#main > span { \
    width: 100px; \
    height: 50%; \
    padding: 10px 20px 30px 40px; \
    margin: 0; \
    color: #fff; \
    background: #112233; \
    font-size: 16px; \
    border-width: 2px; \
    position: absolute; \
    top: 5px; \
    right: 10px; \
    bottom: 15px; \
    left: 20px; \
    overflow: hidden; \
    overflow-x: scroll; \
    overflow-y: auto; \
    white-space: nowrap; \
    justify-content: center; \
    align-items: end; \
    z-index: -1; \
    visibility: visible; \
    pointer-events: none; \
    flex: 1 0 auto; \
    flex-grow: 2.5; \
    flex-shrink: 0.5; \
    min-width: 10px; \
    max-width: 20px; \
    min-height: 5px; \
    max-height: 15px; \
    border-color: #123456; \
    background-color: #abcdef01; \
    color: #000 !important; \
} \
a, b, c { color: #111; } \
* { width: 0; } \
*.class { padding: 0 0 0 0; } \
*#id { margin: 0; }";

/// Детерминированный псевдослучайный генератор (LCG Knuth).
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Lcg(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
}

/// Набор символов для случайных строк: CSS-синтаксис + «мусор».
const CHARSET: &[u8] = b"div {color:#000; background: #112233 padding: 10px 20px 30px 40px margin: 0 flex: 1 0 auto 2.5px width: 100% height: auto top: 5px left: 0 right: 10px bottom: 20px font-size: 16px border-width: 2px position: absolute overflow: hidden white-space: nowrap justify-content: center align-items: end z-index: -1 visibility: visible pointer-events: none @media screen .class #main * > , + ~ :hover [type=a] /* */ \" ' !important abc}";

/// Все префиксы валидного stylesheet по байтам: ни один не должен вызывать
/// панику в `parse` или `parse_recover`.
#[test]
fn parse_does_not_panic_on_all_truncations() {
    // Сам stylesheet без обрезки разбивается без ошибок.
    assert!(parse(VALID_STYLESHEET).is_ok());
    for len in 0..VALID_STYLESHEET.len() {
        let prefix = &VALID_STYLESHEET[..len];
        // Результат не важен: важна только отсутствие паники.
        let _ = parse(prefix);
        let _ = parse_recover(prefix);
    }
}

/// 6 явных точек обрывки валидного stylesheet.
#[test]
fn parse_does_not_panic_on_named_truncations() {
    // Обрыв: в середине селектора, перед `{`, в середине значения, в конце
    // блока, в конце файла и пустой вход.
    let cases = [
        "div.card#ma",
        "div.card#main > sp",
        "div.card#main > span { color: #",
        "div.card#main > span { color: #000; width: 1",
        "div.card#main > span { color: #000; width: 100px; } a, b, c { color: #11",
        "div.card#main > span { color: #000; width: 100px; } a, b, c { color: #111; } * { width: 0; } *.class { padding: 0 0 0 0; } *#id { margin: 0; }",
        "",
    ];
    for input in cases {
        // Результат не важен: важна только отсутствие паники.
        let _ = parse(input);
        let _ = parse_recover(input);
    }
}

/// 20 000 детерминированных случайных строк: `parse` и `parse_recover`
/// не должны падать с паникой.
#[test]
fn parse_does_not_panic_on_random_strings() {
    let mut rng = Lcg::new(0xDEADBEEF);
    for _ in 0..20_000 {
        let len = (rng.next_u32() % 64) as usize;
        let s: String = (0..len)
            .map(|_| CHARSET[rng.next_u32() as usize % CHARSET.len()] as char)
            .collect();
        let _ = parse(&s);
        let _ = parse_recover(&s);
    }
}

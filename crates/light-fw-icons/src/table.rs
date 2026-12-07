//! Таблица «имя иконки → кодпоинт».
//!
//! Источником правды является `assets/icons.tsv` (`name<TAB>hex`, по строке на
//! иконку). Таблица строится один раз (lazily) и живёт на всю программу:
//! иконки — статичный набор, изменений в runtime нет.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Количество иконок в наборе.
pub const COUNT: usize = 1001;

/// Исходник таблицы: `name<TAB>hex`, по строке на иконку.
const TSV: &str = include_str!("../assets/icons.tsv");

static TABLE: LazyLock<HashMap<&'static str, char>> = LazyLock::new(|| {
    TSV.lines()
        .filter_map(|line| {
            let (name, hex) = line.split_once('\t')?;
            let cp = u32::from_str_radix(hex.trim(), 16).ok()?;
            Some((name, char::from_u32(cp)?))
        })
        .collect()
});

/// Кодпоинт иконки по имени (`None` — имя неизвестно).
pub fn lookup(name: &str) -> Option<char> {
    TABLE.get(name).copied()
}

/// Все имена (для автодополнения/документации); порядок не гарантирован.
pub fn names() -> impl Iterator<Item = &'static str> {
    TABLE.keys().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каждая строка — `name<TAB>hex`: имя из `[a-z0-9-]`, hex — кодпоинт в
    /// PUA (`0xE000..=0xF8FF`); кодпоинты уникальны; количество — `COUNT`.
    #[test]
    fn table_has_expected_count_and_shape() {
        assert_eq!(TSV.lines().count(), COUNT);

        let mut cps = Vec::with_capacity(COUNT);
        for line in TSV.lines() {
            let (name, hex) = line.split_once('\t').expect("row must contain a tab");
            let name = name.trim();
            let hex = hex.trim();
            assert!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "unexpected icon name: {name:?}"
            );
            let cp = u32::from_str_radix(hex, 16).expect("hex must parse");
            assert!(
                (0xE000..=0xF8FF).contains(&cp),
                "code point out of PUA range: {hex}"
            );
            assert!(
                char::from_u32(cp).is_some(),
                "code point {hex} is not a valid char"
            );
            cps.push(cp);
        }

        // Кодпоинты уникальны.
        let mut sorted = cps.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), cps.len(), "code points must be unique");
    }

    /// Примеры из TSV: `user`/`search`/`nope` (последнее — неизвестно).
    #[test]
    fn lookup_known_icons() {
        assert_eq!(lookup("user"), Some('\u{f007}'));
        assert_eq!(lookup("search"), Some('\u{f002}'));
        assert_eq!(lookup("nope"), None);
    }

    /// В таблице нет `font-awesome-logo-full` (FA-брендинг) и вообще ни одного
    /// имени с `font-awesome` — публичное API не использует торговые обозначения.
    #[test]
    fn table_excludes_font_awesome_branding() {
        assert!(lookup("font-awesome-logo-full").is_none());
        for name in names() {
            assert!(
                !name.contains("font-awesome"),
                "brand name leaked into the table: {name}"
            );
        }
    }
}

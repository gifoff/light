//! Транспортный загрузчик `.crate`-архивов: повторные попытки, таймаут
//! и проверка sha256.
//!
//! Модуль доступен без фичи `network`: сетевой транспорт
//! (`ReqwestTransport`) компилируется только с `network`, а `Downloader`
//! и чистые функции проверки целостности — всегда (для тестов и для
//! будущих источников в S3.4).

use std::time::Duration;

use crate::error::{Error, Result};

/// Повторных попыток по умолчанию.
#[cfg(feature = "network")]
pub(crate) const DEFAULT_MAX_ATTEMPTS: usize = 3;
/// Задержка между попытками по умолчанию.
#[cfg(feature = "network")]
pub(crate) const DEFAULT_RETRY_DELAY: Duration = Duration::from_millis(500);

/// Транспорт: получение байтов по URL (Strategy).
///
/// Сетевая реализация — [`ReqwestTransport`] (production), mock — в тестах.
/// Новый источник (файл пака, локальный store) добавляется реализацией
/// этого контракта, а не дублированием retry-цикла.
pub(crate) trait DownloadTransport {
    /// Делает `GET` на `url` и возвращает тело ответа как байты.
    fn get(&self, url: &str) -> Result<Vec<u8>>;
}

/// Сетевой транспорт на основе `reqwest` (только с фичей `network`).
#[cfg(feature = "network")]
pub(crate) struct ReqwestTransport {
    client: reqwest::blocking::Client,
}

#[cfg(feature = "network")]
impl ReqwestTransport {
    /// Создаёт блокирующий клиент с таймаутом 30 с.
    pub(crate) fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self { client })
    }
}

#[cfg(feature = "network")]
impl DownloadTransport for ReqwestTransport {
    fn get(&self, url: &str) -> Result<Vec<u8>> {
        let response = self
            .client
            .get(url)
            .header("User-Agent", "light-fw-cli (crate download)")
            .send()?
            .error_for_status()?;
        Ok(response.bytes()?.to_vec())
    }
}

/// Загрузчик с повторными попытками и проверкой sha256.
///
/// Политика:
/// - транспортные ошибки (`Err`) ретраятся до `max_attempts`, задержка между
///   попытками — `retry_delay`; после исчерпания возвращает последнюю ошибку;
/// - при успехе и `expected_sha256 = Some` считается sha256 (hex, нижний
///   регистр) и сравнивается case-insensitively; несовпадение — немедленная
///   ошибка **без** повторов;
/// - `expected_sha256 = None` — байты возвращаются без проверки (для будущих
///   источников без известного хеша).
pub(crate) struct Downloader {
    transport: Box<dyn DownloadTransport>,
    max_attempts: usize,
    retry_delay: Duration,
}

impl Downloader {
    /// Создаёт загрузчик с заданными параметрами.
    pub(crate) fn new(
        transport: impl DownloadTransport + 'static,
        max_attempts: usize,
        retry_delay: Duration,
    ) -> Self {
        Self {
            transport: Box::new(transport),
            max_attempts,
            retry_delay,
        }
    }

    /// Создаёт загрузчик с дефолтными параметрами
    /// ([`DEFAULT_MAX_ATTEMPTS`], [`DEFAULT_RETRY_DELAY`]).
    #[cfg(feature = "network")]
    pub(crate) fn default_with(transport: impl DownloadTransport + 'static) -> Self {
        Self::new(transport, DEFAULT_MAX_ATTEMPTS, DEFAULT_RETRY_DELAY)
    }

    /// Скачивает `url`; при `expected_sha256 = Some` проверяет sha256.
    pub(crate) fn download(&self, url: &str, expected_sha256: Option<&str>) -> Result<Vec<u8>> {
        if self.max_attempts == 0 {
            return Err(Error::Offline(format!(
                "загрузка не выполнена: max_attempts = {}",
                self.max_attempts
            )));
        }
        let mut last_err: Option<Error> = None;
        for attempt in 1..=self.max_attempts {
            match self.transport.get(url) {
                Ok(bytes) => {
                    if let Some(expected) = expected_sha256 {
                        let actual = sha256_hex(&bytes);
                        if !actual.eq_ignore_ascii_case(expected) {
                            return Err(Error::Manifest(format!(
                                "sha256 .crate не совпадает: ожидался {expected}, получен {actual}"
                            )));
                        }
                    }
                    return Ok(bytes);
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < self.max_attempts {
                        std::thread::sleep(self.retry_delay);
                    }
                }
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Err(Error::Offline(format!(
                "загрузка не выполнена (max_attempts = {})",
                self.max_attempts
            ))),
        }
    }
}

/// sha256 `data` как hex-строка в нижнем регистре.
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// Проверяет, что строка — валидный sha256 hex (64 символов), и нормализует
/// её в нижний регистр.
pub(crate) fn normalize_sha256(checksum: &str) -> Result<String> {
    let lower = checksum.to_ascii_lowercase();
    if lower.len() != 64 || !lower.bytes().all(|b| (b as char).is_ascii_hexdigit()) {
        return Err(Error::Manifest(format!(
            "невалидный sha256 checksum: {checksum}"
        )));
    }
    Ok(lower)
}

/// Чистый разбор ответа `GET /api/v1/crates/<name>/<version>`: извлекает
/// `version.checksum` и валидирует его (64 hex-символов).
///
/// При отсутствии/битом checksum возвращает `Error::Manifest` — непроверенный
/// архив не скачивается.
pub(crate) fn parse_version_checksum(body: &str) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct VersionResponse {
        #[serde(rename = "version")]
        version: VersionInfo,
    }
    #[derive(serde::Deserialize)]
    struct VersionInfo {
        #[serde(default)]
        checksum: Option<String>,
    }

    let parsed: VersionResponse = serde_json::from_str(body)?;
    let checksum = parsed
        .version
        .checksum
        .ok_or_else(|| Error::Manifest("нет checksum в ответе версии".to_string()))?;
    normalize_sha256(&checksum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Mock-транспорт: очередь ответов/ошибок, подсчитывает вызовы.
    /// Счётчик вызовов разделяется через `Arc`, чтобы читать его после
    /// передачи транспорта в `Downloader`.
    struct MockTransport {
        responses: std::sync::Mutex<std::collections::VecDeque<Result<Vec<u8>>>>,
        calls: Arc<AtomicUsize>,
    }

    impl MockTransport {
        fn new(responses: Vec<Result<Vec<u8>>>) -> Self {
            Self {
                responses: std::sync::Mutex::new(std::collections::VecDeque::from(responses)),
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl DownloadTransport for MockTransport {
        fn get(&self, _url: &str) -> Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match self.responses.lock().unwrap().pop_front() {
                Some(r) => r,
                None => Err(Error::Offline(
                    "mock transport: no more responses".to_string(),
                )),
            }
        }
    }

    const BYTES: [u8; 3] = [1, 2, 3];

    #[test]
    fn download_success_first_attempt() {
        let t = MockTransport::new(vec![Ok(BYTES.to_vec())]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 3, Duration::from_millis(0));
        assert_eq!(d.download("http://x/", None).unwrap(), BYTES.to_vec());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn download_retries_transport_errors() {
        let t = MockTransport::new(vec![
            Err(Error::Offline("first".to_string())),
            Err(Error::Offline("second".to_string())),
            Ok(BYTES.to_vec()),
        ]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 3, Duration::from_millis(0));
        assert_eq!(d.download("http://x/", None).unwrap(), BYTES.to_vec());
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn download_all_attempts_fail_returns_last_error() {
        let t = MockTransport::new(vec![
            Err(Error::Offline("first".to_string())),
            Err(Error::Offline("second".to_string())),
            Err(Error::Offline("last".to_string())),
        ]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 3, Duration::from_millis(0));
        let err = d.download("http://x/", None).unwrap_err();
        assert!(matches!(err, Error::Offline(msg) if msg == "last"));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn download_matching_checksum_ok() {
        let t = MockTransport::new(vec![Ok(BYTES.to_vec())]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 3, Duration::from_millis(0));
        assert_eq!(
            d.download("http://x/", Some(&sha256_hex(&BYTES))).unwrap(),
            BYTES.to_vec()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn download_checksum_mismatch_fails_immediately() {
        let t = MockTransport::new(vec![Ok(BYTES.to_vec())]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 3, Duration::from_millis(0));
        let err = d.download("http://x/", Some(&"0".repeat(64))).unwrap_err();
        let msg = match &err {
            Error::Manifest(m) => m,
            other => panic!("ожидался Manifest, получен: {other:?}"),
        };
        assert!(msg.contains("sha256"), "получено: {msg}");
        assert!(msg.contains("ожидался"), "получено: {msg}");
        assert!(msg.contains("получен"), "получено: {msg}");
        // mismatch не ретраится: один вызов транспорта.
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn download_without_checksum_returns_bytes() {
        let t = MockTransport::new(vec![Ok(BYTES.to_vec())]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 3, Duration::from_millis(0));
        assert_eq!(d.download("http://x/", None).unwrap(), BYTES.to_vec());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn download_zero_attempts_fails() {
        let t = MockTransport::new(vec![Ok(BYTES.to_vec())]);
        let calls = t.calls.clone();
        let d = Downloader::new(t, 0, Duration::from_millis(0));
        assert!(d.download("http://x/", None).is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn sha256_hex_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn normalize_sha256_accepts_uppercase_and_normalizes() {
        let upper = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert_eq!(
            normalize_sha256(upper).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn normalize_sha256_rejects_invalid() {
        assert!(normalize_sha256("short").is_err());
        assert!(normalize_sha256(&"zz".repeat(32)).is_err());
        assert!(normalize_sha256(&"a".repeat(63)).is_err());
        assert!(normalize_sha256(&"a".repeat(65)).is_err());
    }

    #[test]
    fn parse_version_checksum_extracts_and_validates() {
        assert_eq!(
            parse_version_checksum(r#"{"version":{"checksum":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}}"#)
                .unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_version_checksum_rejects_missing_and_invalid() {
        assert!(parse_version_checksum(r#"{"version":{}}"#).is_err());
        assert!(parse_version_checksum(r#"{"version":{"checksum":"nothex"}}"#).is_err());
        assert!(parse_version_checksum("not json").is_err());
        assert!(parse_version_checksum(r#"{}"#).is_err());
    }
}

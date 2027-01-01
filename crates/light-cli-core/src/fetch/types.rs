use std::path::{Path, PathBuf};

#[cfg(feature = "network")]
use super::http::{
    fetch_crate_archive, fetch_crates_io_search_with, fetch_crates_io_versions_with,
    fetch_crates_io_with, fetch_owners,
};
use crate::error::{Error, Result};
use crate::manifest::Provides;
#[cfg(feature = "network")]
use crate::registry_config::RegistryConfig;
/// Источник, из которого разрешён компонент.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceKind {
    /// Локальный член workspace.
    Workspace,
    /// Локальная копия из `vendor/`.
    Vendor,
    /// Опубликованный крейт на crates.io.
    CratesIo,
    /// Подписанный локальный пак (`.lightpack`).
    Pack,
    /// Установленный в локальный store крейт.
    Store,
}

impl SourceKind {
    /// Строковое имя для `light.lock`.
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Workspace => "workspace",
            SourceKind::Vendor => "vendor",
            SourceKind::CratesIo => "crates.io",
            SourceKind::Pack => "pack",
            SourceKind::Store => "store",
        }
    }
}

/// Разрешённый компонент с метаданными.
#[derive(Debug, Clone)]
pub struct ResolvedComponent {
    /// Имя крейта.
    pub name: String,
    /// Версия компонента.
    pub version: semver::Version,
    /// Требование к версии ядра.
    pub core: semver::VersionReq,
    /// Фичи мета-крейта `light-fw`, которые включает компонент.
    pub light_features: Vec<String>,
    /// Что предоставляет компонент.
    pub provides: Provides,
    /// Обязательные компоненты (`"name ^ver"`).
    pub requires: Vec<String>,
    /// Несовместимые компоненты.
    pub conflicts: Vec<String>,
    /// Источник.
    pub source: SourceKind,
    /// Путь к локальному компоненту (для workspace/vendor).
    pub path: Option<PathBuf>,
}

impl ResolvedComponent {
    pub(crate) fn from_registry(info: &crate::registry::ComponentInfo) -> Self {
        Self {
            name: info.name.clone(),
            version: info.latest_version.clone(),
            core: info.core_requirement.clone(),
            light_features: info.light_features.clone(),
            provides: info.provides.clone(),
            requires: Vec::new(),
            conflicts: Vec::new(),
            source: SourceKind::CratesIo,
            path: None,
        }
    }
}

/// Результат поиска крейта в реестре.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CrateSearchResult {
    /// Имя крейта.
    pub name: String,
    /// Выбранная версия (stable; при `include_pre = true` — может быть
    /// pre-release).
    pub version: String,
    /// Краткое описание.
    pub description: Option<String>,
    /// Ссылка на страницу крейта.
    pub url: String,
    /// Количество загрузок крейта (из API; 0 если недоступно).
    pub downloads: u64,
    /// Владельцы крейта (logins из API).
    pub owners: Vec<String>,
}

/// Версия крейта из реестра (из API `/api/v1/crates/<name>`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RegistryVersion {
    /// Версия крейта.
    pub version: semver::Version,
    /// Yanked-версия (исключается при выборе; оставлено для прозрачности).
    pub yanked: bool,
    /// Размер `.crate`-архива в байтах (из API; `null`, если отсутствует).
    pub crate_size: Option<u64>,
}

/// Источник данных crates.io: версии и поиск.
///
/// Трейт позволяет подменять сетевые запросы в тестах.
pub trait RemoteRegistry: Send + Sync {
    /// Возвращает последнюю стабильную версию или `None`, если крейт не найден.
    fn latest_version(&self, name: &str) -> Result<Option<semver::Version>> {
        let _ = name;
        Ok(None)
    }

    /// Возвращает последнюю версию (stable или pre-release в зависимости от
    /// `include_pre`) или `None`, если крейт не найден.
    ///
    /// Дефолт делегирует в [`latest_version`]: существующие реализации, не
    /// знакомые со знаком `--pre`, всегда возвращают stable.
    fn latest_version_with(
        &self,
        name: &str,
        include_pre: bool,
    ) -> Result<Option<semver::Version>> {
        let _ = include_pre;
        self.latest_version(name)
    }

    /// Ищет крейты по запросу.
    fn search(&self, query: &str, per_page: usize) -> Result<Vec<CrateSearchResult>> {
        let _ = (query, per_page);
        Ok(Vec::new())
    }

    /// Ищет крейты по запросу, включая pre-release версии в зависимости от
    /// `include_pre`.
    ///
    /// Дефолт делегирует в [`search`]: существующие реализации, не
    /// знакомые со знаком `--pre`, всегда возвращают stable.
    fn search_with_pre(
        &self,
        query: &str,
        per_page: usize,
        include_pre: bool,
    ) -> Result<Vec<CrateSearchResult>> {
        let _ = (query, per_page, include_pre);
        self.search(query, per_page)
    }

    /// Возвращает список login'ов владельцев крейта.
    ///
    /// При ошибке сети/404 возвращает пустой вектор — вызывающий
    /// интерпретирует это как «неизвестно», и компонент не считается
    /// официальным.
    fn owners(&self, name: &str) -> Result<Vec<String>> {
        let _ = name;
        Ok(Vec::new())
    }

    /// Возвращает список версий крейта из реестра (без yanked; pre-release
    /// только при `include_pre = true`).
    ///
    /// Дефолт — пустой вектор: реализации, не знакомые со списком версий,
    /// не предоставляют эту информацию.
    fn versions(&self, name: &str, include_pre: bool) -> Result<Vec<RegistryVersion>> {
        let _ = (name, include_pre);
        Ok(Vec::new())
    }

    /// Скачивает `.crate`-архив (tar.gz) крейта в память.
    fn download_crate(&self, name: &str, version: &str) -> Result<Vec<u8>> {
        let _ = (name, version);
        Err(Error::Offline(
            "скачивание крейта недоступно без фичи `network`".to_string(),
        ))
    }
}

/// Реальный клиент crates.io API (работает только с фичей `network`).
#[derive(Debug, Default, Clone, Copy)]
pub struct CratesIoRegistry;

impl RemoteRegistry for CratesIoRegistry {
    fn latest_version(&self, name: &str) -> Result<Option<semver::Version>> {
        self.latest_version_with(name, false)
    }

    fn latest_version_with(
        &self,
        name: &str,
        include_pre: bool,
    ) -> Result<Option<semver::Version>> {
        #[cfg(feature = "network")]
        {
            fetch_crates_io_with(name, &RegistryConfig::default_registry(), include_pre)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (name, include_pre);
            Ok(None)
        }
    }

    fn search(&self, query: &str, per_page: usize) -> Result<Vec<CrateSearchResult>> {
        self.search_with_pre(query, per_page, false)
    }

    fn search_with_pre(
        &self,
        query: &str,
        per_page: usize,
        include_pre: bool,
    ) -> Result<Vec<CrateSearchResult>> {
        #[cfg(feature = "network")]
        {
            fetch_crates_io_search_with(
                query,
                per_page,
                &RegistryConfig::default_registry(),
                include_pre,
            )
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (query, per_page, include_pre);
            Ok(Vec::new())
        }
    }

    fn versions(&self, name: &str, include_pre: bool) -> Result<Vec<RegistryVersion>> {
        #[cfg(feature = "network")]
        {
            fetch_crates_io_versions_with(name, &RegistryConfig::default_registry(), include_pre)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (name, include_pre);
            Ok(Vec::new())
        }
    }
}

/// Реестровый клиент с настраиваемым базовым URL.
///
/// Обёртка вокруг [`crate::registry_config::RegistryConfig`] для
/// `light search`: использует URLs из конфига вместо хардкода
/// `https://crates.io`. Позволяет подменять сервер в wiremock-тестах.
#[derive(Debug, Clone)]
pub struct RegistryClient {
    config: crate::registry_config::RegistryConfig,
}

impl RegistryClient {
    /// Создаёт клиент из [`RegistryConfig`](crate::registry_config::RegistryConfig).
    pub fn new(config: crate::registry_config::RegistryConfig) -> Self {
        Self { config }
    }

    /// Доступ к конфигурации реестра (URLs, source).
    pub fn config(&self) -> &crate::registry_config::RegistryConfig {
        &self.config
    }

    /// Загружает конфиг из проекта (файл `light.config.json`),
    /// при отсутствии — дефолтный crates.io с предупреждением.
    pub fn from_project(project_root: &Path) -> (Self, Option<String>) {
        let (config, warning) = crate::registry_config::RegistryConfig::load(project_root);
        (Self::new(config), warning)
    }
}

impl RemoteRegistry for RegistryClient {
    fn latest_version(&self, name: &str) -> Result<Option<semver::Version>> {
        self.latest_version_with(name, false)
    }

    fn latest_version_with(
        &self,
        name: &str,
        include_pre: bool,
    ) -> Result<Option<semver::Version>> {
        #[cfg(feature = "network")]
        {
            fetch_crates_io_with(name, &self.config, include_pre)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (name, include_pre);
            Ok(None)
        }
    }

    fn search(&self, query: &str, per_page: usize) -> Result<Vec<CrateSearchResult>> {
        self.search_with_pre(query, per_page, false)
    }

    fn search_with_pre(
        &self,
        query: &str,
        per_page: usize,
        include_pre: bool,
    ) -> Result<Vec<CrateSearchResult>> {
        #[cfg(feature = "network")]
        {
            fetch_crates_io_search_with(query, per_page, &self.config, include_pre)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (query, per_page, include_pre);
            Ok(Vec::new())
        }
    }

    fn versions(&self, name: &str, include_pre: bool) -> Result<Vec<RegistryVersion>> {
        #[cfg(feature = "network")]
        {
            fetch_crates_io_versions_with(name, &self.config, include_pre)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (name, include_pre);
            Ok(Vec::new())
        }
    }

    fn owners(&self, name: &str) -> Result<Vec<String>> {
        #[cfg(feature = "network")]
        {
            fetch_owners(name, &self.config)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = name;
            Ok(Vec::new())
        }
    }

    fn download_crate(&self, name: &str, version: &str) -> Result<Vec<u8>> {
        #[cfg(feature = "network")]
        {
            fetch_crate_archive(name, version, &self.config)
        }
        #[cfg(not(feature = "network"))]
        {
            let _ = (name, version);
            Err(Error::Offline(
                "скачивание крейта недоступно без фичи `network`".to_string(),
            ))
        }
    }
}

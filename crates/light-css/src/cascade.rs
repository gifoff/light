//! Матчинг селекторов и каскад: подбор правил stylesheet к элементу.
//!
//! Матчинг идёт справа налево с backtracking (итеративный DP, O(parts ×
//! ancestors)): комбинатор детей проверяет только непосредственного
//! родителя, комбинатор потомка перебирает все подходящие предки (ближайший
//! предок не всегда подходит).
//!
//! Каскад собирает совпавшие декларации и сортирует их от слабейшей к
//! сильнейшей: (`!important`, специфичность, порядок правила, порядок
//! внутри правила). `cascade_patch` применяет декларации в этом порядке,
//! поэтому `StylePatch` (last wins) даёт правильный результат.

use crate::ast::{Combinator, Compound, Declaration, Selector, Specificity, Stylesheet};
use crate::error::CssError;
use crate::patch::StylePatch;

/// Взгляд на элемент для матчинга (без зависимости от vdom).
#[derive(Debug, Clone, Copy)]
pub struct ElementView<'a> {
    /// Тег элемента.
    pub tag: &'a str,
    /// Идентификатор элемента (`id`).
    pub id: Option<&'a str>,
    /// Значение атрибута `class` целиком; разделители — пробельные символы.
    pub class: Option<&'a str>,
}

impl ElementView<'_> {
    /// Есть ли у элемента класс `name` (регистрозависимо).
    pub fn has_class(&self, name: &str) -> bool {
        self.class
            .map(|class| class.split_whitespace().any(|c| c == name))
            .unwrap_or(false)
    }
}

impl Compound {
    /// Совпадает ли составной селектор с элементом.
    ///
    /// Тег сравнивается без учёта регистра (`eq_ignore_ascii_case`), id и
    /// классы — регистрозависимо. Универсальный селектор (`*`) совпадает
    /// с любым элементом. Пустой составной селектор (без тега, id, классов
    /// и без `*`) совпадает с ничем (парсер его не производит).
    pub fn matches(&self, element: &ElementView<'_>) -> bool {
        if let Some(tag) = &self.tag
            && !tag.eq_ignore_ascii_case(element.tag)
        {
            return false;
        }
        if let Some(id) = &self.id
            && element.id != Some(id.as_str())
        {
            return false;
        }
        if self.classes.iter().any(|class| !element.has_class(class)) {
            return false;
        }
        self.tag.is_some() || self.id.is_some() || !self.classes.is_empty() || self.universal
    }
}

impl Selector {
    /// Совпадает ли сложный селектор с элементом.
    ///
    /// `ancestors` — цепочка предков от корня к непосредственному родителю
    /// (последний элемент — родитель). Матчинг выполняется итеративно
    /// (динамика справа налево) за O(parts × ancestors) времени и
    /// O(ancestors) памяти; backtracking сохранён: комбинатор детей требует
    /// непосредственного родителя, комбинатор потомка — любого предка.
    pub fn matches(&self, element: &ElementView<'_>, ancestors: &[ElementView<'_>]) -> bool {
        let p = self.parts.len();
        if p == 0 {
            return false;
        }
        let n = ancestors.len();

        // next[pos] — можно ли сопоставить `parts[k + 1..]` так, чтобы
        // `parts[k + 1]` стояла в позиции `pos` (`pos == n` — сам элемент,
        // иначе `ancestors[pos]`). Для последней части допустима только
        // позиция n.
        let mut next = vec![false; n + 1];
        next[n] = self.parts[p - 1].matches(element);

        for k in (0..p - 1).rev() {
            // suffix[i] = next[i] || next[i + 1] || … || next[n]
            let mut suffix = vec![false; n + 2];
            for i in (0..=n).rev() {
                suffix[i] = next[i] || suffix[i + 1];
            }
            let mut cur = vec![false; n + 1];
            for pos in 0..=n {
                let view = if pos == n { element } else { &ancestors[pos] };
                if !self.parts[k].matches(view) {
                    continue;
                }
                cur[pos] = match self.combinators[k] {
                    Combinator::Child => pos < n && next[pos + 1],
                    Combinator::Descendant => pos < n && suffix[pos + 1],
                };
            }
            next = cur;
        }
        next.into_iter().any(|v| v)
    }
}

/// Совпавшая декларация с весом.
#[derive(Debug, Clone, Copy)]
pub struct MatchedDeclaration<'a> {
    /// Декларация из совпавшего правила.
    pub declaration: &'a Declaration,
    /// Специфичность — максимум среди совпавших селекторов правила.
    pub specificity: Specificity,
    /// Порядковый номер правила в stylesheet.
    pub rule_order: u32,
}

/// Все совпавшие декларации, отсортированные от слабейшей к сильнейшей:
/// (`important`, специфичность, `rule_order`, порядок внутри правила).
///
/// Для правила с несколькими селекторами декларации добавляются один раз,
/// специфичность — максимум среди совпавших селекторов.
pub fn cascade<'a>(
    sheet: &'a Stylesheet,
    element: &ElementView<'_>,
    ancestors: &[ElementView<'_>],
) -> Vec<MatchedDeclaration<'a>> {
    let mut matched: Vec<MatchedDeclaration<'a>> = Vec::new();
    for rule in &sheet.rules {
        let mut max_specificity = Specificity::ZERO;
        let mut any_matched = false;
        for selector in &rule.selectors {
            if selector.matches(element, ancestors) {
                any_matched = true;
                if selector.specificity > max_specificity {
                    max_specificity = selector.specificity;
                }
            }
        }
        if any_matched {
            for declaration in &rule.declarations {
                matched.push(MatchedDeclaration {
                    declaration,
                    specificity: max_specificity,
                    rule_order: rule.order,
                });
            }
        }
    }
    // Стабильная сортировка: при равных ключах сохраняется порядок
    // вставления (порядок правил, затем порядок деклараций внутри правила).
    matched.sort_by(|a, b| {
        a.declaration
            .important
            .cmp(&b.declaration.important)
            .then_with(|| a.specificity.cmp(&b.specificity))
            .then_with(|| a.rule_order.cmp(&b.rule_order))
    });
    matched
}

/// Применяет каскад к `StylePatch`: декларации применяются от слабейшей к
/// сильнейшей, поэтому `StylePatch` (last wins) даёт правильный результат.
/// Ошибки `apply` собираются в `Vec`, а не вызывают панику.
pub fn cascade_patch(
    sheet: &Stylesheet,
    element: &ElementView<'_>,
    ancestors: &[ElementView<'_>],
) -> (StylePatch, Vec<CssError>) {
    let matched = cascade(sheet, element, ancestors);
    let mut patch = StylePatch::default();
    let mut errors: Vec<CssError> = Vec::new();
    for item in matched {
        if let Err(err) = patch.apply(item.declaration) {
            errors.push(err);
        }
    }
    (patch, errors)
}

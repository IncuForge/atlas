//! Fluent-based English text layer for Atlas Desktop.
use i18n_embed::{
    fluent::{fluent_language_loader, FluentLanguageLoader},
    LanguageLoader,
};
use rust_embed::RustEmbed;
use std::sync::OnceLock;
use unic_langid::LanguageIdentifier;

/// 把 `app/i18n` 目录嵌进二进制。每次构建会重新嵌入(debug-embed feature 已在 workspace 开)。
#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Localizations;

static LANGUAGE_LOADER: OnceLock<FluentLanguageLoader> = OnceLock::new();

/// 在 app 启动早期调用一次。
///
/// Atlas always loads its bundled English text. The parameter is retained for
/// compatibility with existing startup and settings code.
pub fn init(_override_locale: Option<&str>) {
    if LANGUAGE_LOADER.get().is_some() {
        return;
    }

    let loader = fluent_language_loader!();

    if let Err(e) = loader.load_fallback_language(&Localizations) {
        log::error!("[i18n] failed to load fallback (en) bundle: {e}");
    }
    let requested = [fallback_language()];
    if let Err(e) = i18n_embed::select(&loader, &Localizations, &requested) {
        log::warn!("[i18n] select() failed: {e} — running with fallback only");
    }

    log::info!(
        "[i18n] initialized; current_languages={:?}, fallback={}",
        loader.current_languages(),
        loader.fallback_language()
    );

    propagate_ui_locale(&loader);

    let _ = LANGUAGE_LOADER.set(loader);
}

fn propagate_ui_locale(loader: &FluentLanguageLoader) {
    let langs = loader.current_languages();
    if let Some(li) = langs.first() {
        warpui::set_ui_locale(li.to_string());
    }
}

fn fallback_language() -> LanguageIdentifier {
    "en".parse().expect("en is a valid language identifier")
}

/// 取全局 loader。`init()` 没调过时返回 `None`(早期/测试代码可用 [`t_or`] 兜底)。
pub fn loader() -> Option<&'static FluentLanguageLoader> {
    LANGUAGE_LOADER.get()
}

/// 切换运行时 locale(在 `init()` 之后任意时刻可调)。
///
/// 实现细节:`FluentLanguageLoader::load_languages` 内部用 RwLock 保护语言数据,
/// 故 `&loader` 即可热替换,无需重建。但 **已渲染的 UI 文本不会自动刷新** ——
/// `t!()` 返回的是当时拷贝的 `String`,要看到新语言需要 view 重建/重绘。
/// 调用方可决定是否触发全局重绘,或提示用户重启。
///
/// Atlas only supports its English text bundle.
pub fn set_locale(locale: &str) {
    let Some(loader) = LANGUAGE_LOADER.get() else {
        log::warn!("[i18n] set_locale({locale:?}) called before init() — ignoring");
        return;
    };
    if locale != "en" {
        log::warn!("[i18n] ignoring unsupported locale {locale:?}; Atlas uses English");
    }
    let lang_id = fallback_language();
    if let Err(e) = loader.load_languages(&Localizations, &[lang_id]) {
        log::warn!("[i18n] set_locale({locale:?}) failed: {e}");
        return;
    }
    log::info!(
        "[i18n] locale switched to {locale:?}; current_languages={:?}",
        loader.current_languages()
    );
    propagate_ui_locale(loader);
}

/// Resets to Atlas's bundled English text.
pub fn reset_to_system_locale() {
    let Some(loader) = LANGUAGE_LOADER.get() else {
        return;
    };
    let requested = [fallback_language()];
    if let Err(e) = i18n_embed::select(loader, &Localizations, &requested) {
        log::warn!("[i18n] reset_to_system_locale failed: {e}");
    }
    propagate_ui_locale(loader);
}

/// 获取已激活的语言列表(主选 + fallback)。仅供调试 / settings UI 显示用。
pub fn current_languages() -> Vec<LanguageIdentifier> {
    LANGUAGE_LOADER
        .get()
        .map(|l| l.current_languages())
        .unwrap_or_default()
}

/// 业务层主入口:`t!("key")` 或 `t!("key", name = value, count = 3)`。
///
/// - 包了 `i18n_embed_fl::fl!`,但额外做了"loader 未初始化"的兜底:
///   返回 key 本身,避免 panic
/// - 返回 `String`(直接喂给 GPUI Text/label_text,无需额外转换)
#[macro_export]
macro_rules! t {
    ($message_id:literal $(,)?) => {{
        match $crate::i18n::loader() {
            Some(loader) => ::i18n_embed_fl::fl!(loader, $message_id),
            None => {
                ::log::warn!(
                    "[i18n] t!({:?}) called before init(); returning key as-is",
                    $message_id
                );
                String::from($message_id)
            }
        }
    }};
    ($message_id:literal, $($args:tt)*) => {{
        match $crate::i18n::loader() {
            Some(loader) => ::i18n_embed_fl::fl!(loader, $message_id, $($args)*),
            None => {
                ::log::warn!(
                    "[i18n] t!({:?}, ...) called before init(); returning key as-is",
                    $message_id
                );
                String::from($message_id)
            }
        }
    }};
}

/// 与 `t!` 等价,但返回 `&'static str`(每次调用都会通过 `Box::leak` 永久占用一段堆)。
///
/// 使用约束:**仅在 `LazyLock`/一次性初始化里调用**(如 `StaticCommand` 这种 struct
/// 字段是 `&'static str`、又必须从 fluent 取文本的场景)。**禁止在热路径或循环里使用**,
/// 否则会持续泄漏内存。编译期仍享受 `fl!()` 的 key 校验。
#[macro_export]
macro_rules! t_static {
    ($message_id:literal $(,)?) => {{
        let s: String = $crate::t!($message_id);
        &*::std::boxed::Box::leak(s.into_boxed_str())
    }};
}

/// 同 `t!` 但带显式默认值,适合极早期/loader 未就绪场景。
pub fn t_or(message_id: &str, fallback: &str) -> String {
    match LANGUAGE_LOADER.get() {
        Some(loader) if loader.has(message_id) => loader.get(message_id),
        _ => fallback.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_is_idempotent() {
        init(Some("en"));
        init(Some("en"));
        assert!(loader().is_some());
    }

    #[test]
    fn fallback_chain_works() {
        init(Some("en"));
        let loader = loader().unwrap();
        assert_eq!(loader.get("common-ok"), "OK");
        // 不存在的 key — fluent 会返回 key 本身或带 marker 的字符串
        let missing = loader.get("definitely-does-not-exist");
        assert!(missing.contains("definitely-does-not-exist"));
    }
}

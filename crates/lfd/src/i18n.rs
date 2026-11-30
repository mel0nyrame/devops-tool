use std::env;
#[cfg(target_os = "macos")]
use std::{fmt, io};

#[derive(Clone, Copy)]
pub enum Language {
    English,
    SimplifiedChinese,
}

impl Language {
    pub fn current() -> Self {
        if let Some(language) = env::var("LFD_LANG").ok().as_deref().and_then(Self::parse) {
            return language;
        }
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|key| env::var(key).ok())
            .find(|value| !value.trim().is_empty())
            .as_deref()
            .and_then(Self::parse)
            .unwrap_or(Self::English)
    }

    fn parse(value: &str) -> Option<Self> {
        let tag = value
            .trim()
            .split(['.', '@'])
            .next()?
            .to_ascii_lowercase()
            .replace('_', "-");
        let mut parts = tag.split('-');
        match (parts.next(), parts.next()) {
            (Some("en"), _) => Some(Self::English),
            (Some("zh"), None | Some("hans" | "cn" | "sg")) => Some(Self::SimplifiedChinese),
            _ => None,
        }
    }
}

macro_rules! tr {
    ($language:expr, $english:literal, $chinese:literal $(,)?) => {
        match $language {
            $crate::i18n::Language::English => $english,
            $crate::i18n::Language::SimplifiedChinese => $chinese,
        }
    };
    ($language:expr, $english:literal, $chinese:literal, $($args:tt)+) => {
        match $language {
            $crate::i18n::Language::English => format!($english, $($args)+),
            $crate::i18n::Language::SimplifiedChinese => format!($chinese, $($args)+),
        }
    };
}
pub(crate) use tr;

// Keep the original I/O error kind. Translate lfd messages where they are displayed.
#[cfg(target_os = "macos")]
#[derive(Debug)]
pub struct Diagnostic {
    english: String,
    chinese: String,
}

#[cfg(target_os = "macos")]
impl Diagnostic {
    pub fn new(english: impl Into<String>, chinese: impl Into<String>) -> Self {
        Self {
            english: english.into(),
            chinese: chinese.into(),
        }
    }

    pub fn context(english: &str, chinese: &str, error: &io::Error) -> io::Error {
        io::Error::new(
            error.kind(),
            Self::new(
                format!("{english}: {}", Self::display(Language::English, error)),
                format!(
                    "{chinese}：{}",
                    Self::display(Language::SimplifiedChinese, error)
                ),
            ),
        )
    }

    pub fn display(language: Language, error: &io::Error) -> String {
        match error
            .get_ref()
            .and_then(|source| source.downcast_ref::<Self>())
        {
            Some(message) => match language {
                Language::English => message.english.clone(),
                Language::SimplifiedChinese => message.chinese.clone(),
            },
            None => error.to_string(),
        }
    }
}

#[cfg(target_os = "macos")]
impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.english)
    }
}

#[cfg(target_os = "macos")]
impl std::error::Error for Diagnostic {}

#[cfg(target_os = "macos")]
macro_rules! diagnostic {
    ($english:literal, $chinese:literal $(,)?) => {
        std::io::Error::other($crate::i18n::Diagnostic::new($english, $chinese))
    };
    ($english:literal, $chinese:literal, $($args:tt)+) => {
        std::io::Error::other($crate::i18n::Diagnostic::new(
            format!($english, $($args)+),
            format!($chinese, $($args)+),
        ))
    };
}
#[cfg(target_os = "macos")]
pub(crate) use diagnostic;

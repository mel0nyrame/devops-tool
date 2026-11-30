#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod bundle;
#[cfg(target_os = "macos")]
mod cleanup;
#[cfg(target_os = "macos")]
mod discovery;
#[cfg(target_os = "macos")]
mod homebrew;
mod i18n;
#[cfg(target_os = "macos")]
mod locations;
#[cfg(target_os = "macos")]
mod plist;
#[cfg(target_os = "macos")]
mod receipt;
#[cfg(target_os = "macos")]
mod ui;

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    use std::io::{self, IsTerminal};

    use i18n::{Diagnostic, Language, tr};

    let language = Language::current();

    if std::env::args_os().len() != 1 {
        return Err(io::Error::other(tr!(
            language,
            "lfd does not take arguments; enter an application name or identifier interactively",
            "lfd 不接受命令行参数。请在交互界面输入应用名称或标识符。"
        )));
    }
    let locations = locations::Locations::current()
        .map_err(|error| io::Error::new(error.kind(), Diagnostic::display(language, &error)))?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(tr!(
            language,
            "lfd requires an interactive terminal",
            "lfd 需要交互式终端。"
        )));
    }
    ratatui::run(|terminal| app::run(terminal, &locations, language))
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    let language = i18n::Language::current();
    eprintln!(
        "{}",
        i18n::tr!(
            language,
            "lfd is only supported on macOS",
            "lfd 仅支持 macOS。"
        )
    );
    std::process::ExitCode::FAILURE
}

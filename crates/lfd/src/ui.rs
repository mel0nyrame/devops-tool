use std::{collections::BTreeSet, path::Path};

use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, BorderType, Borders, HighlightSpacing, List, ListItem, ListState, Padding,
        Paragraph, Wrap,
    },
};

use crate::{
    cleanup::{CONTAINER_METADATA, MoveResult, Outcome},
    discovery::{
        ArtifactKind, BundleMatch, CheckIssue, CheckSource, Evidence, Identity, Item, MainProgram,
        Report, SelectionBlocker, read_only,
    },
    i18n::{Diagnostic, Language, tr},
};

const ACCENT: Style = Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD);
const STRONG: Style = Style::new().add_modifier(Modifier::BOLD);
const FOCUS: Style = STRONG
    .add_modifier(Modifier::REVERSED)
    .remove_modifier(Modifier::DIM);
const MUTED: Style = Style::new().add_modifier(Modifier::DIM);
const WARNING: Style = STRONG.fg(Color::Yellow);
const DANGER: Style = STRONG.fg(Color::Red);

#[derive(Clone, Copy, PartialEq)]
pub enum SearchMode {
    Exact,
    Fuzzy,
    Leftovers,
}

impl SearchMode {
    pub fn next(self) -> Self {
        match self {
            Self::Exact => Self::Fuzzy,
            Self::Fuzzy => Self::Leftovers,
            Self::Leftovers => Self::Exact,
        }
    }

    fn position(self) -> u8 {
        match self {
            Self::Exact => 1,
            Self::Fuzzy => 2,
            Self::Leftovers => 3,
        }
    }

    fn name(self, language: Language) -> &'static str {
        match self {
            Self::Exact => tr!(language, "Exact search", "精确查找"),
            Self::Fuzzy => tr!(language, "Fuzzy search", "模糊搜索"),
            Self::Leftovers => tr!(language, "Leftover scan", "残留扫描"),
        }
    }

    fn action(self, language: Language) -> &'static str {
        match self {
            Self::Exact => tr!(language, "Exact search", "精确查找"),
            Self::Fuzzy => tr!(language, "Fuzzy search", "模糊搜索"),
            Self::Leftovers => tr!(language, "Scan for leftovers", "扫描残留"),
        }
    }

    fn field_label(self, language: Language) -> &'static str {
        match self {
            Self::Exact => tr!(language, "Exact name or identifier", "精确名称或标识符"),
            Self::Fuzzy => tr!(language, "Name fragment", "名称片段"),
            Self::Leftovers => "",
        }
    }

    fn help(self, language: Language) -> &'static str {
        match self {
            Self::Exact => tr!(
                language,
                "Application name or Bundle ID, command name, Homebrew package, or .pkg package ID.",
                "输入应用名称、Bundle ID、命令名、Homebrew 包名或 .pkg 包标识符。"
            ),
            Self::Fuzzy => tr!(
                language,
                "Part of a name; case does not matter. The results are read-only.",
                "名称片段，不区分大小写。结果仅供查看。"
            ),
            Self::Leftovers => tr!(
                language,
                "No query; the scan reads entry names in the user data directories. The results are read-only.",
                "无需输入。扫描读取用户数据目录中的条目名称。结果仅供查看。"
            ),
        }
    }
}

pub fn draw_search(
    frame: &mut Frame,
    language: Language,
    mode: SearchMode,
    input: &str,
    error: &str,
) {
    let body = screen(
        frame,
        tr!(language, "Search", "查找"),
        "",
        &[
            ("Tab", tr!(language, "Next mode", "切换模式")),
            ("Enter", mode.action(language)),
            ("Esc", tr!(language, "Quit", "退出")),
        ],
    );
    let [card] = Layout::horizontal([Constraint::Max(76)])
        .flex(Flex::Center)
        .areas(body);
    let [card] = Layout::vertical([Constraint::Max(12)])
        .flex(Flex::Center)
        .areas(card);
    let block = section(tr!(language, "Find an application", "查找应用"));
    let inner = block.inner(card);
    frame.render_widget(block, card);
    let [mode_line, help, field, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(if inner.width < 42 { 3 } else { 2 }),
        Constraint::Length(if mode == SearchMode::Leftovers { 0 } else { 3 }),
        Constraint::Min(0),
    ])
    .areas(inner);
    let position = tr!(language, "Mode {}/3", "模式 {}/3", mode.position());
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(position, MUTED),
            Span::raw("  "),
            Span::styled(mode.name(language), STRONG),
        ])),
        mode_line,
    );
    frame.render_widget(
        Paragraph::new(mode.help(language)).wrap(Wrap { trim: true }),
        help,
    );

    if mode != SearchMode::Leftovers {
        let field_block = section(mode.field_label(language)).border_style(ACCENT);
        let field_width = usize::from(field_block.inner(field).width);
        let line = Line::from(vec![Span::raw(visible(input)), Span::styled(" ", FOCUS)]);
        let offset = line
            .width()
            .saturating_sub(field_width)
            .min(u16::MAX.into()) as u16;
        frame.render_widget(
            Paragraph::new(line).scroll((0, offset)).block(field_block),
            field,
        );
    }
    let message = if error.is_empty() {
        Line::from(tr!(
            language,
            "Search checks local locations and leaves your files untouched.",
            "查找只读取本机信息。"
        ))
    } else {
        Line::styled(error, DANGER)
    };
    frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), hint);
}

pub fn draw_choices(
    frame: &mut Frame,
    language: Language,
    query: &str,
    identities: &[Identity],
    selection: &mut ListState,
    scroll: u16,
) {
    let body = screen(
        frame,
        tr!(language, "Choose one application", "选择一个应用"),
        query,
        &[
            ("↑/↓", tr!(language, "Browse", "浏览")),
            ("PgUp/PgDn", tr!(language, "Details", "详情")),
            ("Enter", tr!(language, "Choose", "选择")),
            ("q / Esc", tr!(language, "Quit", "退出")),
        ],
    );
    let [hint, main] = Layout::vertical([
        Constraint::Length(if body.width < 64 { 2 } else { 1 }),
        Constraint::Min(0),
    ])
    .areas(body);
    frame.render_widget(
        Paragraph::new(tr!(
            language,
            "Name-only artifacts are not assigned to a selected identity.",
            "仅按名称匹配的项目不会归入所选身份。"
        ))
        .wrap(Wrap { trim: true }),
        hint,
    );
    let [left, right] = browser(main, 55);
    let rows = identities.iter().map(|identity| {
        ListItem::new(Text::from(vec![
            Line::styled(identity_label(language, identity), STRONG),
            Line::from(display_path(identity.path())),
        ]))
    });
    frame.render_stateful_widget(
        list(
            rows,
            tr!(language, "Matches · {}", "匹配项 · {}", identities.len()),
        ),
        left,
        selection,
    );
    if let Some(identity) = selection.selected().and_then(|index| identities.get(index)) {
        let mut details = vec![
            Line::styled(identity_label(language, identity), STRONG),
            Line::from(display_path(identity.path())),
        ];
        if let Identity::Homebrew(package) = identity
            && let Some(app) = package.single_application()
        {
            details.extend([
                Line::default(),
                Line::styled(
                    tr!(
                        language,
                        "Bundle ID: {}",
                        "Bundle ID：{}",
                        visible(app.identifier().unwrap_or(tr!(
                            language,
                            "unavailable",
                            "无法取得"
                        )))
                    ),
                    STRONG,
                ),
                Line::from(display_path(&app.path)),
            ]);
        }
        frame.render_widget(
            panel(details, tr!(language, "Installation", "安装信息"), scroll),
            right,
        );
    }
}

fn identity_label(language: Language, identity: &Identity) -> String {
    match identity {
        Identity::Application(app) => {
            tr!(
                language,
                "Bundle ID: {}",
                "Bundle ID：{}",
                visible(
                    app.identifier()
                        .unwrap_or(tr!(language, "unavailable", "无法取得"))
                )
            )
        }
        Identity::PackageReceipt(receipt) => {
            tr!(
                language,
                "Package ID: {}",
                "包标识符：{}",
                visible(&receipt.identifier)
            )
        }
        Identity::Command(item) => tr!(
            language,
            "Executable: {}",
            "可执行文件：{}",
            visible(&item.path.file_name().unwrap_or_default().to_string_lossy())
        ),
        Identity::Homebrew(package) => tr!(
            language,
            "Homebrew {}: {}",
            "Homebrew {}：{}",
            package.kind.name(),
            visible(
                &package
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
        ),
    }
}

pub fn draw_report(
    frame: &mut Frame,
    language: Language,
    query: &str,
    report: &Report,
    selection: &mut ListState,
    marked: &BTreeSet<usize>,
    empty_preview: bool,
    scroll: u16,
) {
    let mut keys = vec![
        ("↑/↓", tr!(language, "Browse", "浏览")),
        ("PgUp/PgDn", tr!(language, "Evidence", "证据")),
    ];
    if !report.issues.is_empty() {
        keys.push(("i", tr!(language, "Check issues", "检查问题")));
    }
    keys.push(("q / Esc", tr!(language, "Quit", "退出")));
    let body = screen(frame, tr!(language, "Results", "结果"), query, &keys);
    let (title, status, tone) = match report.main_program {
        MainProgram::Found => (
            tr!(language, "Related items", "关联项"),
            tr!(
                language,
                "Main program found in the checked locations.",
                "在已检查的位置找到主程序。"
            ),
            ACCENT,
        ),
        MainProgram::NotFound => (
            tr!(language, "Leftover candidates", "残留候选"),
            tr!(
                language,
                "Main program not found in the checked locations.\nThis does not prove uninstallation.",
                "在已检查的位置未找到主程序。\n此结果无法证明应用已卸载。"
            ),
            WARNING,
        ),
        MainProgram::Incomplete => (
            tr!(language, "Possible matches", "可能匹配"),
            tr!(
                language,
                "Main program check incomplete.",
                "主程序检查未完成。"
            ),
            WARNING,
        ),
    };
    let mut summary = vec![Line::from(vec![
        Span::styled(title, tone),
        Span::raw(if report.items.len() == 1 {
            tr!(language, "  ·  1 item", "  ·  1 项").to_owned()
        } else {
            tr!(language, "  ·  {} items", "  ·  {} 项", report.items.len())
        }),
    ])];
    summary.extend(status.lines().map(Line::from));
    if !report.issues.is_empty() {
        summary.push(Line::styled(
            tr!(
                language,
                "Uncheckable locations: {}",
                "无法检查的位置：{}",
                report.issues.len()
            ),
            WARNING,
        ));
    }
    let selection_disabled = matches!(
        report
            .container_program
            .or_else(|| cfg!(feature = "test-fixtures").then_some(report.selection_program)),
        Some(MainProgram::Incomplete)
    );
    let focused = selection
        .selected()
        .and_then(|index| report.items.get(index));
    let mut selection_line = vec![Span::styled(
        tr!(language, "Selected: {}", "已勾选：{}", marked.len()),
        STRONG,
    )];
    if empty_preview {
        selection_line.push(Span::raw(tr!(
            language,
            " · Nothing selected for preview.",
            " · 未勾选任何预览项。"
        )));
    } else {
        if focused.is_some_and(|item| item.selection_blocker(report).is_none()) {
            selection_line.extend([
                Span::raw(" · "),
                Span::styled("Space", ACCENT),
                Span::raw(tr!(language, " toggle", " 勾选或取消")),
            ]);
        }
        if !marked.is_empty() {
            selection_line.extend([
                Span::raw(" · "),
                Span::styled("Enter", ACCENT),
                Span::raw(tr!(language, " preview", " 预览")),
            ]);
        }
    }
    let selected_height = if selection_disabled {
        if body.width < 66 { 3 } else { 2 }
    } else if empty_preview && body.width < 45 {
        2
    } else {
        1
    };
    let [header, main, footer] = Layout::vertical([
        Constraint::Length(summary.len() as u16 + u16::from(body.width < 52)),
        Constraint::Min(0),
        Constraint::Length(selected_height),
    ])
    .areas(body);
    frame.render_widget(Paragraph::new(summary).wrap(Wrap { trim: true }), header);
    let [left, right] = browser(main, 29);
    let rows = report.items.iter().enumerate().map(|(index, item)| {
        let name = visible(&item.path.file_name().unwrap_or_default().to_string_lossy());
        let (checkbox, indent) = if item.selection_blocker(report).is_some() {
            ("", "")
        } else if marked.contains(&index) {
            ("[x] ", "    ")
        } else {
            ("[ ] ", "    ")
        };
        ListItem::new(Text::from(vec![
            Line::from(format!("{checkbox}{name}")),
            Line::styled(format!("{indent}{}", kind_name(language, item.kind)), MUTED),
        ]))
    });
    if let Some(item) = focused {
        frame.render_stateful_widget(
            list(rows, tr!(language, "Matches", "匹配项")),
            left,
            selection,
        );
        frame.render_widget(
            panel(
                evidence(
                    language,
                    item,
                    item.selection_blocker(report)
                        .map(|reason| blocker_text(language, reason)),
                ),
                tr!(language, "Evidence", "证据"),
                scroll,
            ),
            right,
        );
    } else {
        frame.render_widget(
            panel(
                tr!(language, "No matching items.", "没有匹配项。"),
                tr!(language, "Matches", "匹配项"),
                0,
            ),
            main,
        );
    }

    let mut controls = vec![Line::from(selection_line)];
    if selection_disabled {
        controls.push(Line::styled(
            tr!(
                language,
                "Selection disabled: required main program checks incomplete.",
                "无法勾选：必要的主程序检查未完成。"
            ),
            WARNING,
        ));
    }
    frame.render_widget(Paragraph::new(controls).wrap(Wrap { trim: true }), footer);
}

pub fn draw_scanning(frame: &mut Frame, language: Language) {
    let body = screen(frame, tr!(language, "Leftover scan", "残留扫描"), "", &[]);
    frame.render_widget(
        Paragraph::new(tr!(language, "Scanning for leftovers…", "正在扫描残留……")),
        body,
    );
}

pub fn draw_read_only(
    frame: &mut Frame,
    language: Language,
    report: &read_only::Report,
    selection: &mut ListState,
    scroll: u16,
) {
    let data_issue = matches!(report.mode, read_only::Mode::Leftovers { .. })
        && report
            .issues
            .iter()
            .any(|issue| issue.source == CheckSource::UserData);
    let (title, status) = match &report.mode {
        read_only::Mode::Fuzzy { .. } => (
            tr!(language, "Fuzzy matches", "模糊匹配"),
            tr!(language, "Read-only results.", "结果仅供查看。"),
        ),
        read_only::Mode::Leftovers { limit } => {
            let status = match limit {
                Some(read_only::ScanLimit::Time) => tr!(
                    language,
                    "Scan incomplete: time budget reached.",
                    "扫描未完成：已达到时间预算。"
                ),
                Some(read_only::ScanLimit::Count) => tr!(
                    language,
                    "Scan incomplete: scan limit reached.",
                    "扫描未完成：已达到扫描上限。"
                ),
                None if data_issue => tr!(
                    language,
                    "Scan incomplete: some data entries could not be checked.",
                    "扫描未完成：部分数据条目无法检查。"
                ),
                None => tr!(
                    language,
                    "Read-only results. These do not prove uninstallation.",
                    "结果仅供查看。未找到主程序不等于应用已卸载。"
                ),
            };
            (
                tr!(language, "Unqueried leftover scan", "无查询残留扫描"),
                status,
            )
        }
    };
    let mut keys = vec![
        ("↑/↓", tr!(language, "Browse", "浏览")),
        ("PgUp/PgDn", tr!(language, "Evidence", "证据")),
    ];
    if !report.issues.is_empty() {
        keys.push(("i", tr!(language, "Check issues", "检查问题")));
    }
    keys.extend([
        ("b", tr!(language, "Search prompt", "返回输入页")),
        ("q / Esc", tr!(language, "Quit", "退出")),
    ]);
    let body = screen(frame, title, report.query(), &keys);
    let mut summary = vec![Line::from(status)];
    if data_issue && matches!(report.mode, read_only::Mode::Leftovers { limit: Some(_) }) {
        summary.push(Line::styled(
            tr!(
                language,
                "Some data entries could not be checked.",
                "部分数据条目无法检查。"
            ),
            WARNING,
        ));
    }
    if !report.issues.is_empty() {
        summary.push(Line::styled(
            tr!(
                language,
                "Uncheckable locations: {}",
                "无法检查的位置：{}",
                report.issues.len()
            ),
            WARNING,
        ));
    }
    let [header, main] = Layout::vertical([
        Constraint::Length(summary.len() as u16 + u16::from(body.width < 86)),
        Constraint::Min(0),
    ])
    .areas(body);
    frame.render_widget(Paragraph::new(summary).wrap(Wrap { trim: true }), header);

    let Some(entry) = selection
        .selected()
        .and_then(|index| report.matches.get(index))
    else {
        frame.render_widget(
            panel(
                tr!(language, "No matching items.", "没有匹配项。"),
                tr!(language, "Matches", "匹配项"),
                0,
            ),
            main,
        );
        return;
    };
    let [left, right] = browser(main, 32);
    let rows = report.matches.iter().map(|entry| {
        let name = visible(
            &entry
                .item
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        );
        let description = match &entry.scan_evidence {
            Some(scan) => scan_status(language, scan.main_program),
            None => kind_name(language, entry.item.kind),
        };
        ListItem::new(Text::from(vec![
            Line::from(name),
            Line::styled(description, MUTED),
        ]))
    });
    frame.render_stateful_widget(
        list(rows, tr!(language, "Matches", "匹配项")),
        left,
        selection,
    );
    let mut details = evidence(
        language,
        &entry.item,
        Some(tr!(language, "read-only search result", "只读查找结果")),
    );
    match &entry.scan_evidence {
        Some(scan) => {
            details.lines.extend([
                Line::default(),
                Line::styled(scan_status(language, scan.main_program), WARNING),
                Line::from(tr!(
                    language,
                    "Name suggests Bundle ID: {}",
                    "名称提供的 Bundle ID 线索：{}",
                    visible(&scan.identifier)
                )),
            ]);
            if matches!(scan.main_program, MainProgram::NotFound) {
                details.lines.push(Line::from(tr!(
                    language,
                    "Main program not found in the checked locations.",
                    "在已检查的位置未找到主程序。"
                )));
            }
            if scan.matched_check_incomplete {
                details.lines.push(Line::from(tr!(
                    language,
                    "A check linked to this Bundle ID could not be completed.",
                    "与此 Bundle ID 关联的一项检查未完成。"
                )));
            }
            if scan.unassigned_check_incomplete {
                details.lines.push(Line::from(tr!(
                    language,
                    "Some failed checks could not be tied to a Bundle ID.",
                    "部分检查失败，且无法确定这些检查对应的 Bundle ID。"
                )));
            }
        }
        None => details.lines.push(Line::from(tr!(
            language,
            "Name contains the search term (case-insensitive).",
            "名称包含输入的片段，不区分大小写。"
        ))),
    }
    frame.render_widget(
        panel(details, tr!(language, "Evidence", "证据"), scroll),
        right,
    );
}

fn scan_status(language: Language, program: MainProgram) -> &'static str {
    match program {
        MainProgram::Found => tr!(language, "Main program found", "已找到主程序"),
        MainProgram::NotFound => tr!(language, "Leftover candidate", "残留候选"),
        MainProgram::Incomplete => tr!(language, "Possible match", "可能匹配"),
    }
}

pub fn draw_preview(
    frame: &mut Frame,
    language: Language,
    items: &[&Item],
    move_to_trash: bool,
    scroll: u16,
) {
    let body = screen(
        frame,
        tr!(language, "Cleanup preview", "清理预览"),
        "",
        &[
            ("←/→", tr!(language, "Choose", "选择")),
            ("Enter", tr!(language, "Confirm", "确认")),
            ("Esc", tr!(language, "Return", "返回")),
            ("PgUp/PgDn", tr!(language, "Scroll", "滚动")),
        ],
    );
    let [details, actions] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(2)]).areas(body);
    let mut lines = vec![
        Line::styled(
            tr!(
                language,
                "Only these paths will be moved if you confirm Move to Trash.",
                "确认「移到废纸篓」后，只会移动以下路径。"
            ),
            WARNING,
        ),
        Line::default(),
    ];
    for item in items {
        lines.push(Line::styled(display_path(&item.path), STRONG));
        if item.file_type.is_dir() {
            lines.push(Line::from(tr!(
                language,
                "Includes all descendants.",
                "包含目录中的所有子项。"
            )));
        }
        lines.push(Line::from(tr!(
            language,
            "Risk: {}.",
            "风险：{}。",
            risk(language, item.kind)
        )));
        lines.push(Line::default());
    }
    frame.render_widget(
        panel(
            lines,
            tr!(
                language,
                "Paths to move · {}",
                "待移动路径 · {}",
                items.len()
            ),
            scroll,
        ),
        details,
    );
    let [cancel, trash] = if move_to_trash {
        [
            Span::raw(tr!(language, "  Cancel  ", "  取消  ")),
            Span::styled(
                tr!(language, "[ Move to Trash ]", "[ 移到废纸篓 ]"),
                DANGER.add_modifier(Modifier::REVERSED),
            ),
        ]
    } else {
        [
            Span::styled(tr!(language, "[ Cancel ]", "[ 取消 ]"), FOCUS),
            Span::styled(tr!(language, "  Move to Trash  ", "  移到废纸篓  "), DANGER),
        ]
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![cancel, Span::raw("   "), trash])).right_aligned(),
        actions,
    );
}

pub fn draw_outcomes(frame: &mut Frame, language: Language, outcomes: &[Outcome], scroll: u16) {
    let body = screen(
        frame,
        tr!(language, "Cleanup results", "清理结果"),
        "",
        &[
            ("PgUp/PgDn", tr!(language, "Scroll", "滚动")),
            ("q / Esc", tr!(language, "Quit", "退出")),
        ],
    );
    let mut lines = Vec::new();
    for outcome in outcomes {
        let status = match &outcome.result {
            MoveResult::Moved => {
                Line::styled(tr!(language, "Moved to Trash", "已移到废纸篓"), ACCENT)
            }
            MoveResult::Skipped(reason) => Line::styled(
                tr!(
                    language,
                    "Skipped: {}",
                    "已跳过：{}",
                    visible(&Diagnostic::display(language, reason))
                ),
                WARNING,
            ),
            MoveResult::Failed(reason) => Line::styled(
                tr!(
                    language,
                    "Failed: {}",
                    "失败：{}",
                    visible(&Diagnostic::display(language, reason))
                ),
                DANGER,
            ),
        };
        lines.extend([
            status,
            Line::from(display_path(&outcome.path)),
            Line::default(),
        ]);
    }
    frame.render_widget(
        panel(
            lines,
            tr!(
                language,
                "Paths reviewed · {}",
                "已复核路径 · {}",
                outcomes.len()
            ),
            scroll,
        ),
        body,
    );
}

pub fn draw_issues(
    frame: &mut Frame,
    language: Language,
    query: &str,
    issues: &[CheckIssue],
    selection: &mut ListState,
    scroll: u16,
    from_read_only: bool,
) {
    let mut keys = vec![
        ("↑/↓", tr!(language, "Browse", "浏览")),
        ("PgUp/PgDn", tr!(language, "Details", "详情")),
        ("i", tr!(language, "Results", "结果")),
    ];
    if from_read_only {
        keys.push(("b", tr!(language, "Search prompt", "返回输入页")));
    }
    keys.push(("q / Esc", tr!(language, "Quit", "退出")));
    let body = screen(
        frame,
        tr!(language, "Uncheckable locations", "无法检查的位置"),
        query,
        &keys,
    );
    let [left, right] = browser(body, 29);
    let rows = issues
        .iter()
        .map(|issue| visible(&issue.path.file_name().unwrap_or_default().to_string_lossy()));
    frame.render_stateful_widget(
        list(
            rows,
            tr!(language, "Locations · {}", "位置 · {}", issues.len()),
        ),
        left,
        selection,
    );
    if let Some(issue) = selection.selected().and_then(|index| issues.get(index)) {
        let source = match issue.source {
            CheckSource::Applications => tr!(language, "Application directory", "应用目录"),
            CheckSource::BundleMetadata => tr!(language, "Bundle metadata", "应用包元数据"),
            CheckSource::PathCommand => tr!(language, "PATH command check", "PATH 命令检查"),
            CheckSource::Homebrew => tr!(
                language,
                "Homebrew location or record",
                "Homebrew 位置或记录"
            ),
            CheckSource::UserData => tr!(language, "User data location", "用户数据位置"),
            CheckSource::PackageReceipts => {
                tr!(language, "Registered .pkg receipts", "已登记的 .pkg 收据")
            }
            CheckSource::PackageReceiptPaths => tr!(
                language,
                "Path recorded by a registered .pkg receipt",
                "已登记的 .pkg 收据记录的路径"
            ),
            CheckSource::ReferenceContent => {
                tr!(language, "Shared reference source", "共享引用来源")
            }
        };
        let reason = if issue.error.raw_os_error() == Some(libc::ELOOP) {
            tr!(
                language,
                "symbolic link not followed: {}",
                "未跟随符号链接：{}",
                issue.error
            )
        } else {
            Diagnostic::display(language, &issue.error)
        };
        let lines = vec![
            Line::styled(display_path(&issue.path), STRONG),
            Line::default(),
            Line::styled(source, STRONG),
            Line::from(visible(&reason)),
        ];
        frame.render_widget(
            panel(lines, tr!(language, "Could not check", "检查失败"), scroll),
            right,
        );
    }
}

fn screen(frame: &mut Frame, title: &str, query: &str, keys: &[(&str, &str)]) -> Rect {
    let area = frame.area();
    let shortcuts = Line::from(
        keys.iter()
            .enumerate()
            .flat_map(|(index, &(key, action))| {
                [
                    Span::raw(if index == 0 { "" } else { "   " }),
                    Span::styled(key, ACCENT),
                    Span::raw(" "),
                    Span::raw(action),
                ]
            })
            .collect::<Vec<_>>(),
    );
    let footer_height = if shortcuts.width() + 2 <= usize::from(area.width) {
        2
    } else {
        3
    };
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(0),
        Constraint::Length(footer_height),
    ])
    .horizontal_margin(1)
    .areas(area);
    let mut heading = vec![
        Span::styled(" lfd ", FOCUS),
        Span::raw("  "),
        Span::styled(title, STRONG),
    ];
    if !query.is_empty() {
        heading.extend([Span::raw("  /  "), Span::raw(visible(query))]);
    }
    frame.render_widget(
        Paragraph::new(Line::from(heading)).block(
            Block::new()
                .borders(Borders::BOTTOM)
                .border_style(Style::new().fg(Color::DarkGray)),
        ),
        header,
    );
    frame.render_widget(
        Paragraph::new(shortcuts).wrap(Wrap { trim: true }).block(
            Block::new()
                .borders(Borders::TOP)
                .border_style(Style::new().fg(Color::DarkGray)),
        ),
        footer,
    );
    body
}

fn browser(area: Rect, list_width: u16) -> [Rect; 2] {
    if area.width < 86 {
        let list_rows = (area.height / 3).max(if area.height >= 14 { 6 } else { 4 });
        Layout::vertical([Constraint::Length(list_rows), Constraint::Min(0)]).areas(area)
    } else {
        Layout::horizontal([Constraint::Percentage(list_width), Constraint::Min(0)])
            .spacing(1)
            .areas(area)
    }
}

fn section<'a>(title: impl std::fmt::Display) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::DarkGray))
        .title(format!(" {title} "))
        .title_style(STRONG)
        .padding(Padding::horizontal(1))
}

fn list<'a>(
    rows: impl IntoIterator<Item = impl Into<ListItem<'a>>>,
    title: impl std::fmt::Display,
) -> List<'a> {
    List::new(rows)
        .block(section(title))
        .highlight_style(FOCUS)
        .highlight_symbol("› ")
        .highlight_spacing(HighlightSpacing::Always)
}

fn panel<'a>(
    text: impl Into<Text<'a>>,
    title: impl std::fmt::Display,
    scroll: u16,
) -> Paragraph<'a> {
    Paragraph::new(text)
        .wrap(Wrap { trim: false })
        .block(section(title))
        .scroll((scroll, 0))
}

fn kind_name(language: Language, kind: ArtifactKind) -> &'static str {
    match kind {
        ArtifactKind::ApplicationBundle => tr!(language, "Application bundle", "应用包"),
        ArtifactKind::StandaloneCommand => tr!(language, "Executable command", "可执行命令"),
        ArtifactKind::HomebrewRecord => tr!(language, "Homebrew record", "Homebrew 记录"),
        ArtifactKind::ApplicationData => tr!(language, "Application data", "应用数据"),
        ArtifactKind::Preferences => tr!(language, "Preferences", "偏好设置"),
        ArtifactKind::Cache => tr!(language, "Cache", "缓存"),
        ArtifactKind::PackageReceipt => {
            tr!(language, "Registered .pkg receipt", "已登记的 .pkg 收据")
        }
        ArtifactKind::Configuration => tr!(language, "Configuration", "配置"),
        ArtifactKind::State => tr!(language, "State", "状态数据"),
        ArtifactKind::Logs => tr!(language, "Logs", "日志"),
        ArtifactKind::TemporaryData => tr!(language, "Temporary data", "临时数据"),
        ArtifactKind::SharedConfiguration => tr!(language, "Shared configuration", "共享配置"),
        ArtifactKind::ExtensionSource => tr!(language, "Extension source", "扩展源文件"),
    }
}

fn risk(language: Language, kind: ArtifactKind) -> &'static str {
    match kind {
        ArtifactKind::ApplicationBundle => tr!(
            language,
            "may contain an installed application",
            "可能包含已安装的应用"
        ),
        ArtifactKind::StandaloneCommand => {
            tr!(language, "not launched or inspected", "未启动或检查该命令")
        }
        ArtifactKind::HomebrewRecord => tr!(
            language,
            "installation evidence, not proof of a current main program",
            "安装记录无法证明主程序当前存在"
        ),
        ArtifactKind::ApplicationData => tr!(
            language,
            "may contain retained user data",
            "可能包含保留的用户数据"
        ),
        ArtifactKind::Preferences => tr!(
            language,
            "may contain retained settings",
            "可能包含保留的设置"
        ),
        ArtifactKind::Cache => tr!(
            language,
            "may contain cached data the application would need to recreate",
            "可能包含应用需要重新生成的缓存"
        ),
        ArtifactKind::PackageReceipt => tr!(language, "historical evidence only", "仅为历史记录"),
        ArtifactKind::Configuration => tr!(
            language,
            "may contain retained settings",
            "可能包含保留的设置"
        ),
        ArtifactKind::State => tr!(
            language,
            "may contain retained sessions or user data",
            "可能包含保留的会话或用户数据"
        ),
        ArtifactKind::Logs => tr!(
            language,
            "may contain retained activity records",
            "可能包含保留的活动记录"
        ),
        ArtifactKind::TemporaryData => tr!(
            language,
            "contents and ownership have not been verified",
            "尚未核实内容和归属"
        ),
        ArtifactKind::SharedConfiguration => tr!(
            language,
            "may contain settings for another tool",
            "可能包含其他工具的设置"
        ),
        ArtifactKind::ExtensionSource => tr!(
            language,
            "may contain code for another tool",
            "可能包含其他工具的代码"
        ),
    }
}

fn blocker_text(language: Language, reason: SelectionBlocker) -> &'static str {
    match reason {
        SelectionBlocker::SymbolicLink => tr!(
            language,
            "symbolic links cannot be selected",
            "无法勾选符号链接"
        ),
        SelectionBlocker::SharedReference => tr!(
            language,
            "a reference does not establish ownership of this file",
            "引用无法证明文件归属"
        ),
        SelectionBlocker::PackageReceipt => tr!(
            language,
            "a receipt does not establish current ownership or installation",
            "收据无法证明当前归属或安装状态"
        ),
        SelectionBlocker::AmbiguousIdentity => tr!(
            language,
            "the query matched multiple identities",
            "查询匹配多个应用身份"
        ),
        SelectionBlocker::OutsideScope => {
            tr!(language, "outside the cleanup scope", "超出清理范围")
        }
        SelectionBlocker::ProgramFound => tr!(language, "main program found", "已找到主程序"),
        SelectionBlocker::ContainerOwnership => tr!(
            language,
            "container ownership could not be verified",
            "无法核实容器归属"
        ),
        SelectionBlocker::ProgramIncomplete => tr!(
            language,
            "required main program checks incomplete",
            "必要的主程序检查未完成"
        ),
        SelectionBlocker::CleanupPath => tr!(
            language,
            "cleanup path could not be verified",
            "无法核实清理路径"
        ),
        SelectionBlocker::AppOwnership => tr!(
            language,
            "application ownership not established",
            "无法核实应用归属"
        ),
    }
}

fn evidence(language: Language, item: &Item, blocker: Option<&str>) -> Text<'static> {
    let mut lines = vec![
        Line::styled(display_path(&item.path), STRONG),
        Line::default(),
        Line::from(vec![
            Span::styled(tr!(language, "Type: ", "类型："), STRONG),
            Span::raw(kind_name(language, item.kind)),
        ]),
        Line::from(vec![
            Span::styled(tr!(language, "Risk: ", "风险："), STRONG),
            Span::raw(risk(language, item.kind)),
        ]),
        Line::default(),
    ];
    lines.push(if let Some(reason) = blocker {
        Line::from(vec![
            Span::styled(tr!(language, "View only: ", "仅供查看："), STRONG),
            Span::raw(tr!(language, "{}.", "{}。", reason)),
        ])
    } else {
        Line::styled(
            tr!(language, "Eligible for preview.", "可以勾选并预览。"),
            ACCENT,
        )
    });
    lines.push(Line::default());
    let mut text = String::new();
    if item.file_type.is_symlink() {
        text.push_str(tr!(
            language,
            "Symbolic link: target not inspected.\n",
            "符号链接：未检查目标。\n"
        ));
    }
    match &item.evidence {
        Evidence::ApplicationBundle(app) => {
            let field = match &app.matched_by {
                BundleMatch::DirectoryName => tr!(language, "bundle directory name", "应用包目录名"),
                BundleMatch::DisplayName => "CFBundleDisplayName",
                BundleMatch::Name => "CFBundleName",
                BundleMatch::Identifier => "CFBundleIdentifier",
                BundleMatch::HomebrewCask(_) => tr!(language, "Homebrew cask app path", "Homebrew cask 应用路径"),
            };
            text.push_str(&tr!(language, "Matched on {field}.", "匹配依据：{field}。", field = field));
            if let Some(metadata) = &app.metadata {
                for (key, value) in [
                    ("CFBundleDisplayName", &metadata.display_name),
                    ("CFBundleName", &metadata.name),
                    ("CFBundleIdentifier", &metadata.identifier),
                ] {
                    if let Some(value) = value {
                        text.push_str(&format!("\n{key}: {}", visible(value)));
                    }
                }
                text.push_str(&tr!(language, "
Metadata: {}", "
元数据：{}",
                    display_path(&app.metadata_path())
                ));
            }
            if let BundleMatch::HomebrewCask(record) = &app.matched_by {
                text.push_str(&tr!(language, "
Local Homebrew installation record:
{}
Homebrew installation path: view-only.", "
本地 Homebrew 安装记录：
{}
Homebrew 安装路径仅供查看。", display_path(record)));
            }
        }
        Evidence::PathCommand => text.push_str(tr!(language, "Executable name matches the query in PATH.", "PATH 中的可执行文件名称与查询匹配。")),
        Evidence::HomebrewRecord(kind) => text.push_str(&tr!(language, "Homebrew {} installation record.
Homebrew global location: view-only.", "Homebrew {} 安装记录。
Homebrew 全局位置仅供查看。",
            kind.name()
        )),
        Evidence::HomebrewProgram(record) => text.push_str(&tr!(language, "Local Homebrew installation record:
{}
Homebrew global location: view-only.", "本地 Homebrew 安装记录：
{}
Homebrew 全局位置仅供查看。",
            display_path(record),
        )),
        Evidence::UnrecordedHomebrewCommand => text.push_str(
            tr!(language, "Executable name matches the query. No local Homebrew installation record;\napplication ownership not established.\nHomebrew global location: view-only.", "可执行文件名称与查询匹配。缺少本地 Homebrew 安装记录。\n无法核实应用归属。\nHomebrew 全局位置仅供查看。"),
        ),
        Evidence::PackageReceipt {
            identifier,
            matched_package_filename,
        } => {
            text.push_str(&tr!(language, "Package ID: {}
", "包标识符：{}
", visible(identifier)));
            if let Some(filename) = matched_package_filename {
                text.push_str(&tr!(language, "Matched registered installer filename: {}
", "匹配已登记的安装包文件名：{}
",
                    visible(filename)
                ));
            }
        }
        Evidence::PackageReceiptPath {
            identifier,
            receipt,
            verified_bundle_id,
        } => {
            text.push_str(&tr!(language, "Recorded by the registered .pkg receipt for {}.
Receipt: {}
The recorded path currently exists.", "由 {} 的 .pkg 收据记录。
收据：{}
记录的路径当前存在。",
                visible(identifier),
                display_path(receipt),
            ));
            if let Some(bundle_id) = verified_bundle_id {
                text.push_str(&tr!(language, "
Verified current Bundle ID: {}", "
已核实当前 Bundle ID：{}",
                    visible(bundle_id)
                ));
            }
        }
        Evidence::FilenameMatch => {
            text.push_str(tr!(language, "Filename match only; application ownership not established.", "仅文件名匹配，无法核实应用归属。"))
        }
        Evidence::UnassignedContainer => text.push_str(
            tr!(language, "Directory matches the queried Bundle ID.\nLinking it to the selected identity requires matching app metadata.", "目录名与查询的 Bundle ID 匹配。\n需要匹配的应用元数据才能关联到所选应用。"),
        ),
        Evidence::BundleIdentifierFilename { identifier, source } => text.push_str(&tr!(language, "Filename matches the local CFBundleIdentifier: {}
Metadata: {}", "文件名与本机 CFBundleIdentifier 匹配：{}
元数据：{}",
            visible(identifier),
            display_path(source)
        )),
        Evidence::RegisteredBundleData {
            identifier,
            source,
            app_data_root,
            ..
        } => {
            text.push_str(&tr!(language, "Standard app-specific data path matches the registered Bundle ID: {}
Registration: {}", "应用专用数据路径与已登记的 Bundle ID 匹配：{}
登记信息：{}",
                visible(identifier),
                display_path(source)
            ));
            if app_data_root != &item.path {
                text.push_str(&tr!(language, "
Inside the app-specific path: {}", "
位于应用专用路径内：{}",
                    display_path(app_data_root)
                ));
            }
        }
        Evidence::AppContainer { snapshot } => {
            match snapshot {
                Ok(_) => text.push_str(tr!(language, "Container metadata matches the directory Bundle ID.", "容器元数据与目录的 Bundle ID 匹配。")),
                Err(error) => text.push_str(&tr!(language, "Container ownership could not be verified: {}", "无法核实容器归属：{}",
                    visible(&Diagnostic::display(language, error)),
                )),
            }
            let metadata_path = item.path.join(CONTAINER_METADATA);
            text.push_str(&tr!(language, "
Metadata: {}", "
元数据：{}", display_path(&metadata_path)));
        }
        Evidence::SharedReference { matched_term } => text.push_str(&tr!(language, "Shared reference: matched {} in file contents.", "共享引用：文件内容匹配 {}。",
            visible(matched_term)
        )),
    }
    lines.extend(text.lines().map(|line| Line::from(line.to_owned())));
    Text::from(lines)
}

fn display_path(path: &Path) -> String {
    visible(&path.to_string_lossy())
}

fn visible(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        if ch.is_control() || ch == '\\' {
            escaped.extend(ch.escape_default());
        } else {
            escaped.push(ch);
        }
    }
    escaped
}

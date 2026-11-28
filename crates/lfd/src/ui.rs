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
        Report,
    },
};

const ACCENT: Style = Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD);
const STRONG: Style = Style::new().add_modifier(Modifier::BOLD);
const FOCUS: Style = STRONG
    .add_modifier(Modifier::REVERSED)
    .remove_modifier(Modifier::DIM);
const MUTED: Style = Style::new().add_modifier(Modifier::DIM);
const WARNING: Style = STRONG.fg(Color::Yellow);
const DANGER: Style = STRONG.fg(Color::Red);

pub fn draw_search(frame: &mut Frame, input: &str, error: &str) {
    let body = screen(frame, "Search", "", &[("Enter", "Search"), ("Esc", "Quit")]);
    let [card] = Layout::horizontal([Constraint::Max(76)])
        .flex(Flex::Center)
        .areas(body);
    let [card] = Layout::vertical([Constraint::Max(11)])
        .flex(Flex::Center)
        .areas(card);
    let block = section("Find an application");
    let inner = block.inner(card);
    frame.render_widget(block, card);
    let [help, field, hint] = Layout::vertical([
        Constraint::Length(if inner.width < 42 { 3 } else { 2 }),
        Constraint::Length(3),
        Constraint::Min(0),
    ])
    .areas(inner);
    frame.render_widget(
        Paragraph::new(
            "Application name or Bundle ID, command name, Homebrew package, or .pkg package ID.",
        )
        .wrap(Wrap { trim: true }),
        help,
    );

    let field_block = section("Query").border_style(ACCENT);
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
    let message = if error.is_empty() {
        Line::from("Search checks local locations and leaves your files untouched.")
    } else {
        Line::styled(error, DANGER)
    };
    frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), hint);
}

pub fn draw_choices(
    frame: &mut Frame,
    query: &str,
    identities: &[Identity],
    selection: &mut ListState,
    scroll: u16,
) {
    let body = screen(
        frame,
        "Choose one application",
        query,
        &[
            ("↑/↓", "Browse"),
            ("PgUp/PgDn", "Details"),
            ("Enter", "Choose"),
            ("q / Esc", "Quit"),
        ],
    );
    let [hint, main] = Layout::vertical([
        Constraint::Length(if body.width < 64 { 2 } else { 1 }),
        Constraint::Min(0),
    ])
    .areas(body);
    frame.render_widget(
        Paragraph::new("Name-only artifacts are not assigned to a selected identity.")
            .wrap(Wrap { trim: true }),
        hint,
    );
    let [left, right] = browser(main, 55);
    let rows = identities.iter().map(|identity| {
        ListItem::new(Text::from(vec![
            Line::styled(identity_label(identity), STRONG),
            Line::from(display_path(identity.path())),
        ]))
    });
    frame.render_stateful_widget(
        list(rows, format!("Matches · {}", identities.len())),
        left,
        selection,
    );
    if let Some(identity) = selection.selected().and_then(|index| identities.get(index)) {
        let mut details = vec![
            Line::styled(identity_label(identity), STRONG),
            Line::from(display_path(identity.path())),
        ];
        if let Identity::Homebrew(package) = identity
            && let Some(app) = package.single_application()
        {
            details.extend([
                Line::default(),
                Line::styled(
                    format!(
                        "Bundle ID: {}",
                        visible(app.identifier().unwrap_or("unavailable"))
                    ),
                    STRONG,
                ),
                Line::from(display_path(&app.path)),
            ]);
        }
        frame.render_widget(panel(details, "Installation", scroll), right);
    }
}

fn identity_label(identity: &Identity) -> String {
    match identity {
        Identity::Application(app) => {
            format!(
                "Bundle ID: {}",
                visible(app.identifier().unwrap_or("unavailable"))
            )
        }
        Identity::PackageReceipt(receipt) => {
            format!("Package ID: {}", visible(&receipt.identifier))
        }
        Identity::Command(item) => format!(
            "Executable: {}",
            visible(&item.path.file_name().unwrap_or_default().to_string_lossy())
        ),
        Identity::Homebrew(package) => format!(
            "Homebrew {}: {}",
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
    query: &str,
    report: &Report,
    selection: &mut ListState,
    marked: &BTreeSet<usize>,
    empty_preview: bool,
    scroll: u16,
) {
    let mut keys = vec![("↑/↓", "Browse"), ("PgUp/PgDn", "Evidence")];
    if !report.issues.is_empty() {
        keys.push(("i", "Check issues"));
    }
    keys.push(("q / Esc", "Quit"));
    let body = screen(frame, "Results", query, &keys);
    let (title, status, tone) = match report.main_program {
        MainProgram::Found => (
            "Related items",
            "Main program found in the checked locations.",
            ACCENT,
        ),
        MainProgram::NotFound => (
            "Leftover candidates",
            "Main program not found in the checked locations.
This does not prove uninstallation.",
            WARNING,
        ),
        MainProgram::Incomplete => (
            "Possible matches",
            "Main program check incomplete.",
            WARNING,
        ),
    };
    let mut summary = vec![Line::from(vec![
        Span::styled(title, tone),
        Span::raw(format!(
            "  ·  {} {}",
            report.items.len(),
            if report.items.len() == 1 {
                "item"
            } else {
                "items"
            }
        )),
    ])];
    summary.extend(status.lines().map(Line::from));
    if !report.issues.is_empty() {
        summary.push(Line::styled(
            format!("Uncheckable locations: {}", report.issues.len()),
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
    let mut selection_line = vec![Span::styled(format!("Selected: {}", marked.len()), STRONG)];
    if empty_preview {
        selection_line.push(Span::raw(" · Nothing selected for preview."));
    } else {
        if focused.is_some_and(|item| item.selection_blocker(report).is_none()) {
            selection_line.extend([
                Span::raw(" · "),
                Span::styled("Space", ACCENT),
                Span::raw(" toggle"),
            ]);
        }
        if !marked.is_empty() {
            selection_line.extend([
                Span::raw(" · "),
                Span::styled("Enter", ACCENT),
                Span::raw(" preview"),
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
            Line::styled(format!("{indent}{}", kind_name(item.kind)), MUTED),
        ]))
    });
    if let Some(item) = focused {
        frame.render_stateful_widget(list(rows, "Matches"), left, selection);
        frame.render_widget(panel(evidence(item, report), "Evidence", scroll), right);
    } else {
        frame.render_widget(panel("No matching items.", "Matches", 0), main);
    }

    let mut controls = vec![Line::from(selection_line)];
    if selection_disabled {
        controls.push(Line::styled(
            "Selection disabled: required main program checks incomplete.",
            WARNING,
        ));
    }
    frame.render_widget(Paragraph::new(controls).wrap(Wrap { trim: true }), footer);
}

pub fn draw_preview(frame: &mut Frame, items: &[&Item], move_to_trash: bool, scroll: u16) {
    let body = screen(
        frame,
        "Cleanup preview",
        "",
        &[
            ("←/→", "Choose"),
            ("Enter", "Confirm"),
            ("Esc", "Return"),
            ("PgUp/PgDn", "Scroll"),
        ],
    );
    let [details, actions] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(2)]).areas(body);
    let mut lines = vec![
        Line::styled(
            "Only these paths will be moved if you confirm Move to Trash.",
            WARNING,
        ),
        Line::default(),
    ];
    for item in items {
        lines.push(Line::styled(display_path(&item.path), STRONG));
        if item.file_type.is_dir() {
            lines.push(Line::from("Includes all descendants."));
        }
        lines.push(Line::from(format!("Risk: {}.", item.kind.risk())));
        lines.push(Line::default());
    }
    frame.render_widget(
        panel(lines, format!("Paths to move · {}", items.len()), scroll),
        details,
    );
    let [cancel, trash] = if move_to_trash {
        [
            Span::raw("  Cancel  "),
            Span::styled("[ Move to Trash ]", DANGER.add_modifier(Modifier::REVERSED)),
        ]
    } else {
        [
            Span::styled("[ Cancel ]", FOCUS),
            Span::styled("  Move to Trash  ", DANGER),
        ]
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![cancel, Span::raw("   "), trash])).right_aligned(),
        actions,
    );
}

pub fn draw_outcomes(frame: &mut Frame, outcomes: &[Outcome], scroll: u16) {
    let body = screen(
        frame,
        "Cleanup results",
        "",
        &[("PgUp/PgDn", "Scroll"), ("q / Esc", "Quit")],
    );
    let mut lines = Vec::new();
    for outcome in outcomes {
        let status = match &outcome.result {
            MoveResult::Moved => Line::styled("Moved to Trash", ACCENT),
            MoveResult::Skipped(reason) => {
                Line::styled(format!("Skipped: {}", visible(reason)), WARNING)
            }
            MoveResult::Failed(reason) => {
                Line::styled(format!("Failed: {}", visible(reason)), DANGER)
            }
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
            format!("Paths reviewed · {}", outcomes.len()),
            scroll,
        ),
        body,
    );
}

pub fn draw_issues(
    frame: &mut Frame,
    query: &str,
    issues: &[CheckIssue],
    selection: &mut ListState,
    scroll: u16,
) {
    let body = screen(
        frame,
        "Uncheckable locations",
        query,
        &[
            ("↑/↓", "Browse"),
            ("PgUp/PgDn", "Details"),
            ("i", "Results"),
            ("q / Esc", "Quit"),
        ],
    );
    let [left, right] = browser(body, 29);
    let rows = issues
        .iter()
        .map(|issue| visible(&issue.path.file_name().unwrap_or_default().to_string_lossy()));
    frame.render_stateful_widget(
        list(rows, format!("Locations · {}", issues.len())),
        left,
        selection,
    );
    if let Some(issue) = selection.selected().and_then(|index| issues.get(index)) {
        let source = match issue.source {
            CheckSource::Applications => "Application directory",
            CheckSource::BundleMetadata => "Bundle metadata",
            CheckSource::PathCommand => "PATH command check",
            CheckSource::Homebrew => "Homebrew location or record",
            CheckSource::UserData => "User data location",
            CheckSource::PackageReceipts => "Registered .pkg receipts",
            CheckSource::PackageReceiptPaths => "Path recorded by a registered .pkg receipt",
            CheckSource::ReferenceContent => "Shared reference source",
        };
        let reason = if issue.error.raw_os_error() == Some(libc::ELOOP) {
            format!("symbolic link not followed: {}", issue.error)
        } else {
            issue.error.to_string()
        };
        let lines = vec![
            Line::styled(display_path(&issue.path), STRONG),
            Line::default(),
            Line::styled(source, STRONG),
            Line::from(visible(&reason)),
        ];
        frame.render_widget(panel(lines, "Could not check", scroll), right);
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

fn kind_name(kind: ArtifactKind) -> &'static str {
    match kind {
        ArtifactKind::ApplicationBundle => "Application bundle",
        ArtifactKind::StandaloneCommand => "Executable command",
        ArtifactKind::HomebrewRecord => "Homebrew record",
        ArtifactKind::ApplicationData => "Application data",
        ArtifactKind::Preferences => "Preferences",
        ArtifactKind::Cache => "Cache",
        ArtifactKind::PackageReceipt => "Registered .pkg receipt",
        ArtifactKind::Configuration => "Configuration",
        ArtifactKind::State => "State",
        ArtifactKind::Logs => "Logs",
        ArtifactKind::TemporaryData => "Temporary data",
        ArtifactKind::SharedConfiguration => "Shared configuration",
        ArtifactKind::ExtensionSource => "Extension source",
    }
}

fn evidence(item: &Item, report: &Report) -> Text<'static> {
    let mut lines = vec![
        Line::styled(display_path(&item.path), STRONG),
        Line::default(),
        Line::from(vec![
            Span::styled("Type: ", STRONG),
            Span::raw(kind_name(item.kind)),
        ]),
        Line::from(vec![
            Span::styled("Risk: ", STRONG),
            Span::raw(item.kind.risk()),
        ]),
        Line::default(),
    ];
    lines.push(if let Some(reason) = item.selection_blocker(report) {
        Line::from(vec![
            Span::styled("View only: ", STRONG),
            Span::raw(format!("{reason}.")),
        ])
    } else {
        Line::styled("Eligible for preview.", ACCENT)
    });
    lines.push(Line::default());
    let mut text = String::new();
    if item.file_type.is_symlink() {
        text.push_str("Symbolic link: target not inspected.\n");
    }
    match &item.evidence {
        Evidence::ApplicationBundle(app) => {
            let field = match &app.matched_by {
                BundleMatch::DirectoryName => "bundle directory name",
                BundleMatch::DisplayName => "CFBundleDisplayName",
                BundleMatch::Name => "CFBundleName",
                BundleMatch::Identifier => "CFBundleIdentifier",
                BundleMatch::HomebrewCask(_) => "Homebrew cask app path",
            };
            text.push_str(&format!("Matched on {field}."));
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
                text.push_str(&format!(
                    "\nMetadata: {}",
                    display_path(&app.metadata_path())
                ));
            }
            if let BundleMatch::HomebrewCask(record) = &app.matched_by {
                text.push_str(&format!("\nLocal Homebrew installation record:\n{}\nHomebrew installation path: view-only.", display_path(record)));
            }
        }
        Evidence::PathCommand => text.push_str("Executable name matches the query in PATH."),
        Evidence::HomebrewRecord(kind) => text.push_str(&format!(
            "Homebrew {} installation record.\nHomebrew global location: view-only.",
            kind.name()
        )),
        Evidence::HomebrewProgram(record) => text.push_str(&format!(
            "Local Homebrew installation record:\n{}\nHomebrew global location: view-only.",
            display_path(record),
        )),
        Evidence::UnrecordedHomebrewCommand => text.push_str(
            "Executable name matches the query. No local Homebrew installation record;\napplication ownership not established.\nHomebrew global location: view-only.",
        ),
        Evidence::PackageReceipt {
            identifier,
            matched_package_filename,
        } => {
            text.push_str(&format!("Package ID: {}\n", visible(identifier)));
            if let Some(filename) = matched_package_filename {
                text.push_str(&format!(
                    "Matched registered installer filename: {}\n",
                    visible(filename)
                ));
            }
        }
        Evidence::PackageReceiptPath {
            identifier,
            receipt,
            verified_bundle_id,
        } => {
            text.push_str(&format!(
                "Recorded by the registered .pkg receipt for {}.\nReceipt: {}\nThe recorded path currently exists.",
                visible(identifier),
                display_path(receipt),
            ));
            if let Some(bundle_id) = verified_bundle_id {
                text.push_str(&format!(
                    "\nVerified current Bundle ID: {}",
                    visible(bundle_id)
                ));
            }
        }
        Evidence::FilenameMatch => {
            text.push_str("Filename match only; application ownership not established.")
        }
        Evidence::UnassignedContainer => text.push_str(
            "Directory matches the queried Bundle ID.\nLinking it to the selected identity requires matching app metadata.",
        ),
        Evidence::BundleIdentifierFilename { identifier, source } => text.push_str(&format!(
            "Filename matches the local CFBundleIdentifier: {}\nMetadata: {}",
            visible(identifier),
            display_path(source)
        )),
        Evidence::RegisteredBundleData {
            identifier,
            source,
            app_data_root,
            ..
        } => {
            text.push_str(&format!(
                "Standard app-specific data path matches the registered Bundle ID: {}\nRegistration: {}",
                visible(identifier),
                display_path(source)
            ));
            if app_data_root != &item.path {
                text.push_str(&format!(
                    "\nInside the app-specific path: {}",
                    display_path(app_data_root)
                ));
            }
        }
        Evidence::AppContainer { snapshot } => {
            match snapshot {
                Ok(_) => text.push_str("Container metadata matches the directory Bundle ID."),
                Err(error) => text.push_str(&format!(
                    "Container ownership could not be verified: {}",
                    visible(&error.to_string()),
                )),
            }
            let metadata_path = item.path.join(CONTAINER_METADATA);
            text.push_str(&format!("\nMetadata: {}", display_path(&metadata_path)));
        }
        Evidence::SharedReference { matched_term } => text.push_str(&format!(
            "Shared reference: matched {} in file contents.",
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

use std::{collections::BTreeMap, fs};

use super::{
    ArtifactKind, CACHES, CheckIssue, CheckSource, Evidence, Item, LOGS, MainProgram, SAVED_STATE,
    SAVED_STATE_SUFFIX, check_container_program, entries, looks_like_bundle_id,
    match_application_name, matching_applications, open_entries, user_data_dirs,
};
use crate::locations::Locations;

const MAX_DATA_ENTRIES: usize = 2_000;
const MAX_IDENTIFIERS: usize = 50;

pub enum Mode {
    Fuzzy { query: String },
    Leftovers { limit_reached: bool },
}

pub struct Report {
    pub mode: Mode,
    pub matches: Vec<Match>,
    pub issues: Vec<CheckIssue>,
}

impl Report {
    pub fn query(&self) -> &str {
        match &self.mode {
            Mode::Fuzzy { query } => query,
            Mode::Leftovers { .. } => "",
        }
    }
}

pub struct Match {
    pub item: Item,
    pub scan_evidence: Option<ScanEvidence>,
}

pub struct ScanEvidence {
    pub identifier: String,
    pub main_program: MainProgram,
}

pub fn fuzzy(locations: &Locations, query: &str) -> Report {
    let mut issues = Vec::new();
    let term = query.to_lowercase();
    let contains = |name: &str| !looks_like_bundle_id(name) && name.to_lowercase().contains(&term);
    let apps = matching_applications(locations, false, &mut issues, |stem, metadata| {
        match_application_name(stem, metadata, contains)
    });
    let mut matches: Vec<_> = apps
        .into_iter()
        .map(|app| Match {
            item: app.into_item(),
            scan_evidence: None,
        })
        .collect();
    for dir in user_data_dirs(locations, &mut issues) {
        for entry in entries(&dir.path, CheckSource::UserData, &mut issues) {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let stem = dir
                .suffix
                .and_then(|suffix| name.strip_suffix(suffix))
                .unwrap_or(name);
            if contains(stem)
                && let Some(item) = data_item(entry, dir.kind, &mut issues)
            {
                matches.push(Match {
                    item,
                    scan_evidence: None,
                });
            }
        }
    }
    Report {
        mode: Mode::Fuzzy {
            query: query.to_owned(),
        },
        matches,
        issues,
    }
}

pub fn scan(locations: &Locations) -> Report {
    let mut issues = Vec::new();
    let mut seen = 0;
    let mut limit_reached = false;
    let mut candidates: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    'roots: for (relative, kind, suffix) in [
        (CACHES, ArtifactKind::Cache, None),
        (LOGS, ArtifactKind::Logs, None),
        (SAVED_STATE, ArtifactKind::State, Some(SAVED_STATE_SUFFIX)),
    ] {
        let path = locations.home.join(relative);
        let Some(entries) = open_entries(&path, CheckSource::UserData, &mut issues) else {
            continue;
        };
        for entry in entries {
            // One lookahead distinguishes an exhausted budget from an exhausted directory.
            if seen == MAX_DATA_ENTRIES {
                limit_reached = true;
                break 'roots;
            }
            seen += 1;
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    issues.push(CheckIssue {
                        source: CheckSource::UserData,
                        path: path.clone(),
                        error,
                    });
                    continue;
                }
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let id = match suffix {
                Some(suffix) => match name.strip_suffix(suffix) {
                    Some(stem) => stem,
                    None => continue,
                },
                None => name,
            };
            if looks_like_bundle_id(id)
                && let Some(item) = data_item(entry, kind, &mut issues)
            {
                candidates.entry(id.to_owned()).or_default().push(item);
            }
        }
    }
    limit_reached |= candidates.len() > MAX_IDENTIFIERS;
    let mut matches = Vec::new();
    for (identifier, items) in candidates.into_iter().take(MAX_IDENTIFIERS) {
        let main_program = check_container_program(locations, &identifier, &mut issues);
        if matches!(main_program, MainProgram::Found) {
            continue;
        }
        matches.extend(items.into_iter().map(|item| Match {
            item,
            scan_evidence: Some(ScanEvidence {
                identifier: identifier.clone(),
                main_program,
            }),
        }));
    }
    Report {
        mode: Mode::Leftovers { limit_reached },
        matches,
        issues,
    }
}

fn data_item(
    entry: fs::DirEntry,
    kind: ArtifactKind,
    issues: &mut Vec<CheckIssue>,
) -> Option<Item> {
    let path = entry.path();
    match entry.file_type() {
        Ok(file_type) => Some(Item {
            path,
            kind,
            evidence: Evidence::FilenameMatch,
            file_type,
            in_cleanup_scope: false,
        }),
        Err(error) => {
            issues.push(CheckIssue {
                source: CheckSource::UserData,
                path,
                error,
            });
            None
        }
    }
}

use std::{
    collections::BTreeMap,
    fs,
    time::{Duration, Instant},
};

use super::{
    ArtifactKind, CACHES, CheckIssue, CheckSource, Evidence, Item, LOGS, MainProgram, SAVED_STATE,
    SAVED_STATE_SUFFIX, entries, inspect_container_program, looks_like_bundle_id,
    match_application_name, matching_applications, open_entries, user_data_dirs,
};
use crate::locations::Locations;

const MAX_DATA_ENTRIES: usize = 2_000;
const MAX_IDENTIFIERS: usize = 50;
const SCAN_BUDGET: Duration = Duration::from_secs(3);

pub enum ScanLimit {
    Count,
    Time,
}

pub enum Mode {
    Fuzzy { query: String },
    Leftovers { limit: Option<ScanLimit> },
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
    pub matched_check_incomplete: bool,
    pub unassigned_check_incomplete: bool,
}

pub fn fuzzy(locations: &Locations, query: &str) -> Report {
    let mut issues = Vec::new();
    let term = query.to_lowercase();
    let contains = |name: &str| name.to_lowercase().contains(&term);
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
                // Filters likely ID keys, not ordinary dotted filenames or app names.
                let identifier_key = (stem != name || !item.file_type.is_file())
                    && stem.splitn(3, '.').count() == 3
                    && looks_like_bundle_id(stem);
                if !identifier_key {
                    matches.push(Match {
                        item,
                        scan_evidence: None,
                    });
                }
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
    let started = Instant::now();
    scan_until(locations, || started.elapsed() >= SCAN_BUDGET)
}

fn scan_until(locations: &Locations, mut budget_expired: impl FnMut() -> bool) -> Report {
    let mut issues = Vec::new();
    let mut seen = 0;
    let mut limit = None;
    let mut candidates: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    'roots: for (relative, kind, suffix) in [
        (CACHES, ArtifactKind::Cache, None),
        (LOGS, ArtifactKind::Logs, None),
        (SAVED_STATE, ArtifactKind::State, Some(SAVED_STATE_SUFFIX)),
    ] {
        if budget_expired() {
            limit = Some(ScanLimit::Time);
            break;
        }
        let path = locations.home.join(relative);
        let Some(entries) = open_entries(&path, CheckSource::UserData, &mut issues) else {
            continue;
        };
        for entry in entries {
            // One lookahead distinguishes an exhausted budget from an exhausted directory.
            if seen == MAX_DATA_ENTRIES {
                limit = Some(ScanLimit::Count);
                break 'roots;
            }
            if budget_expired() {
                limit = Some(ScanLimit::Time);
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
    if candidates.len() > MAX_IDENTIFIERS {
        limit.get_or_insert(ScanLimit::Count);
    }
    let mut matches = Vec::new();
    for (identifier, items) in candidates.into_iter().take(MAX_IDENTIFIERS) {
        if budget_expired() {
            limit = Some(ScanLimit::Time);
            break;
        }
        let check = inspect_container_program(locations, &identifier, &mut issues);
        if matches!(check.main_program, MainProgram::Found) {
            continue;
        }
        matches.extend(items.into_iter().map(|item| Match {
            item,
            scan_evidence: Some(ScanEvidence {
                identifier: identifier.clone(),
                main_program: check.main_program,
                matched_check_incomplete: check.matched_check_incomplete,
                unassigned_check_incomplete: check.unassigned_check_incomplete,
            }),
        }));
    }
    Report {
        mode: Mode::Leftovers { limit },
        matches,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_budget_omits_identifiers_not_yet_checked() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::path::PathBuf::from(format!(
            "/private/tmp/lfd-scan-budget-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let fixture = Fixture(root);
        let locations = Locations {
            home: fixture.0.join("home"),
            system_root: fixture.0.clone(),
        };
        fs::create_dir_all(locations.home.join(CACHES).join("org.lfd.budget")).unwrap();

        // Allow data enumeration but run out of time before the first program check.
        let mut expired = [false, false, false, false, true].into_iter();
        let report = scan_until(&locations, || expired.next().unwrap());
        assert!(matches!(
            report.mode,
            Mode::Leftovers {
                limit: Some(ScanLimit::Time)
            }
        ));
        assert!(report.matches.is_empty());
        assert!(report.issues.is_empty());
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

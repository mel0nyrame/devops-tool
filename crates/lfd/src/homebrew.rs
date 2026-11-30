use crate::i18n::diagnostic;

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSJSONReadingOptions, NSJSONSerialization, NSString,
};

use crate::{
    bundle::has_app_extension,
    discovery::{
        Application, ArtifactKind, BundleMatch, CheckIssue, CheckSource, Evidence, Item,
        bundle_metadata, checked_metadata, entries, is_executable, looks_like_bundle_id,
    },
    locations::{Locations, read_metadata_file},
};

const SOURCE: CheckSource = CheckSource::Homebrew;
const INSTALL_RECEIPT: &str = "INSTALL_RECEIPT.json";

#[derive(Clone, Copy)]
pub enum HomebrewKind {
    Formula,
    Cask,
}

impl HomebrewKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Formula => "formula",
            Self::Cask => "cask",
        }
    }
}

pub struct HomebrewPackage {
    pub kind: HomebrewKind,
    pub path: PathBuf,
    pub items: Vec<Item>,
    pub program_found: bool,
    pub check_incomplete: bool,
    pub checks_path: bool,
}

impl HomebrewPackage {
    pub fn single_application(&self) -> Option<&Application> {
        let mut apps = self.items.iter().filter_map(|item| match &item.evidence {
            Evidence::ApplicationBundle(app) => Some(app),
            _ => None,
        });
        let app = apps.next()?;
        apps.next().is_none().then_some(app)
    }
}

#[derive(Default)]
struct PackageScan {
    programs: Vec<Item>,
    records: Vec<Item>,
    unrecorded_commands: Vec<Item>,
    checks_path: bool,
}

#[derive(Default)]
pub struct HomebrewMatches {
    pub packages: Vec<HomebrewPackage>,
    pub unrecorded_commands: Vec<Item>,
    pub matched_issue_count: usize,
}

pub fn find_packages(
    locations: &Locations,
    query: &str,
    require_records: bool,
    issues: &mut Vec<CheckIssue>,
) -> HomebrewMatches {
    let mut matches = HomebrewMatches::default();
    let bundle_id = looks_like_bundle_id(query).then_some(query);
    for prefix in locations.homebrew_prefixes() {
        for (room, kind) in [
            ("Cellar", HomebrewKind::Formula),
            ("Caskroom", HomebrewKind::Cask),
        ] {
            for entry in entries(&prefix.join(room), SOURCE, issues) {
                let before = issues.len();
                let receipt_bundle_id = if entry.file_name() == query {
                    None
                } else if matches!(kind, HomebrewKind::Cask) && bundle_id.is_some() {
                    bundle_id
                } else {
                    continue;
                };
                let Some(path) = directory(entry, issues) else {
                    continue;
                };
                let mut scan = match kind {
                    HomebrewKind::Formula => find_formula(&path, query, require_records, issues),
                    HomebrewKind::Cask => find_cask(locations, &path, receipt_bundle_id, issues),
                };
                matches
                    .unrecorded_commands
                    .append(&mut scan.unrecorded_commands);
                if !scan.records.is_empty() {
                    matches.matched_issue_count += issues.len() - before;
                    let program_found = !scan.programs.is_empty();
                    scan.programs.append(&mut scan.records);
                    matches.packages.push(HomebrewPackage {
                        kind,
                        path,
                        items: scan.programs,
                        program_found,
                        check_incomplete: issues.len() != before,
                        checks_path: scan.checks_path,
                    });
                }
            }
        }
    }
    matches
}

fn find_formula(
    path: &Path,
    query: &str,
    require_records: bool,
    issues: &mut Vec<CheckIssue>,
) -> PackageScan {
    let mut scan = PackageScan {
        checks_path: true,
        ..Default::default()
    };
    for entry in entries(path, SOURCE, issues) {
        let Some(version) = directory(entry, issues) else {
            continue;
        };
        let receipt = version.join(INSTALL_RECEIPT);
        let record_type = installation_record(&receipt, None, require_records, issues)
            .map(|(_, _, file_type)| file_type);
        for subdirectory in ["bin", "sbin"] {
            for entry in entries(&version.join(subdirectory), SOURCE, issues) {
                if record_type.is_some() {
                    if let Some(item) = command_item(entry.path(), Some(&receipt), issues) {
                        scan.programs.push(item);
                    }
                } else if entry.file_name() == query
                    && let Some(item) = command_item(entry.path(), None, issues)
                {
                    scan.unrecorded_commands.push(item);
                }
            }
        }
        if let Some(file_type) = record_type {
            scan.records
                .push(record_item(receipt, HomebrewKind::Formula, file_type));
        }
    }
    scan
}

fn find_cask(
    locations: &Locations,
    cask: &Path,
    receipt_bundle_id: Option<&str>,
    issues: &mut Vec<CheckIssue>,
) -> PackageScan {
    let mut scan = PackageScan::default();
    let receipt = cask.join(".metadata").join(INSTALL_RECEIPT);
    // A cask identified by name needs its record to locate the program.
    let Some((record, source, file_type)) =
        installation_record(&receipt, receipt_bundle_id, true, issues)
    else {
        return scan;
    };
    let directories = locations.application_dirs();
    match cask_artifacts(&record, &source) {
        Ok((version, artifacts)) => {
            let stage = cask.join(version);
            for artifact in artifacts {
                match artifact {
                    CaskArtifact::App { source, target } => {
                        let target = target.unwrap_or_else(|| {
                            PathBuf::from(source.file_name().unwrap_or_default())
                        });
                        let installed = match installed_app_path(&target, &directories) {
                            Some(path) => check_cask_app(path, &receipt, &mut scan, issues),
                            None => {
                                record_issue(
                                    &receipt,
                                    diagnostic!(
                                        "Cask app target is outside the checked application directories",
                                        "Cask 应用目标超出已检查的应用目录"
                                    ),
                                    issues,
                                );
                                false
                            }
                        };
                        if !installed {
                            check_cask_app(stage.join(source), &receipt, &mut scan, issues);
                        }
                    }
                    CaskArtifact::Binary(source) => {
                        scan.checks_path = true;
                        let relative = if source.is_absolute() {
                            source.strip_prefix(&stage).ok()
                        } else {
                            Some(source.as_path())
                        };
                        if let Some(relative) = relative.filter(|path| is_relative_path(path)) {
                            let path = stage.join(relative);
                            if !scan.programs.iter().any(|item| item.path == path)
                                && let Some(item) = command_item(path, Some(&receipt), issues)
                            {
                                scan.programs.push(item);
                            }
                        } else {
                            record_issue(
                                &receipt,
                                diagnostic!(
                                    "Cask binary source is outside the checked Caskroom version",
                                    "Cask 可执行文件的来源超出已检查的 Caskroom 版本目录"
                                ),
                                issues,
                            );
                        }
                    }
                }
            }
        }
        Err(error) => issues.push(CheckIssue {
            source: SOURCE,
            path: receipt.clone(),
            error,
        }),
    }
    scan.records
        .push(record_item(receipt, HomebrewKind::Cask, file_type));
    scan
}

fn installed_app_path(target: &Path, directories: &[PathBuf; 5]) -> Option<PathBuf> {
    if !has_app_extension(target) {
        return None;
    }
    if is_name(target) {
        Some(directories[0].join(target))
    } else {
        target
            .parent()
            .filter(|parent| directories.iter().any(|directory| directory == parent))?;
        Some(target.to_path_buf())
    }
}

fn check_cask_app(
    path: PathBuf,
    receipt: &Path,
    scan: &mut PackageScan,
    issues: &mut Vec<CheckIssue>,
) -> bool {
    if scan.programs.iter().any(|item| item.path == path) {
        return true;
    }
    let Some(file_type) = checked_metadata(&path, SOURCE, issues)
        .map(|metadata| metadata.file_type())
        .filter(|file_type| file_type.is_dir())
    else {
        return false;
    };
    let metadata = bundle_metadata(&path, issues);
    scan.programs.push(
        Application {
            path,
            metadata,
            matched_by: BundleMatch::HomebrewCask(receipt.to_path_buf()),
            file_type,
        }
        .into_item(),
    );
    true
}

enum CaskArtifact {
    App {
        source: PathBuf,
        target: Option<PathBuf>,
    },
    Binary(PathBuf),
}

fn cask_artifacts(
    record: &NSDictionary,
    source: &NSDictionary,
) -> io::Result<(PathBuf, Vec<CaskArtifact>)> {
    autoreleasepool(|_| {
        let version = field(source, "version")
            .and_then(string_path)
            .filter(|path| is_name(path))
            .ok_or_else(|| {
                diagnostic!(
                    "Missing or invalid Homebrew cask version",
                    "缺少有效的 Homebrew cask 版本"
                )
            })?;
        let artifacts = field(record, "uninstall_artifacts")
            .and_then(|value| value.downcast::<NSArray>().ok())
            .ok_or_else(|| {
                diagnostic!(
                    "Missing Homebrew cask artifacts",
                    "缺少 Homebrew cask 项目记录"
                )
            })?;
        let mut programs = Vec::new();
        for artifact in artifacts.to_vec() {
            let artifact = artifact.downcast::<NSDictionary>().map_err(|_| {
                diagnostic!(
                    "Invalid Homebrew cask artifact",
                    "Homebrew cask 项目记录无效"
                )
            })?;
            if let Some(app) = field(&artifact, "app") {
                let app = app.downcast::<NSArray>().map_err(|_| {
                    diagnostic!(
                        "Invalid Homebrew cask app artifact",
                        "Homebrew cask 应用记录无效"
                    )
                })?;
                let source = app
                    .firstObject()
                    .and_then(string_path)
                    .filter(|path| is_relative_path(path) && has_app_extension(path))
                    .ok_or_else(|| {
                        diagnostic!(
                            "Invalid Homebrew cask app path",
                            "Homebrew cask 应用路径无效"
                        )
                    })?;
                let target = if app.len() > 1 {
                    let options =
                        app.objectAtIndex(1)
                            .downcast::<NSDictionary>()
                            .map_err(|_| {
                                diagnostic!(
                                    "Invalid Homebrew cask app options",
                                    "Homebrew cask 应用选项无效"
                                )
                            })?;
                    field(&options, "target")
                        .map(|target| {
                            string_path(target).ok_or_else(|| {
                                diagnostic!(
                                    "Invalid Homebrew cask app target",
                                    "Homebrew cask 应用目标无效"
                                )
                            })
                        })
                        .transpose()?
                } else {
                    None
                };
                programs.push(CaskArtifact::App { source, target });
            }
            if let Some(binary) = field(&artifact, "binary") {
                let source = binary
                    .downcast::<NSArray>()
                    .ok()
                    .and_then(|array| array.firstObject())
                    .and_then(string_path)
                    .ok_or_else(|| {
                        diagnostic!(
                            "Invalid Homebrew cask binary path",
                            "Homebrew cask 可执行文件路径无效"
                        )
                    })?;
                programs.push(CaskArtifact::Binary(source));
            }
        }
        if programs.is_empty() {
            return Err(diagnostic!(
                "No supported app or binary in the Homebrew cask record",
                "Homebrew cask 记录中没有受支持的应用或可执行文件"
            ));
        }
        Ok((version, programs))
    })
}

fn cask_record_matches_bundle_id(record: &NSDictionary, bundle_id: &str) -> io::Result<bool> {
    let matches_id = |value: Retained<AnyObject>| {
        value
            .downcast::<NSString>()
            .map(|value| value.to_string() == bundle_id)
            .map_err(|_| {
                diagnostic!(
                    "Invalid Homebrew cask quit identifier",
                    "Homebrew cask 的 quit 标识符无效"
                )
            })
    };
    autoreleasepool(|_| {
        let artifacts = field(record, "uninstall_artifacts")
            .and_then(|value| value.downcast::<NSArray>().ok())
            .ok_or_else(|| {
                diagnostic!(
                    "Missing or invalid Homebrew cask artifacts",
                    "缺少有效的 Homebrew cask 项目记录"
                )
            })?;
        let mut matched = false;
        for artifact in artifacts.to_vec() {
            let artifact = artifact.downcast::<NSDictionary>().map_err(|_| {
                diagnostic!(
                    "Invalid Homebrew cask artifact",
                    "Homebrew cask 项目记录无效"
                )
            })?;
            let Some(actions) = field(&artifact, "uninstall") else {
                continue;
            };
            let actions = actions.downcast::<NSArray>().map_err(|_| {
                diagnostic!(
                    "Invalid Homebrew cask uninstall actions",
                    "Homebrew cask 卸载操作列表无效"
                )
            })?;
            for action in actions.to_vec() {
                let action = action.downcast::<NSDictionary>().map_err(|_| {
                    diagnostic!(
                        "Invalid Homebrew cask uninstall action",
                        "Homebrew cask 卸载操作无效"
                    )
                })?;
                let Some(quit) = field(&action, "quit") else {
                    continue;
                };
                match quit.downcast::<NSArray>() {
                    Ok(identifiers) => {
                        for identifier in identifiers.to_vec() {
                            matched |= matches_id(identifier)?;
                        }
                    }
                    Err(identifier) => matched |= matches_id(identifier)?,
                }
            }
        }
        Ok(matched)
    })
}

fn field(object: &NSDictionary, key: &str) -> Option<Retained<AnyObject>> {
    object.objectForKey(&NSString::from_str(key))
}

fn string_path(value: Retained<AnyObject>) -> Option<PathBuf> {
    value
        .downcast::<NSString>()
        .ok()
        .map(|value| PathBuf::from(value.to_string()))
}

fn is_name(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == path.as_os_str())
}

fn is_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn directory(entry: fs::DirEntry, issues: &mut Vec<CheckIssue>) -> Option<PathBuf> {
    let path = entry.path();
    checked_metadata(&path, SOURCE, issues)?
        .is_dir()
        .then_some(path)
}

fn installation_record(
    path: &Path,
    receipt_bundle_id: Option<&str>,
    missing_is_issue: bool,
    issues: &mut Vec<CheckIssue>,
) -> Option<(Retained<NSDictionary>, Retained<NSDictionary>, fs::FileType)> {
    let (record, file_type) = match read_installation_record(path) {
        Ok(record) => record,
        // A missing receipt is only an issue after identifying the installation.
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && (!missing_is_issue || receipt_bundle_id.is_some()) =>
        {
            return None;
        }
        Err(error) => {
            issues.push(CheckIssue {
                source: SOURCE,
                path: path.to_path_buf(),
                error,
            });
            return None;
        }
    };
    if let Some(id) = receipt_bundle_id {
        match cask_record_matches_bundle_id(&record, id) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(reason) => {
                record_issue(path, reason, issues);
                return None;
            }
        }
    }
    let Some(source) =
        field(&record, "source").and_then(|value| value.downcast::<NSDictionary>().ok())
    else {
        record_issue(
            path,
            diagnostic!(
                "Missing Homebrew installation record source",
                "Homebrew 安装记录缺少 source 字段"
            ),
            issues,
        );
        return None;
    };
    Some((record, source, file_type))
}

fn read_installation_record(path: &Path) -> io::Result<(Retained<NSDictionary>, fs::FileType)> {
    let (bytes, file_type) =
        read_metadata_file(path, ("Homebrew installation record", "Homebrew 安装记录"))?;
    autoreleasepool(|_| {
        let value = NSJSONSerialization::JSONObjectWithData_options_error(
            &NSData::with_bytes(&bytes),
            NSJSONReadingOptions::empty(),
        )
        .map_err(|error| io::Error::other(error.localizedDescription().to_string()))?;
        let record = value.downcast::<NSDictionary>().map_err(|_| {
            diagnostic!(
                "Expected a Homebrew installation record dictionary",
                "Homebrew 安装记录应为字典"
            )
        })?;
        Ok((record, file_type))
    })
}

fn record_issue(path: &Path, error: io::Error, issues: &mut Vec<CheckIssue>) {
    issues.push(CheckIssue {
        source: SOURCE,
        path: path.to_path_buf(),
        error,
    });
}

fn command_item(
    path: PathBuf,
    receipt: Option<&Path>,
    issues: &mut Vec<CheckIssue>,
) -> Option<Item> {
    let metadata = checked_metadata(&path, SOURCE, issues)?;
    is_executable(&metadata).then(|| Item {
        path,
        kind: ArtifactKind::StandaloneCommand,
        evidence: receipt.map_or(Evidence::UnrecordedHomebrewCommand, |record| {
            Evidence::HomebrewProgram(record.to_path_buf())
        }),
        file_type: metadata.file_type(),
        in_cleanup_scope: false,
    })
}

fn record_item(path: PathBuf, kind: HomebrewKind, file_type: fs::FileType) -> Item {
    Item {
        path,
        kind: ArtifactKind::HomebrewRecord,
        evidence: Evidence::HomebrewRecord(kind),
        file_type,
        in_cleanup_scope: false,
    }
}

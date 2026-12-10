//! Workspace-relative, ordered rules for automatic file-content resolution.
use crate::{binary_conflicts::ResolutionSide, workflows as w};
use glob::{MatchOptions, Pattern};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tauri::Manager;

const FILE_NAME: &str = ".forksvn-conflicts";
const MAX_BYTES: u64 = 64 * 1024;
const TEMPLATE: &str = "# ForkSVN: one action and glob per line. Last match wins.\n\
# Actions: local, incoming, manual. Use / between path segments.\n\
# local **/Binaries/**\n\
# incoming Generated/**\n\
# manual **/Binaries/KeepForReview/**\n";

#[derive(Debug)]
pub(crate) struct Rule {
    pattern: Pattern,
    side: Option<ResolutionSide>,
}

fn parse(content: &str) -> w::Result<Vec<Rule>> {
    content
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let line = line.trim();
            (!line.is_empty() && !line.starts_with('#')).then_some((index + 1, line))
        })
        .map(|(number, line)| {
            let error = |reason: &str| format!("{FILE_NAME}:{number}: {reason}");
            let (action, pattern) = line
                .split_once(char::is_whitespace)
                .ok_or_else(|| error("Expected an action and a path pattern"))?;
            let side = match action {
                "local" => Some(ResolutionSide::Local),
                "incoming" => Some(ResolutionSide::Incoming),
                "manual" => None,
                _ => return Err(error("Expected local, incoming, or manual")),
            };
            let pattern = pattern.trim();
            let anchored = pattern.starts_with('/');
            let pattern = pattern.strip_prefix('/').unwrap_or(pattern);
            let directory = pattern.ends_with('/');
            let pattern = pattern.strip_suffix('/').unwrap_or(pattern);
            if pattern.contains(['\\', ':'])
                || pattern
                    .split('/')
                    .any(|part| matches!(part, "" | "." | ".."))
            {
                return Err(error("Use a workspace-relative pattern with / separators"));
            }
            let mut glob = String::new();
            if !anchored && !pattern.contains('/') && pattern != "**" {
                glob.push_str("**/");
            }
            glob.push_str(pattern);
            if directory && pattern != "**" {
                glob.push_str("/**");
            }
            let pattern = Pattern::new(&glob).map_err(|err| error(&err.to_string()))?;
            Ok(Rule { pattern, side })
        })
        .collect()
}

fn relative_rule_path(workspace: &Path) -> String {
    let key = workspace.to_string_lossy().replace('\\', "/");
    let key = if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    };
    format!("ConflictRules/{}/{FILE_NAME}", w::digest(key.as_bytes()))
}

fn read_rule_file(path: &Path) -> w::Result<Option<String>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("{FILE_NAME}: {err}")),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("{FILE_NAME}: {err}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("{FILE_NAME}: Rule file exceeds 64 KiB"));
    }
    let content = String::from_utf8(bytes).map_err(|err| format!("{FILE_NAME}: {err}"))?;
    Ok(Some(content))
}

pub(crate) fn load(profile: &Path, workspace: &Path) -> w::Result<Vec<Rule>> {
    let location = w::safe_child(profile, &relative_rule_path(workspace))?;
    match read_rule_file(&location)? {
        Some(content) => parse(&content),
        None => Ok(Vec::new()),
    }
}

pub(crate) fn side(rules: &[Rule], relative: &str) -> Option<ResolutionSide> {
    if relative.eq_ignore_ascii_case(FILE_NAME) {
        return None;
    }
    let options = MatchOptions {
        case_sensitive: !cfg!(windows),
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    rules
        .iter()
        .rev()
        .find(|rule| rule.pattern.matches_with(relative, options))
        .and_then(|rule| rule.side)
}

#[tauri::command]
pub(crate) fn match_conflict_rules(
    app: tauri::AppHandle,
    path: String,
    files: Vec<String>,
) -> w::Result<Vec<String>> {
    let workspace = fs::canonicalize(path).map_err(|err| err.to_string())?;
    let profile = app.state::<crate::app_storage::Storage>().profile_dir();
    let rules = load(&profile, &workspace)?;
    Ok(files
        .into_iter()
        .filter(|file| side(&rules, file).is_some())
        .collect())
}

// Copy an earlier repository file only when the user explicitly creates the
// personal rule file. Automation reads the profile location exclusively.
pub(crate) fn prepare_file(profile: &Path, workspace: &Path) -> w::Result<PathBuf> {
    let target = w::safe_child(profile, &relative_rule_path(workspace))?;
    if target.is_file() {
        return Ok(target);
    }
    let former = w::safe_child(workspace, FILE_NAME)?;
    let initial = read_rule_file(&former)?.unwrap_or_else(|| TEMPLATE.into());
    fs::create_dir_all(target.parent().ok_or("Missing rule directory")?)
        .map_err(|err| err.to_string())?;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
    {
        Ok(mut file) => file
            .write_all(initial.as_bytes())
            .map_err(|err| err.to_string())?,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists && target.is_file() => {}
        Err(err) => return Err(format!("{FILE_NAME}: {err}")),
    }
    Ok(target)
}

#[derive(serde::Serialize)]
pub(crate) struct RuleFileLocation {
    directory: String,
    file: &'static str,
}

#[tauri::command]
pub(crate) async fn create_conflict_rules(
    app: tauri::AppHandle,
    path: String,
) -> w::Result<RuleFileLocation> {
    let _writer = w::acquire(&path).await?;
    let workspace = fs::canonicalize(path).map_err(|err| err.to_string())?;
    let profile = app.state::<crate::app_storage::Storage>().profile_dir();
    let target = prepare_file(&profile, &workspace)?;
    let directory = target.parent().ok_or("Missing rule directory")?;
    Ok(RuleFileLocation {
        directory: crate::strip_verbatim_prefix(&directory.to_string_lossy()),
        file: FILE_NAME,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_matching_rule_wins_and_unlisted_files_stay_manual() {
        let rules = parse(
            "\u{feff}# comment\r\nlocal **/Binaries/**\r\nincoming Generated/*.bin\n\
                           manual **/Binaries/Review/**\nlocal Build Output/*.bin\n",
        )
        .unwrap();
        for file in [
            "Binaries/test.dll",
            "Plugins/P/Binaries/Win64/test.dll",
            "Build Output/a.bin",
        ] {
            assert!(
                matches!(side(&rules, file), Some(ResolutionSide::Local)),
                "{file}"
            );
        }
        assert!(matches!(
            side(&rules, "Generated/a.bin"),
            Some(ResolutionSide::Incoming)
        ));
        for file in [
            "Other/BinariesX/a.dll",
            "Binaries/Review/a.dll",
            "Generated/deep/a.bin",
            FILE_NAME,
        ] {
            assert!(side(&rules, file).is_none(), "{file}");
        }
        assert!(parse("local Binaries/**\nwrong **")
            .unwrap_err()
            .contains(":2:"));
        assert!(parse("local ../**").is_err());
        assert!(parse("incoming C:/**").is_err());
    }
}

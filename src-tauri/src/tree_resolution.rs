use crate::{svn, workflows as w};
use quick_xml::{events::Event, Reader};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Consume only explicit deletion notifications from this update. SVN may
/// retain unversioned build output in the deleted directory.
pub(crate) fn update_residue(workspace: &Path, output: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in output.lines() {
        let Some(path) = line.strip_prefix("D    ") else {
            continue;
        };
        let path = path.replace('\\', "/");
        if let Ok(full) = w::safe_child(workspace, &path) {
            if full.exists() {
                found.push(path);
            }
        }
    }
    found.sort();
    found.dedup();
    let mut outer: Vec<String> = Vec::new();
    for path in found {
        if !outer
            .iter()
            .any(|parent| path.starts_with(&format!("{parent}/")))
        {
            outer.push(path);
        }
        if outer.len() == 50 {
            break;
        }
    }
    outer
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    path: String,
    kind: &'static str,
    bytes: u64,
    hash: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    mode: &'static str,
    revision: u64,
    url: String,
    kind: String,
    moved_to: Option<String>,
    nodes: Vec<Node>,
    incoming_nodes: Vec<crate::conflict_review::Child>,
    keepable: Vec<String>,
    fingerprint: String,
}

#[derive(Clone)]
struct Inspection {
    identity: w::Identity,
    workspace_url: String,
    relative: String,
    full: PathBuf,
    orphan: bool,
    local_xml: String,
    conflict_xml: Option<String>,
    properties: Option<String>,
    preview: Preview,
}

fn filesystem_nodes(root: &Path, relative: &str) -> w::Result<Vec<Node>> {
    let mut nodes = Vec::new();
    let mut pending = vec![relative.to_owned()];
    while let Some(path) = pending.pop() {
        let full = w::safe_child(root, &path)?;
        let metadata = match fs::symlink_metadata(&full) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && path == relative => continue,
            Err(e) => return Err(e.to_string()),
        };
        if nodes.len() == 10_000 {
            return Err("Too many affected entries for a single resolution preview".into());
        }
        let (kind, bytes, hash) = if metadata.is_dir() {
            for item in fs::read_dir(&full).map_err(|e| e.to_string())? {
                let name = item.map_err(|e| e.to_string())?.file_name();
                let name = name.to_str().ok_or("Unsupported local file name")?;
                pending.push(format!("{path}/{name}"));
            }
            ("dir", 0, None)
        } else if metadata.is_file() {
            (
                "file",
                metadata.len(),
                Some(crate::asset_stash::hash_file(&full)?),
            )
        } else {
            return Err(format!("Unsupported filesystem node: {path}"));
        };
        nodes.push(Node {
            path,
            kind,
            bytes,
            hash,
        });
    }
    nodes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(nodes)
}

async fn scan(root: String, relative: String) -> w::Result<Vec<Node>> {
    tokio::task::spawn_blocking(move || filesystem_nodes(Path::new(&root), &relative))
        .await
        .map_err(|e| e.to_string())?
}

fn child_url(base: &str, relative: &str) -> w::Result<String> {
    let mut url = w::valid_url(base)?;
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| "Invalid repository URL")?;
    segments.pop_if_empty();
    for component in relative.split('/') {
        segments.push(component);
    }
    drop(segments);
    Ok(url.into())
}

async fn status(root: &str, relative: &str) -> w::Result<String> {
    w::run(
        root,
        &[
            "status",
            "--xml",
            "--verbose",
            "--no-ignore",
            "--ignore-externals",
            "--depth",
            "infinity",
            "--",
            &w::target(relative),
        ],
    )
    .await
}

#[derive(Default)]
struct ChangedPath {
    path: String,
    action: String,
    copied_from: String,
}

/// An empty listing can also be caused by authz filtering. Require a visible
/// deletion in history before treating a missing URL as a deletion.
fn deletion(xml: &str, relative_url: &str) -> w::Result<Option<Option<String>>> {
    let mut reader = Reader::from_str(xml);
    let mut paths = Vec::new();
    let mut entry: Option<ChangedPath> = None;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(tag) if tag.name().as_ref() == b"path" => {
                entry = Some(ChangedPath {
                    action: crate::conflict_review::attr(&tag, "action")?,
                    copied_from: crate::conflict_review::attr(&tag, "copyfrom-path")?,
                    ..Default::default()
                });
            }
            Event::Text(text) if entry.is_some() => {
                if let Some(entry) = &mut entry {
                    entry
                        .path
                        .push_str(&text.unescape().map_err(|e| e.to_string())?);
                }
            }
            Event::End(tag) if tag.name().as_ref() == b"path" => {
                paths.extend(entry.take());
            }
            Event::End(tag) if tag.name().as_ref() == b"logentry" => {
                if let Some(removed) = paths
                    .iter()
                    .find(|p| p.path == relative_url && p.action == "D")
                {
                    let moved = paths
                        .iter()
                        .find(|p| {
                            p.copied_from == removed.path && ["A", "R"].contains(&p.action.as_str())
                        })
                        .map(|p| p.path.clone());
                    return Ok(Some(moved));
                }
                // Do not use older deletions if this path has since reappeared.
                if paths
                    .iter()
                    .any(|p| p.path == relative_url && ["A", "R"].contains(&p.action.as_str()))
                {
                    return Ok(None);
                }
                paths.clear();
            }
            Event::Eof => return Ok(None),
            _ => {}
        }
    }
}

async fn inspect(workspace: &str, file: &str) -> w::Result<Inspection> {
    if file
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("Select an exact file or directory below the workspace".into());
    }
    let detail = w::repository_conflict_detail(workspace.into(), file.into()).await?;
    let info = detail.identity;
    let root = Path::new(&info.root);
    let scoped = fs::canonicalize(workspace).map_err(|e| e.to_string())?;
    let full = w::safe_child(&scoped, file)?;
    let relative = full
        .strip_prefix(fs::canonicalize(root).map_err(|e| e.to_string())?)
        .map_err(|_| "Target outside working copy")?
        .to_str()
        .ok_or("Unsupported local file name")?
        .replace('\\', "/");
    let workspace_info = svn::info(workspace).await.map_err(|e| e.to_string())?;
    let local_parent = relative.rsplit_once('/').map_or(".", |(parent, _)| parent);
    let parent_xml = w::run(
        &info.root,
        &["info", "--xml", "--", &w::target(local_parent)],
    )
    .await?;
    let local_xml = status(&info.root, &relative).await?;
    let rows = svn::parse_status_xml(&local_xml).map_err(|e| e.to_string())?;
    if local_xml.contains("file-external=\"true\"")
        || rows
            .iter()
            .any(|row| row.switched || row.status_code == "external")
    {
        return Err("The selection contains a switched path or a working-copy external".into());
    }
    let orphan = detail.conflict.is_none()
        && rows.iter().any(|row| {
            row.path == relative && ["unversioned", "ignored"].contains(&row.status_code.as_str())
        });
    let replacement = detail.conflict.is_none()
        && rows
            .iter()
            .any(|row| row.path == relative && row.status_code == "replaced");
    let replacement_info = if replacement {
        // Undoing only one half of a move can change schedules outside this
        // subtree. An ordinary replacement or copy has no coupled endpoint.
        if ["moved-from=", "moved-to=", "<moved-from>", "<moved-to>"]
            .iter()
            .any(|marker| local_xml.contains(marker))
        {
            return Err(
                "Resolve both paths of the SVN move before undoing this replacement".into(),
            );
        }
        if rows
            .iter()
            .any(|row| row.status_code == "conflicted" || row.prop_status == "conflicted")
        {
            return Err(
                "Resolve conflicts below the replaced path before undoing the replacement".into(),
            );
        }
        let xml = w::run(&info.root, &["info", "--xml", "--", &w::target(&relative)]).await?;
        if w::field(&xml, "schedule") != "replace" {
            return Err("The replacement changed; refresh the preview".into());
        }
        Some(xml)
    } else {
        None
    };
    let conflict = detail.conflict.as_ref();
    let summary = conflict.and_then(|c| c.summary.as_ref());
    if !orphan && !replacement && !summary.is_some_and(|s| s.tree_conflict) {
        return Err(
            "Select a tree conflict, a local replacement, or an unversioned path left by an update"
                .into(),
        );
    }
    let current_url = child_url(&workspace_info.url, file)?;
    if Some(w::field(&parent_xml, "url").as_str())
        != current_url.rsplit_once('/').map(|(parent, _)| parent)
    {
        return Err("The selected parent is switched to a different repository path".into());
    }
    let mut preview = Preview {
        mode: "manual",
        revision: 0,
        url: current_url.clone(),
        kind: String::new(),
        moved_to: None,
        nodes: Vec::new(),
        incoming_nodes: Vec::new(),
        keepable: Vec::new(),
        fingerprint: String::new(),
    };
    if let Some(summary) = summary.filter(|s| s.operation != "update" && s.operation != "switch") {
        if let Some(source) = &summary.incoming {
            preview.revision = source.revision;
            preview.url = source.url.clone();
            preview.kind = source.kind.clone();
            if summary.operation == "merge"
                && summary.action == "delete"
                && summary.schedule == "normal"
                && source.kind == "none"
            {
                preview.mode = "mergeDelete";
            }
        }
    } else {
        let head = w::run(
            workspace,
            &[
                "info",
                "--xml",
                "-r",
                "HEAD",
                "--",
                &format!("{}@HEAD", workspace_info.url),
            ],
        )
        .await?;
        if w::field(&head, "uuid") != info.uuid {
            return Err("The repository identity changed".into());
        }
        preview.revision = svn::parse_info_xml(&head)
            .map_err(|e| e.to_string())?
            .revision;
        let pinned = format!("{}@{}", current_url, preview.revision);
        match w::run(workspace, &["info", "--xml", "--", &pinned]).await {
            Ok(xml) => {
                preview.kind = svn::parse_info_xml(&xml)
                    .map_err(|e| e.to_string())?
                    .node_kind;
                if !orphan && ["dir", "file"].contains(&preview.kind.as_str()) {
                    preview.mode = if replacement {
                        "restoreReplacement"
                    } else {
                        "restore"
                    };
                }
            }
            Err(error) if error.contains("W170000") || error.contains("E160013") => {
                let relative_url = w::valid_url(&current_url)?;
                let repository_url = w::valid_url(&info.repository_root)?;
                let repository_path = repository_url.path().trim_end_matches('/');
                let path = relative_url
                    .path()
                    .strip_prefix(repository_path)
                    .filter(|p| p.starts_with('/'))
                    .ok_or("Target outside repository")?;
                // SVN log paths are decoded XML strings, while URL paths are percent encoded.
                let path = percent_encoding::percent_decode_str(path)
                    .decode_utf8()
                    .map_err(|e| e.to_string())?;
                let parent = current_url
                    .rsplit_once('/')
                    .ok_or("Missing repository parent")?
                    .0;
                let history = w::run(
                    workspace,
                    &[
                        "log",
                        "--xml",
                        "--verbose",
                        "--stop-on-copy",
                        "--limit",
                        "200",
                        "-r",
                        &format!("{}:1", preview.revision),
                        "--",
                        &format!("{parent}@{}", preview.revision),
                    ],
                )
                .await?;
                match deletion(&history, &path)? {
                    Some(None) => {
                        preview.kind = "none".into();
                        preview.mode = "delete";
                    }
                    Some(Some(destination)) => {
                        preview.kind = "none".into();
                        preview.mode = "moved";
                        preview.moved_to = Some(destination);
                    }
                    None => preview.mode = "unknown",
                }
            }
            Err(error) => return Err(error),
        }
    }
    let mut properties = None;
    if ["restore", "restoreReplacement"].contains(&preview.mode) && preview.kind == "dir" {
        let pinned = format!("{}@{}", preview.url, preview.revision);
        let list = w::run(workspace, &["list", "--xml", "--recursive", "--", &pinned]).await?;
        preview.incoming_nodes = crate::conflict_review::parse_children(&list, 10_000)?;
        if preview.incoming_nodes.len() > 10_000 {
            return Err("Too many repository entries for a single resolution preview".into());
        }
        for node in &preview.incoming_nodes {
            w::safe_child(root, &format!("{relative}/{}", node.name))?;
        }
    }
    if ["delete", "restore", "restoreReplacement", "mergeDelete"].contains(&preview.mode) {
        preview.nodes = scan(info.root.clone(), relative.clone()).await?;
        if preview.mode == "restore" && preview.kind == "dir" {
            let repository_paths = preview
                .incoming_nodes
                .iter()
                .map(|node| {
                    (
                        format!("{relative}/{}", node.name).to_lowercase(),
                        node.kind.as_str(),
                    )
                })
                .collect::<std::collections::HashMap<_, _>>();
            for node in preview
                .nodes
                .iter()
                .filter(|node| node.kind == "file" && node.path != relative)
            {
                let path = node.path.to_lowercase();
                let artifact = conflict.is_some_and(|conflict| {
                    conflict
                        .versions
                        .iter()
                        .any(|v| v.path == node.path && v.side != "working")
                });
                if !artifact
                    && !repository_paths.contains_key(&path)
                    && !path
                        .match_indices('/')
                        .any(|(at, _)| repository_paths.get(&path[..at]) == Some(&"file"))
                {
                    preview.keepable.push(node.path.clone());
                }
            }
        }
        if !orphan {
            let result = w::run(
                &info.root,
                &[
                    "proplist",
                    "--xml",
                    "--verbose",
                    "--depth",
                    "infinity",
                    "--",
                    &w::target(&relative),
                ],
            )
            .await;
            match result {
                Ok(xml) => properties = Some(xml),
                Err(error)
                    if summary.is_some_and(|s| s.schedule == "delete")
                        && error.contains("W200005") => {}
                Err(error) => return Err(error),
            }
        }
        let fingerprint = serde_json::to_vec(&(
            &info,
            &workspace_info.url,
            &relative,
            &preview,
            w::canonical_xml_fingerprint(&local_xml)?,
            &properties,
            conflict
                .map(|c| w::canonical_xml_fingerprint(&c.details))
                .transpose()?,
            replacement_info
                .as_deref()
                .map(w::canonical_xml_fingerprint)
                .transpose()?,
        ))
        .map_err(|e| e.to_string())?;
        preview.fingerprint = w::digest(&fingerprint);
    }
    Ok(Inspection {
        identity: info,
        workspace_url: workspace_info.url,
        relative,
        full,
        orphan,
        local_xml,
        conflict_xml: conflict.map(|c| c.details.clone()).or(replacement_info),
        properties,
        preview,
    })
}

#[tauri::command]
pub async fn preview_tree_resolution(workspace: String, file: String) -> w::Result<Preview> {
    Ok(inspect(&workspace, &file).await?.preview)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    file: String,
    output: String,
    error: Option<String>,
    recovery: Option<String>,
    status: Option<svn::StatusPatch>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow_tests::{runtime, Fixture};

    fn checkout(f: &Fixture, name: &str) -> String {
        let path = f.temp.join(name).to_string_lossy().into_owned();
        f.svn(None, &["checkout", &format!("{}/dev", f.url), &path]);
        path
    }

    fn choice(file: &str, inspection: &Inspection) -> Selection {
        Selection {
            file: file.into(),
            fingerprint: inspection.preview.fingerprint.clone(),
            keep: Vec::new(),
        }
    }

    #[test]
    fn tree_resolution_restores_an_incoming_add_and_rejects_a_stale_preview() {
        let f = Fixture::new();
        let dir = "Build @ & Tools";
        let observer = checkout(&f, "observer");
        let target = Path::new(&observer).join(dir);
        fs::create_dir(&target).unwrap();
        fs::write(target.join("local.dll"), b"local").unwrap();
        fs::create_dir(f.root().join(dir)).unwrap();
        fs::write(f.root().join(dir).join("remote.dll"), b"remote").unwrap();
        f.svn(Some(&f.dev), &["add", "--no-ignore", "--", &w::target(dir)]);
        f.svn(Some(&f.dev), &["commit", "-m", "add tools"]);
        assert!(f
            .svn(Some(&observer), &["update", "--accept", "postpone"])
            .contains("Tree conflicts: 1"));
        runtime().block_on(async {
            let restored = inspect(&observer, dir).await.unwrap();
            assert_eq!(restored.preview.mode, "restore", "{:?}", restored.preview);
            fs::write(target.join("local.dll"), b"edited after preview").unwrap();
            let data = f.temp.join("data");
            assert!(execute(&data, &observer, vec![choice(dir, &restored)])
                .await
                .is_err());
            assert!(!data.exists());
            let restored = inspect(&observer, dir).await.unwrap();
            let mut selection = choice(dir, &restored);
            selection.keep.push(format!("{dir}/local.dll"));
            let result = execute(&data, &observer, vec![selection]).await.unwrap();
            assert!(result[0].error.is_none(), "{result:?}");
            assert_eq!(
                result[0].status.as_ref().unwrap().entries[0].status_code,
                "unversioned"
            );
            assert_eq!(fs::read(target.join("remote.dll")).unwrap(), b"remote");
            assert_eq!(
                fs::read(target.join("local.dll")).unwrap(),
                b"edited after preview"
            );
            assert_eq!(
                fs::read(
                    Path::new(result[0].recovery.as_ref().unwrap())
                        .join("files")
                        .join(dir)
                        .join("local.dll")
                )
                .unwrap(),
                b"edited after preview"
            );
        });
    }

    #[test]
    fn tree_resolution_applies_remote_deletion_to_conflicted_stale_and_unversioned_nodes() {
        let f = Fixture::new();
        let dir = "Plugin Binaries";
        let stale = checkout(&f, "stale");
        let stale_path = Path::new(&stale).join(dir);
        fs::create_dir(&stale_path).unwrap();
        fs::write(stale_path.join("build.dll"), b"stale local").unwrap();
        fs::create_dir(f.root().join(dir)).unwrap();
        fs::write(f.root().join(dir).join("tracked.dll"), b"remote").unwrap();
        f.svn(Some(&f.dev), &["add", "--no-ignore", dir]);
        f.svn(Some(&f.dev), &["commit", "-m", "add binaries"]);
        f.svn(Some(&stale), &["update", "--accept", "postpone"]);
        let edited = checkout(&f, "edited");
        fs::write(
            Path::new(&edited).join(dir).join("tracked.dll"),
            b"local edits",
        )
        .unwrap();
        fs::write(Path::new(&edited).join("text.txt"), b"leave this alone").unwrap();
        let residue = checkout(&f, "residue");
        fs::write(
            Path::new(&residue).join(dir).join("residue.dll"),
            b"local build",
        )
        .unwrap();
        f.svn(Some(&f.dev), &["delete", dir]);
        f.svn(Some(&f.dev), &["commit", "-m", "remove binaries"]);
        for path in [&edited, &residue] {
            f.svn(Some(path), &["update", "--accept", "postpone"]);
        }
        runtime().block_on(async {
            let original_revision = w::remote(&f.dev, &format!("{}/dev", f.url))
                .await
                .unwrap()
                .0
                .revision;
            for (path, local, bytes, orphan) in [
                (&stale, "build.dll", b"stale local".as_slice(), false),
                (&edited, "tracked.dll", b"local edits".as_slice(), false),
                (&residue, "residue.dll", b"local build".as_slice(), true),
            ] {
                let inspection = inspect(path, dir).await.unwrap();
                assert_eq!(
                    inspection.preview.mode, "delete",
                    "{:?}",
                    inspection.preview
                );
                assert_eq!(inspection.orphan, orphan);
                let result = execute(&f.temp.join("data"), path, vec![choice(dir, &inspection)])
                    .await
                    .unwrap();
                assert!(result[0].error.is_none(), "{result:?}");
                assert!(result[0].status.as_ref().unwrap().entries.is_empty());
                assert!(!Path::new(path).join(dir).exists());
                assert_eq!(
                    fs::read(
                        Path::new(result[0].recovery.as_ref().unwrap())
                            .join("files")
                            .join(dir)
                            .join(local)
                    )
                    .unwrap(),
                    bytes
                );
            }
            assert_eq!(
                fs::read(Path::new(&edited).join("text.txt")).unwrap(),
                b"leave this alone"
            );
            assert_eq!(
                w::remote(&f.dev, &format!("{}/dev", f.url))
                    .await
                    .unwrap()
                    .0
                    .revision,
                original_revision
            );
        });
    }

    #[test]
    fn tree_resolution_never_treats_untracked_paths_or_moves_as_confirmed_deletion() {
        let f = Fixture::new();
        let observer = checkout(&f, "observer");
        fs::write(Path::new(&observer).join("never tracked.txt"), "local").unwrap();
        fs::write(Path::new(&observer).join("text.txt"), "changed").unwrap();
        f.svn(Some(&f.dev), &["move", "text.txt", "new.txt"]);
        f.svn(Some(&f.dev), &["commit", "-m", "move file"]);
        f.svn(Some(&observer), &["update", "--accept", "postpone"]);
        runtime().block_on(async {
            let unknown = inspect(&observer, "never tracked.txt").await.unwrap();
            assert_eq!(unknown.preview.mode, "unknown");
            assert!(unknown.preview.fingerprint.is_empty());
            let moved = inspect(&observer, "text.txt").await.unwrap();
            assert_eq!(moved.preview.mode, "moved");
            assert_eq!(moved.preview.moved_to.as_deref(), Some("/dev/new.txt"));
            assert!(moved.preview.fingerprint.is_empty());
        });
    }

    #[test]
    fn tree_resolution_restores_a_copied_replacement_with_missing_children() {
        let f = Fixture::new();
        let dir = "Plugins/ExampleMover";
        fs::create_dir_all(f.root().join(dir)).unwrap();
        fs::write(f.root().join(dir).join("old.txt"), "old repository content").unwrap();
        f.svn(Some(&f.dev), &["add", "Plugins"]);
        f.svn(Some(&f.dev), &["commit", "-m", "add plugin"]);
        let observer = checkout(&f, "replacement-review");
        let target = Path::new(&observer).join(dir);
        fs::write(
            f.root().join(dir).join("old.txt"),
            "latest repository content",
        )
        .unwrap();
        f.svn(Some(&f.dev), &["commit", "-m", "update plugin"]);
        f.svn(Some(&observer), &["delete", dir]);
        f.svn(
            Some(&observer),
            &["copy", &format!("{}/dev/{dir}@4", f.url), dir],
        );
        fs::remove_file(target.join("old.txt")).unwrap();
        fs::write(target.join("local.txt"), "saved local content").unwrap();
        fs::write(Path::new(&observer).join("text.txt"), "unrelated edit").unwrap();
        let before = f.svn(Some(&observer), &["status", "-v", "--xml", dir]);
        assert!(
            before.contains("item=\"replaced\"")
                && before.contains("copied=\"true\"")
                && before.contains("item=\"missing\""),
            "{before}"
        );
        runtime().block_on(async {
            let review = inspect(&observer, dir).await.unwrap();
            assert_eq!(review.preview.mode, "restoreReplacement");
            assert!(review
                .preview
                .incoming_nodes
                .iter()
                .any(|node| node.name == "old.txt"));
            let result = execute(&f.temp.join("data"), &observer, vec![choice(dir, &review)])
                .await
                .unwrap();
            assert!(result[0].error.is_none(), "{result:?}");
            assert!(result[0].status.as_ref().unwrap().entries.is_empty());
            assert_eq!(
                fs::read_to_string(target.join("old.txt")).unwrap(),
                "latest repository content"
            );
            assert!(!target.join("local.txt").exists());
            assert_eq!(
                fs::read_to_string(
                    Path::new(result[0].recovery.as_ref().unwrap())
                        .join("files")
                        .join(dir)
                        .join("local.txt")
                )
                .unwrap(),
                "saved local content"
            );
            assert_eq!(
                fs::read_to_string(Path::new(&observer).join("text.txt")).unwrap(),
                "unrelated edit"
            );
            assert_eq!(
                w::remote(&f.dev, &format!("{}/dev", f.url))
                    .await
                    .unwrap()
                    .0
                    .revision,
                5
            );
        });
    }

    #[test]
    fn tree_resolution_rejects_a_replacement_made_by_a_local_move() {
        let f = Fixture::new();
        f.svn(Some(&f.dev), &["delete", "delete.txt"]);
        f.svn(Some(&f.dev), &["move", "text.txt", "delete.txt"]);
        runtime().block_on(async {
            let error = inspect(&f.dev, "delete.txt").await.err().unwrap();
            assert!(error.contains("both paths of the SVN move"), "{error}");
            assert!(f.root().join("delete.txt").is_file());
            assert!(!f.root().join("text.txt").exists());
        });
    }

    #[test]
    fn tree_resolution_applies_merge_deletion_as_a_pending_change_without_using_head() {
        let f = Fixture::new();
        let target = checkout(&f, "merge-target");
        let other = format!("{}/publish", f.url);
        let file = "text.txt";
        let remote = f.temp.join("merge-source").to_string_lossy().into_owned();
        f.svn(None, &["checkout", &other, &remote]);
        f.svn(Some(&remote), &["delete", file]);
        f.svn(Some(&remote), &["commit", "-m", "merge source deletion"]);
        fs::write(Path::new(&target).join(file), "target version").unwrap();
        f.svn(Some(&target), &["commit", "-m", "edit merge target"]);
        f.svn(Some(&target), &["update"]);
        f.svn(
            Some(&target),
            &["merge", "--accept", "postpone", "-c", "4", &other, "."],
        );
        runtime().block_on(async {
            let inspection = inspect(&target, file).await.unwrap();
            assert_eq!(
                inspection.preview.mode, "mergeDelete",
                "{:?}",
                inspection.preview
            );
            assert_eq!(inspection.preview.revision, 4);
            let result = execute(
                &f.temp.join("data"),
                &target,
                vec![choice(file, &inspection)],
            )
            .await
            .unwrap();
            assert!(result[0].error.is_none(), "{result:?}");
            assert!(!Path::new(&target).join(file).exists());
            assert_eq!(
                result[0].status.as_ref().unwrap().entries[0].status_code,
                "deleted"
            );
            assert!(w::repository_conflict_detail(target, file.into())
                .await
                .unwrap()
                .conflict
                .is_none());
        });
    }
}

fn save_and_remove(data: &Path, inspected: &Inspection) -> w::Result<()> {
    let root = Path::new(&inspected.identity.root);
    let payload = data.join("files");
    fs::create_dir(&payload).map_err(|e| e.to_string())?;
    w::atomic_json(
        &data.join("manifest.json"),
        &serde_json::json!({
            "workspace": inspected.identity.root,
            "path": inspected.relative,
            "preview": inspected.preview,
        }),
    )?;
    for node in &inspected.preview.nodes {
        let file = w::safe_child(root, &node.path)?;
        let backup = w::safe_child(&payload, &node.path)?;
        if let Some(hash) = &node.hash {
            fs::create_dir_all(backup.parent().ok_or("Missing recovery parent")?)
                .map_err(|e| e.to_string())?;
            if crate::asset_stash::copy_file(&file, &backup)? != *hash {
                return Err(format!("Changed since preview: {}", node.path));
            }
        } else {
            fs::create_dir_all(backup).map_err(|e| e.to_string())?;
        }
    }
    if filesystem_nodes(root, &inspected.relative)? != inspected.preview.nodes {
        return Err("Local files changed during recovery copy. Generate a fresh preview.".into());
    }
    for node in inspected.preview.nodes.iter().rev() {
        let file = w::safe_child(root, &node.path)?;
        if node.kind == "dir" {
            fs::remove_dir(file).map_err(|e| format!("{}: {e}", node.path))?;
        } else {
            fs::remove_file(file).map_err(|e| format!("{}: {e}", node.path))?;
        }
    }
    Ok(())
}

async fn apply_one(
    data: &Path,
    workspace: &str,
    file: String,
    inspected: Inspection,
    keep: Vec<String>,
) -> Applied {
    let root = &inspected.identity.root;
    let recovery = data.join("conflict-recovery").join(w::id());
    let target = w::target(&inspected.relative);
    let revision = inspected.preview.revision.to_string();
    let mode = inspected.preview.mode;
    let mut output = String::new();
    let result: w::Result<()> = async {
        fs::create_dir_all(&recovery).map_err(|e| e.to_string())?;
        if w::canonical_xml_fingerprint(&status(root, &inspected.relative).await?)?
            != w::canonical_xml_fingerprint(&inspected.local_xml)?
        {
            return Err("The working-copy status changed since preview".into());
        }
        for (name, content) in [
            ("status.xml", Some(&inspected.local_xml)),
            ("info.xml", inspected.conflict_xml.as_ref()),
            ("properties.xml", inspected.properties.as_ref()),
        ] {
            if let Some(content) = content {
                fs::write(recovery.join(name), content).map_err(|e| e.to_string())?;
            }
        }
        let recovery_dir = fs::canonicalize(&recovery).map_err(|e| e.to_string())?;
        if recovery_dir.starts_with(fs::canonicalize(root).map_err(|e| e.to_string())?) {
            return Err("Recovery must be outside the working copy".into());
        }
        let disk_recovery = recovery.clone();
        let disk_inspection = inspected.clone();
        tokio::task::spawn_blocking(move || save_and_remove(&disk_recovery, &disk_inspection))
            .await
            .map_err(|e| e.to_string())??;
        if mode == "mergeDelete" {
            output.push_str(&w::run(root, &["delete", "--force", "--", &target]).await?);
            output.push_str(
                &w::run(
                    root,
                    &[
                        "resolve", "--accept", "working", "--depth", "empty", "--", &target,
                    ],
                )
                .await?,
            );
        } else if !inspected.orphan {
            output
                .push_str(&w::run(root, &["revert", "--depth", "infinity", "--", &target]).await?);
            output.push_str(
                &w::run(
                    root,
                    &[
                        "update",
                        "--ignore-externals",
                        "--accept",
                        "postpone",
                        "--depth",
                        "infinity",
                        "-r",
                        &revision,
                        "--",
                        &target,
                    ],
                )
                .await?,
            );
        }
        if ["delete", "mergeDelete"].contains(&mode) {
            if inspected.full.try_exists().map_err(|e| e.to_string())? {
                return Err("The local path still exists".into());
            }
        } else {
            let xml = w::run(root, &["info", "--xml", "--", &target]).await?;
            let current = svn::parse_info_xml(&xml).map_err(|e| e.to_string())?;
            if current.revision.to_string() != revision
                || current.node_kind != inspected.preview.kind
                || current.url != inspected.preview.url
                || !inspected.full.exists()
            {
                return Err("Local node does not match the selected repository version".into());
            }
            for node in &inspected.preview.incoming_nodes {
                let full = w::safe_child(
                    Path::new(root),
                    &format!("{}/{}", inspected.relative, node.name),
                )?;
                if (node.kind == "dir" && !full.is_dir())
                    || (node.kind == "file" && !full.is_file())
                {
                    return Err(format!("Missing restored repository item: {}", node.name));
                }
            }
            for path in &keep {
                let destination = w::safe_child(Path::new(root), path)?;
                if destination.try_exists().map_err(|e| e.to_string())? {
                    return Err(format!(
                        "Cannot restore local-only file over an existing file: {path}"
                    ));
                }
                fs::create_dir_all(destination.parent().ok_or("Missing local destination")?)
                    .map_err(|e| e.to_string())?;
                let source = w::safe_child(&recovery.join("files"), path)?;
                crate::asset_stash::copy_file(&source, &destination)?;
            }
        }
        Ok(())
    }
    .await;
    let mut error = result.err();
    let patch: w::Result<svn::StatusPatch> = async {
        let xml = status(root, &inspected.relative).await?;
        let mut entries = svn::parse_status_xml(&xml).map_err(|e| e.to_string())?;
        entries.retain(|e| {
            e.status_code != "normal"
                || ["modified", "conflicted"].contains(&e.prop_status.as_str())
        });
        let matches = if mode == "mergeDelete" {
            entries
                .iter()
                .any(|entry| entry.path == inspected.relative && entry.status_code == "deleted")
                && entries.iter().all(|entry| {
                    entry.status_code == "deleted" && entry.prop_status != "conflicted"
                })
        } else {
            entries.iter().all(|entry| {
                ["unversioned", "ignored"].contains(&entry.status_code.as_str())
                    && keep.iter().any(|path| {
                        path == &entry.path || path.starts_with(&format!("{}/", entry.path))
                    })
            })
        };
        if !matches && error.is_none() {
            error = Some("Pending changes remain in the resolved path".into());
        }
        for entry in &mut entries {
            entry.path = format!(
                "{file}{}",
                entry
                    .path
                    .strip_prefix(&inspected.relative)
                    .ok_or("Unexpected status path")?
            );
        }
        let _ = svn::invalidate_status(Path::new(workspace));
        Ok(svn::StatusPatch {
            workspace: workspace.into(),
            expected_url: inspected.workspace_url.clone(),
            paths: vec![],
            subtrees: vec![file.clone()],
            entries,
        })
    }
    .await;
    if let Err(problem) = &patch {
        error = Some(match error {
            Some(previous) => format!("{previous}\n{problem}"),
            None => problem.clone(),
        });
    }
    Applied {
        file,
        output,
        error,
        recovery: recovery
            .is_dir()
            .then(|| recovery.to_string_lossy().into_owned()),
        status: patch.ok(),
    }
}

#[derive(serde::Deserialize)]
pub struct Selection {
    file: String,
    fingerprint: String,
    #[serde(default)]
    keep: Vec<String>,
}

async fn execute(
    data: &Path,
    workspace: &str,
    selections: Vec<Selection>,
) -> w::Result<Vec<Applied>> {
    if selections.is_empty() || selections.len() > 50 {
        return Err("Select between 1 and 50 paths per operation".into());
    }
    let info = w::identity(workspace).await?;
    let _guard = w::acquire_identity(&info)?;
    let mut checked: Vec<(String, Inspection, Vec<String>)> = Vec::new();
    for Selection {
        file,
        fingerprint,
        mut keep,
    } in selections
    {
        let current = inspect(workspace, &file).await?;
        if current.identity != info
            || fingerprint.is_empty()
            || current.preview.fingerprint != fingerprint
        {
            return Err(format!(
                "Conflict or repository changed since preview: {file}"
            ));
        }
        if checked.iter().any(|(_, other, _)| {
            let path = current.relative.to_lowercase();
            let other = other.relative.to_lowercase();
            path == other
                || path.starts_with(&format!("{other}/"))
                || other.starts_with(&format!("{path}/"))
        }) {
            return Err("Select non-overlapping conflict paths".into());
        }
        keep.sort();
        keep.dedup();
        if keep
            .iter()
            .any(|path| !current.preview.keepable.contains(path))
        {
            return Err(
                "The selected local file overlaps a repository item or is outside the preview"
                    .into(),
            );
        }
        checked.push((file, current, keep));
    }
    let mut results = Vec::new();
    for (file, inspected, keep) in checked {
        let result = apply_one(data, workspace, file, inspected, keep).await;
        let failed = result.error.is_some();
        results.push(result);
        if failed {
            break;
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn execute_tree_resolution(
    app: tauri::AppHandle,
    workspace: String,
    selections: Vec<Selection>,
) -> w::Result<Vec<Applied>> {
    execute(&w::data_dir(&app)?, &workspace, selections).await
}

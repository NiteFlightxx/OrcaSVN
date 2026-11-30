use crate::{conflict_review::attr, svn, workflows as w};
use base64::{engine::general_purpose::STANDARD, Engine};
use quick_xml::{events::Event, Reader};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Value {
    text: String,
    binary: bool,
}

impl Value {
    fn bytes(&self) -> w::Result<Vec<u8>> {
        if self.binary {
            let encoded: String = self
                .text
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect();
            STANDARD.decode(encoded).map_err(|e| e.to_string())
        } else {
            Ok(self.text.as_bytes().to_vec())
        }
    }
}

fn properties(xml: &str) -> w::Result<BTreeMap<String, Value>> {
    let mut map = BTreeMap::new();
    let mut reader = Reader::from_str(xml);
    let mut property = None;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) if e.name().as_ref() == b"property" => {
                property = Some((
                    attr(&e, "name")?,
                    Value {
                        text: String::new(),
                        binary: attr(&e, "encoding")? == "base64",
                    },
                ));
            }
            Event::Text(text) => {
                if let Some((_, value)) = &mut property {
                    value
                        .text
                        .push_str(&text.unescape().map_err(|e| e.to_string())?);
                }
            }
            Event::End(e) if e.name().as_ref() == b"property" => {
                map.extend(property.take());
            }
            Event::Empty(e) if e.name().as_ref() == b"property" => {
                map.insert(
                    attr(&e, "name")?,
                    Value {
                        text: String::new(),
                        binary: false,
                    },
                );
            }
            Event::Eof => return Ok(map),
            _ => {}
        }
    }
}

#[derive(Debug, Serialize)]
struct Row {
    name: String,
    base: Option<Value>,
    local: Option<Value>,
    incoming: Option<Value>,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    rows: Vec<Row>,
    fingerprint: String,
}

async fn list(path: &str, target: &str) -> w::Result<String> {
    w::run(
        path,
        &[
            "proplist",
            "--xml",
            "--verbose",
            "--depth",
            "empty",
            "--",
            target,
        ],
    )
    .await
}

async fn inspect(
    workspace: &str,
    file: &str,
) -> w::Result<(w::Identity, w::Conflict, String, Preview)> {
    let detail = w::repository_conflict_detail(workspace.into(), file.into()).await?;
    let conflict = detail
        .conflict
        .ok_or("Property conflict is no longer present")?;
    if conflict.kind != "property"
        || conflict
            .versions
            .iter()
            .any(|v| ["base", "local", "incoming"].contains(&v.side.as_str()))
    {
        return Err(
            "Resolve file content and tree changes before applying a property-only resolution"
                .into(),
        );
    }
    let summary = conflict
        .summary
        .as_ref()
        .ok_or("Property conflict details unavailable")?;
    let source_left = summary
        .base
        .as_ref()
        .ok_or("Missing property base revision")?;
    let source_right = summary
        .incoming
        .as_ref()
        .ok_or("Missing incoming property revision")?;
    let local_xml = list(&detail.identity.root, &w::target(&conflict.path)).await?;
    let base = properties(
        &list(
            workspace,
            &format!("{}@{}", source_left.url, source_left.revision),
        )
        .await?,
    )?;
    let incoming = properties(
        &list(
            workspace,
            &format!("{}@{}", source_right.url, source_right.revision),
        )
        .await?,
    )?;
    let local = properties(&local_xml)?;
    let names: std::collections::BTreeSet<_> = base.keys().chain(incoming.keys()).collect();
    let rows = names
        .into_iter()
        .filter_map(|name| {
            let (old, current, new) = (base.get(name), local.get(name), incoming.get(name));
            (old != new && current != new).then(|| Row {
                name: name.clone(),
                base: old.cloned(),
                local: current.cloned(),
                incoming: new.cloned(),
            })
        })
        .collect::<Vec<_>>();
    let fingerprint = w::digest(
        &serde_json::to_vec(&(
            &detail.identity,
            w::canonical_xml_fingerprint(&conflict.details)?,
            &local,
            &rows,
        ))
        .map_err(|e| e.to_string())?,
    );
    Ok((
        detail.identity,
        conflict,
        local_xml,
        Preview { rows, fingerprint },
    ))
}

#[tauri::command]
pub async fn preview_property_resolution(workspace: String, file: String) -> w::Result<Preview> {
    Ok(inspect(&workspace, &file).await?.3)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    name: String,
    use_incoming: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    error: Option<String>,
    recovery: String,
    status: Option<svn::StatusPatch>,
}

async fn apply(
    data: &Path,
    workspace: &str,
    file: &str,
    expected: &str,
    choices: Vec<Choice>,
) -> w::Result<Applied> {
    let _writer = w::acquire(workspace).await?;
    let (info, conflict, local, preview) = inspect(workspace, file).await?;
    if preview.fingerprint != expected
        || preview.rows.is_empty()
        || preview.rows.len() != choices.len()
    {
        return Err("Property choices or local state changed. Refresh the preview.".into());
    }
    let mut selection = BTreeMap::new();
    for choice in choices {
        selection.insert(choice.name, choice.use_incoming);
    }
    if preview
        .rows
        .iter()
        .any(|row| !selection.contains_key(&row.name))
    {
        return Err("Choose a version for every displayed property".into());
    }
    let target = w::target(&conflict.path);
    let recovery = w::resolution_backup(data, &info, &conflict, "property-review", Some(&local))?;
    let result: w::Result<()> = async {
        for row in &preview.rows {
            if !selection[&row.name] {
                continue;
            }
            if let Some(value) = &row.incoming {
                let value_file = recovery.join("incoming-value");
                fs::write(&value_file, value.bytes()?).map_err(|e| e.to_string())?;
                let path = value_file.to_str().ok_or("Invalid recovery path")?;
                w::run(
                    &info.root,
                    &["propset", "--file", path, "--", &row.name, &target],
                )
                .await?;
            } else {
                w::run(&info.root, &["propdel", "--", &row.name, &target]).await?;
            }
        }
        let actual = properties(&list(&info.root, &target).await?)?;
        for row in &preview.rows {
            let value = if selection[&row.name] {
                &row.incoming
            } else {
                &row.local
            };
            let bytes = |value: Option<&Value>| value.map(Value::bytes).transpose();
            if bytes(actual.get(&row.name))? != bytes(value.as_ref())? {
                return Err(format!("Unexpected value for property {}", row.name));
            }
        }
        w::run(
            &info.root,
            &[
                "resolve", "--accept", "working", "--depth", "empty", "--", &target,
            ],
        )
        .await?;
        Ok(())
    }
    .await;
    let mut error = result.err();
    let patch: w::Result<_> = async {
        let xml = w::run(
            &info.root,
            &[
                "status",
                "--xml",
                "--depth",
                "empty",
                "--ignore-externals",
                "--",
                &target,
            ],
        )
        .await?;
        let mut entries = svn::parse_status_xml(&xml).map_err(|e| e.to_string())?;
        for entry in &mut entries {
            if entry.path != conflict.path {
                return Err("Unexpected property status path".into());
            }
            if entry.prop_status == "conflicted" && error.is_none() {
                error = Some("The property conflict remains".into());
            }
            entry.path = file.into();
        }
        let expected_url = svn::info(workspace).await.map_err(|e| e.to_string())?.url;
        Ok(svn::StatusPatch {
            workspace: workspace.into(),
            expected_url,
            paths: vec![file.into()],
            subtrees: vec![],
            entries,
        })
    }
    .await;
    let _ = svn::invalidate_status(Path::new(workspace));
    if let Err(problem) = &patch {
        error = Some([error.unwrap_or_default(), problem.clone()].join("\n"));
    }
    Ok(Applied {
        error,
        recovery: recovery.to_string_lossy().into_owned(),
        status: patch.ok(),
    })
}

#[tauri::command]
pub async fn execute_property_resolution(
    app: tauri::AppHandle,
    workspace: String,
    file: String,
    fingerprint: String,
    choices: Vec<Choice>,
) -> w::Result<Applied> {
    apply(
        &w::data_dir(&app)?,
        &workspace,
        &file,
        &fingerprint,
        choices,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow_tests::{runtime, Fixture};

    #[test]
    fn property_resolution_can_keep_one_value_and_accept_a_deleted_property() {
        let f = Fixture::new();
        let file = "text.txt";
        for name in ["custom:first", "custom:second"] {
            f.svn(Some(&f.dev), &["propset", name, "base", file]);
        }
        f.svn(Some(&f.dev), &["commit", "-m", "add base props"]);
        let reader = f
            .temp
            .join("property-reader")
            .to_string_lossy()
            .into_owned();
        f.svn(None, &["checkout", &format!("{}/dev", f.url), &reader]);
        for name in ["custom:first", "custom:second"] {
            f.svn(Some(&reader), &["propset", name, "mine", file]);
        }
        f.svn(Some(&f.dev), &["propset", "custom:first", "remote", file]);
        f.svn(Some(&f.dev), &["propdel", "custom:second", file]);
        f.svn(Some(&f.dev), &["commit", "-m", "change and remove props"]);
        f.svn(Some(&reader), &["update", "--accept", "postpone"]);
        runtime().block_on(async {
            let preview = inspect(&reader, file).await.unwrap().3;
            assert_eq!(preview.rows.len(), 2);
            assert_eq!(preview.rows[0].incoming.as_ref().unwrap().text, "remote");
            assert!(preview.rows[1].incoming.is_none());
            let result = apply(
                &f.temp.join("data"),
                &reader,
                file,
                &preview.fingerprint,
                vec![
                    Choice {
                        name: "custom:first".into(),
                        use_incoming: false,
                    },
                    Choice {
                        name: "custom:second".into(),
                        use_incoming: true,
                    },
                ],
            )
            .await
            .unwrap();
            assert!(result.error.is_none(), "{result:?}");
            assert_eq!(
                f.svn(Some(&reader), &["propget", "custom:first", file])
                    .trim(),
                "mine"
            );
            assert!(!f
                .svn(Some(&reader), &["proplist", file])
                .contains("custom:second"));
            assert!(w::repository_conflict_detail(reader, file.into())
                .await
                .unwrap()
                .conflict
                .is_none());
        });
    }
}

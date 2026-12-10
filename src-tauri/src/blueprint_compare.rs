//! Reads the saved editor graphs of a working asset and its local SVN BASE.
use crate::{file_actions, svn, workflows as w};
use rust_uasset::{
    object::{self, Object},
    package::Package,
    property::Value,
    render::{self, Ctx, Options, Out},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use tauri::Manager;

const MAX_ASSET_BYTES: u64 = 128 * 1024 * 1024;
const MAX_GRAPHS: usize = 512;
const MAX_NODES: usize = 12_000;
const MAX_PINS: usize = 100_000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintComparison {
    base: Option<GraphSnapshot>,
    working: Option<GraphSnapshot>,
    base_error: Option<String>,
    working_error: Option<String>,
}

#[derive(Serialize)]
struct GraphSnapshot {
    graphs: Vec<Graph>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct Graph {
    key: String,
    guid: Option<String>,
    name: String,
    class: String,
    nodes: Vec<Node>,
}

#[derive(Serialize)]
struct Node {
    id: String,
    name: String,
    title: String,
    class: String,
    x: f64,
    y: f64,
    width: Option<f64>,
    height: Option<f64>,
    comment: bool,
    properties: BTreeMap<String, String>,
    pins: Vec<Pin>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Pin {
    id: String,
    name: String,
    label: String,
    output: bool,
    category: String,
    type_label: String,
    default_value: Option<String>,
    tooltip: String,
    hidden: bool,
    links: Vec<Endpoint>,
}

#[derive(Serialize)]
struct Endpoint {
    node: String,
    pin: String,
}

fn saved_guid(object: &Object, property: &str) -> Option<String> {
    match object.prop(property) {
        Some(Value::Guid(guid)) if !guid.is_zero() => Some(guid.to_string()),
        _ => None,
    }
}

fn numbers(object: &Object, property: &str) -> Option<f64> {
    object
        .prop(property)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
}

fn graph_class(class: &str) -> bool {
    matches!(
        class,
        "EdGraph"
            | "AnimationGraph"
            | "AnimationStateMachineGraph"
            | "AnimationStateGraph"
            | "AnimationTransitionGraph"
            | "AnimationCustomTransitionGraph"
            | "AnimationConduitGraph"
    )
}
fn in_blueprint(ctx: &Ctx<'_>, index: i32) -> bool {
    let mut outer = ctx.pkg.outer_of(index);
    for _ in 0..64 {
        let Some(owner) = ctx.obj(outer) else {
            return false;
        };
        if owner.class.ends_with("Blueprint") {
            return true;
        }
        outer = ctx.pkg.outer_of(outer);
    }
    false
}

fn read_asset(file: &Path) -> w::Result<Vec<u8>> {
    let file = File::open(file).map_err(|error| error.to_string())?;
    if file.metadata().map_err(|error| error.to_string())?.len() > MAX_ASSET_BYTES {
        return Err("Unreal package exceeds 128 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_ASSET_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_ASSET_BYTES {
        return Err("Unreal package exceeds 128 MiB".into());
    }
    Ok(bytes)
}

fn warn_for(ctx: &Ctx<'_>, object: &Object, warnings: &mut Vec<String>) {
    if warnings.len() >= 12 {
        return;
    }
    if let Some(error) = object.errors.first() {
        warnings.push(format!(
            "{} – {error}",
            ctx.pkg.export_rel_path(object.index)
        ));
    }
}

fn graph_snapshot(bytes: Vec<u8>) -> w::Result<GraphSnapshot> {
    let package = Package::from_bytes(bytes).map_err(|error| error.to_string())?;
    if package.is_filter_editor_only() || package.uses_unversioned_properties() {
        return Err("Cooked package: editor graph data is unavailable".into());
    }
    if !(1..=package.exports.len()).any(|index| graph_class(&package.class_name(index as i32))) {
        return Err("No supported Blueprint editor graphs were found in this package".into());
    }
    let objects = object::read_all(&package);
    let options = Options {
        verbose: true,
        max_string: 0,
        ..Options::default()
    };
    let ctx = Ctx {
        pkg: &package,
        objs: &objects,
        opts: &options,
        covered: HashSet::new(),
    };
    let mut snapshot = GraphSnapshot {
        graphs: Vec::new(),
        warnings: Vec::new(),
    };
    let mut total_nodes = 0;
    let mut total_pins = 0;
    for graph in ctx
        .objs
        .iter()
        .filter(|object| graph_class(&object.class) && in_blueprint(&ctx, object.index))
    {
        if snapshot.graphs.len() >= MAX_GRAPHS {
            return Err("Unreal package contains too many editor graphs".into());
        }
        warn_for(&ctx, graph, &mut snapshot.warnings);
        let ids = graph
            .prop("Nodes")
            .and_then(Value::as_array)
            .unwrap_or_default();
        let mut seen_nodes = HashSet::new();
        let objects: Vec<_> = ids
            .iter()
            .filter_map(Value::as_object)
            .filter(|index| seen_nodes.insert(*index))
            .filter_map(|index| ctx.obj(index))
            .collect();
        total_nodes += objects.len();
        total_pins += objects.iter().map(|node| node.pins().len()).sum::<usize>();
        if total_nodes > MAX_NODES || total_pins > MAX_PINS {
            return Err("Unreal package contains too many nodes or pins".into());
        }
        let mut guids = HashMap::new();
        for node in &objects {
            if let Some(guid) = saved_guid(node, "NodeGuid") {
                *guids.entry(guid).or_insert(0) += 1;
            }
        }
        let keys: HashMap<_, _> = objects
            .iter()
            .map(|node| {
                let name = ctx.name(node.index);
                let key = saved_guid(node, "NodeGuid")
                    .filter(|guid| guids[guid] == 1)
                    .unwrap_or_else(|| format!("name:{name}"));
                (node.index, key)
            })
            .collect();
        let name = ctx.name(graph.index);
        let mut nodes = Vec::with_capacity(objects.len());
        for node in objects {
            warn_for(&ctx, node, &mut snapshot.warnings);
            let comment = node.class == "EdGraphNode_Comment";
            let title = if node.class == "K2Node_FunctionEntry" {
                name.clone()
            } else {
                render::blueprint::node_title(&ctx, node)
            };
            let properties = node
                .properties
                .iter()
                .filter(|p| {
                    !matches!(
                        p.name.as_str(),
                        "NodeGuid" | "NodePosX" | "NodePosY" | "NodeWidth" | "NodeHeight" | "Pins"
                    )
                })
                .map(|p| {
                    let display = if let Some(value) = ctx.inline(&p.value, 4096) {
                        value
                    } else {
                        let mut out = Out::new();
                        ctx.write_kv(&mut out, 0, &p.display_name(), &p.value);
                        out.s
                    };
                    (p.display_name(), display)
                })
                .collect();
            let pins = node
                .pins()
                .iter()
                .map(|pin| Pin {
                    id: pin.id.to_string(),
                    name: pin.name.clone(),
                    label: pin
                        .friendly_name
                        .as_ref()
                        .map(|text| text.display())
                        .filter(|text| !text.is_empty())
                        .unwrap_or_else(|| pin.name.clone()),
                    output: pin.is_output(),
                    category: pin.pin_type.category.clone(),
                    type_label: pin.pin_type.display(ctx.pkg),
                    default_value: pin.default_display(ctx.pkg),
                    tooltip: pin.tooltip.clone(),
                    hidden: pin.hidden,
                    links: pin
                        .linked_to
                        .iter()
                        .filter_map(|link| {
                            Some(Endpoint {
                                node: keys.get(&link.node)?.clone(),
                                pin: link.pin.to_string(),
                            })
                        })
                        .collect(),
                })
                .collect();
            nodes.push(Node {
                id: keys[&node.index].clone(),
                name: ctx.name(node.index),
                title,
                class: node.class.clone(),
                x: numbers(node, "NodePosX").unwrap_or(0.0),
                y: numbers(node, "NodePosY").unwrap_or(0.0),
                width: numbers(node, "NodeWidth").filter(|n| *n > 0.0),
                height: numbers(node, "NodeHeight").filter(|n| *n > 0.0),
                comment,
                properties,
                pins,
            });
        }
        snapshot.graphs.push(Graph {
            key: ctx.pkg.export_rel_path(graph.index),
            guid: saved_guid(graph, "GraphGuid"),
            name,
            class: graph.class.clone(),
            nodes,
        });
    }
    if snapshot.graphs.is_empty() {
        return Err("No supported Blueprint editor graphs were found in this package".into());
    }
    Ok(snapshot)
}

struct BaseSnapshot(PathBuf);

impl Drop for BaseSnapshot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tauri::command]
pub async fn workspace_blueprint_compare(
    app: tauri::AppHandle,
    path: String,
    file: String,
    expected_url: String,
) -> w::Result<BlueprintComparison> {
    let guard = w::acquire(&path).await?;
    if w::identity(&path).await?.url != expected_url {
        return Err("Working-copy branch changed".into());
    }
    let full = file_actions::owned(&path, &file).await?;
    if !full
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("uasset") || ext.eq_ignore_ascii_case("umap"))
    {
        return Err("Select an Unreal package".into());
    }
    let target = w::target(&file);
    let status = w::run(
        &path,
        &[
            "status",
            "--xml",
            "--verbose",
            "--no-ignore",
            "--depth",
            "empty",
            "--",
            &target,
        ],
    )
    .await?;
    let statuses = svn::parse_status_xml(&status).map_err(|error| error.to_string())?;
    let new_file = statuses.iter().any(|row| {
        matches!(
            row.status_code.as_str(),
            "unversioned" | "added" | "ignored"
        )
    });
    let missing = statuses
        .iter()
        .any(|row| matches!(row.status_code.as_str(), "missing" | "deleted"));
    let working_bytes = if full.is_file() {
        Some(
            tokio::task::spawn_blocking(move || read_asset(&full))
                .await
                .map_err(|error| error.to_string())?,
        )
    } else if missing {
        None
    } else {
        return Err("The selected asset is unavailable".into());
    };
    let base_bytes = if new_file {
        None
    } else {
        let storage = app.state::<crate::app_storage::Storage>();
        let cache = storage.cache.join(if storage.profile.is_some() {
            "blueprintreview"
        } else {
            "asset-compare"
        });
        fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
        let dir = cache.join(w::id());
        fs::create_dir(&dir).map_err(|error| error.to_string())?;
        let snapshot = BaseSnapshot(dir);
        let base = snapshot.0.join("base.uasset");
        let export = w::run(
            &path,
            &[
                "export",
                "-r",
                "BASE",
                "--",
                &target,
                &base.to_string_lossy(),
            ],
        )
        .await;
        Some(match export {
            Ok(_) => tokio::task::spawn_blocking(move || {
                let _hold_directory = snapshot;
                read_asset(&base)
            })
            .await
            .map_err(|error| error.to_string())?,
            Err(error) => Err(error),
        })
    };
    drop(guard);
    tokio::task::spawn_blocking(move || {
        let decode = |bytes: Option<w::Result<Vec<u8>>>| match bytes
            .map(|input| input.and_then(graph_snapshot))
        {
            Some(Ok(data)) => (Some(data), None),
            Some(Err(error)) => (None, Some(error)),
            None => (None, None),
        };
        let (base, base_error) = decode(base_bytes);
        let (working, working_error) = decode(working_bytes);
        BlueprintComparison {
            base,
            working,
            base_error,
            working_error,
        }
    })
    .await
    .map_err(|error| error.to_string())
}

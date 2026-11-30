// Plugin archives stay opaque in the library. Only the trusted renderer receives validated assets.
use crate::store::{error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use rfd::FileDialog;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};
use tauri::{AppHandle, Manager, WebviewWindow};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const MAX: usize = 12 * 1024 * 1024;
const EXAMPLES: [&str; 3] = ["cat", "bird", "ember-fox"];
type Files = BTreeMap<String, Vec<u8>>;
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    api_version: u8,
    id: String,
    name: String,
    version: String,
    entry: String,
    model: String,
    preview: Option<String>,
}
#[derive(Serialize)]
pub struct Payload {
    script: String,
    model: String,
    preview: Option<String>,
}
#[derive(Serialize)]
pub struct Library {
    active: String,
    items: Vec<Item>,
}
#[derive(Serialize)]
struct Item {
    key: String,
    name: String,
    version: String,
}

fn filename(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}
fn image_pixels(bytes: &[u8]) -> Result<usize> {
    let size = imagesize::blob_size(bytes).map_err(error)?;
    size.width
        .checked_mul(size.height)
        .filter(|v| *v > 0 && *v <= 8 * 1024 * 1024)
        .ok_or("图片像素超过预算".into())
}
fn validate(files: &Files) -> Result<Manifest> {
    let manifest = files.get("manifest.json").ok_or("缺少 manifest.json")?;
    if manifest.len() > 16384 {
        return Err("清单过大".into());
    }
    let m: Manifest = serde_json::from_slice(manifest).map_err(error)?;
    if m.api_version != 1
        || !filename(&m.id)
        || !filename(&m.version)
        || m.name.trim().is_empty()
        || m.name.chars().count() > 80
    {
        return Err("插件标识、名称、版本或接口版本无效".into());
    }
    if !filename(&m.entry)
        || !m.entry.ends_with(".js")
        || !filename(&m.model)
        || !m.model.ends_with(".glb")
    {
        return Err("入口须为包内 JS，模型须为包内 GLB".into());
    }
    for k in files.keys() {
        if !["manifest.json", "scene.d.ts", &m.entry, &m.model].contains(&k.as_str())
            && Some(k) != m.preview.as_ref()
        {
            return Err(format!("包中存在未声明文件：{k}"));
        }
    }
    let js = files.get(&m.entry).ok_or("缺少脚本")?;
    if js.is_empty() || js.len() > 256 * 1024 || std::str::from_utf8(js).is_err() {
        return Err("脚本须为 256 KiB 以内的 UTF-8 文本".into());
    }
    if let Some(name) = &m.preview {
        let png = files.get(name).ok_or("缺少预览图")?;
        if !filename(name)
            || !name.ends_with(".png")
            || png.len() > 512 * 1024
            || !png.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            return Err("预览图须为包内 PNG".into());
        }
        image_pixels(png)?;
    }
    let glb = files.get(&m.model).ok_or("缺少模型")?;
    validate_glb(glb)?;
    Ok(m)
}
fn validate_glb(b: &[u8]) -> Result<()> {
    if b.len() < 20
        || &b[..4] != b"glTF"
        || &b[4..8] != 2u32.to_le_bytes().as_slice()
        || &b[16..20] != b"JSON"
    {
        return Err("模型不是 GLB 2.0".into());
    }
    let word = |i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
    let len = word(12);
    if word(8) != b.len() || len > b.len() - 20 || len > 2 * 1024 * 1024 {
        return Err("GLB 长度无效".into());
    }
    let g: serde_json::Value = serde_json::from_slice(&b[20..20 + len]).map_err(error)?;
    if g["asset"]["version"] != "2.0" || g["scenes"].as_array().is_none_or(Vec::is_empty) {
        return Err("模型缺少 glTF 2.0 场景".into());
    }
    for k in ["buffers", "images"] {
        if g[k]
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| v.get("uri").is_some())
        {
            return Err("模型素材须内嵌在 GLB 中".into());
        }
    }
    for (k, max) in [
        ("nodes", 512),
        ("meshes", 256),
        ("images", 32),
        ("animations", 64),
        ("accessors", 4096),
    ] {
        if g[k].as_array().is_some_and(|v| v.len() > max) {
            return Err(format!("模型 {k} 超过 v1 预算"));
        }
    }
    if let Some(images) = g["images"].as_array().filter(|v| !v.is_empty()) {
        let start = 20 + len;
        let chunk = b.get(start + 8..).ok_or("缺少 GLB 内嵌材质")?;
        if &b[start + 4..start + 8] != b"BIN\0" || word(start) != chunk.len() {
            return Err("模型二进制块无效".into());
        }
        let mut total_pixels = 0;
        for image in images {
            let idx = image["bufferView"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("纹理须内嵌")?;
            let view = &g["bufferViews"][idx];
            let offset =
                usize::try_from(view["byteOffset"].as_u64().unwrap_or(0)).map_err(error)?;
            let length = view["byteLength"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("纹理长度无效")?;
            let bytes = offset
                .checked_add(length)
                .and_then(|end| chunk.get(offset..end))
                .ok_or("纹理范围无效")?;
            total_pixels += image_pixels(bytes)?;
        }
        if total_pixels > 16 * 1024 * 1024 {
            return Err("模型纹理总像素超过预算".into());
        }
    }
    // A glTF node has at most one parent. Walk the forest before handing it to the renderer.
    let nodes = g["nodes"].as_array().ok_or("模型缺少节点")?;
    let mut attached = vec![false; nodes.len()];
    let mut edges = vec![Vec::new(); nodes.len()];
    for (index, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            let child = child
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .ok_or("无效的子节点")?;
            let used = attached.get_mut(child).ok_or("子节点超出范围")?;
            if *used {
                return Err("模型节点有多个父节点".into());
            }
            *used = true;
            edges[index].push(child);
        }
    }
    let mut pending: Vec<_> = (0..nodes.len()).filter(|i| !attached[*i]).collect();
    let mut visited = 0;
    while let Some(i) = pending.pop() {
        visited += 1;
        pending.extend(edges[i].iter().copied());
    }
    if visited != nodes.len() {
        return Err("模型节点含有循环".into());
    }
    if g["accessors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v["count"].as_u64().unwrap_or(u64::MAX))
        .try_fold(0u64, |sum, v| sum.checked_add(v))
        .is_none_or(|sum| sum > 4_000_000)
    {
        return Err("模型顶点或动画数据过大".into());
    }
    Ok(())
}
fn unpack(bytes: &[u8]) -> Result<Files> {
    if bytes.len() > MAX {
        return Err("插件包超过 12 MiB".into());
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(error)?;
    if archive.len() > 5 {
        return Err("插件包文件太多".into());
    }
    let mut files = Files::new();
    let mut left = MAX;
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(error)?;
        let name = file.name().to_owned();
        if !filename(&name)
            || files.contains_key(&name)
            || file.size() > left as u64
            || file.is_symlink()
        {
            return Err("插件路径或大小无效".into());
        }
        let mut data = Vec::new();
        file.take(left as u64 + 1)
            .read_to_end(&mut data)
            .map_err(error)?;
        left = left.checked_sub(data.len()).ok_or("解压后超过大小限制")?;
        files.insert(name, data);
    }
    validate(&files)?;
    Ok(files)
}
fn pack(files: &Files) -> Result<Vec<u8>> {
    validate(files)?;
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        z.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .map_err(error)?;
        z.write_all(data).map_err(error)?;
    }
    Ok(z.finish().map_err(error)?.into_inner())
}
fn example(key: &str) -> Option<Files> {
    macro_rules! asset {
        ($file:literal) => {
            match key {
                "cat" => include_bytes!(concat!("../../examples/scenes/cat/", $file)).as_slice(),
                "bird" => include_bytes!(concat!("../../examples/scenes/bird/", $file)).as_slice(),
                "ember-fox" => {
                    include_bytes!(concat!("../../examples/scenes/ember-fox/", $file)).as_slice()
                }
                _ => return None,
            }
        };
    }
    Some(
        [
            ("manifest.json", asset!("manifest.json")),
            ("character.glb", asset!("character.glb")),
            ("preview.png", asset!("preview.png")),
            ("scene.js", asset!("scene.js")),
            (
                "scene.d.ts",
                include_bytes!("../../examples/scenes/scene.d.ts").as_slice(),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.to_vec()))
        .collect(),
    )
}
fn library_db(app: &AppHandle) -> Result<Connection> {
    let db = Connection::open(
        app.path()
            .app_data_dir()
            .map_err(error)?
            .join("scenes.sqlite3"),
    )
    .map_err(error)?;
    db.busy_timeout(std::time::Duration::from_secs(3))
        .map_err(error)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS packages (key INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL, version TEXT NOT NULL, archive BLOB NOT NULL UNIQUE);
        CREATE TABLE IF NOT EXISTS selection (slot INTEGER PRIMARY KEY CHECK(slot=1), active TEXT NOT NULL);").map_err(error)?;
    Ok(db)
}
pub fn active(app: &AppHandle) -> Result<String> {
    library_db(app)?
        .query_row(
            "SELECT COALESCE((SELECT active FROM selection WHERE slot=1),'')",
            [],
            |r| r.get(0),
        )
        .map_err(error)
}
fn archive(db: &Connection, key: &str) -> Result<Vec<u8>> {
    if let Some(f) = example(key) {
        return pack(&f);
    }
    db.query_row("SELECT archive FROM packages WHERE key=?", [key], |r| {
        r.get(0)
    })
    .map_err(error)
}
fn data(app: &AppHandle, key: &str) -> Result<Files> {
    if let Some(f) = example(key) {
        return Ok(f);
    }
    unpack(&archive(&library_db(app)?, key)?)
}
fn settings(w: &WebviewWindow) -> Result<()> {
    if w.label() == "settings" {
        Ok(())
    } else {
        Err("请从设置窗口操作".into())
    }
}
#[tauri::command]
pub fn scene_library(window: WebviewWindow) -> Result<Library> {
    settings(&window)?;
    let db = library_db(window.app_handle())?;
    let mut items = Vec::new();
    for key in EXAMPLES {
        let m = validate(&example(key).unwrap())?;
        items.push(Item {
            key: key.into(),
            name: m.name,
            version: m.version,
        });
    }
    let mut q = db
        .prepare("SELECT key,name,version FROM packages ORDER BY key DESC")
        .map_err(error)?;
    for row in q
        .query_map([], |r| {
            Ok(Item {
                key: r.get::<_, i64>(0)?.to_string(),
                name: r.get(1)?,
                version: r.get(2)?,
            })
        })
        .map_err(error)?
    {
        items.push(row.map_err(error)?);
    }
    Ok(Library {
        active: active(window.app_handle())?,
        items,
    })
}
#[tauri::command]
pub async fn scene_payload(window: WebviewWindow, key: String) -> Result<Payload> {
    if window.label() != "settings" && !window.label().starts_with("stage-") {
        return Err("无效的场景窗口".into());
    }
    let mut f = data(window.app_handle(), &key)?;
    let m = validate(&f)?;
    Ok(Payload {
        script: String::from_utf8(f.remove(&m.entry).unwrap()).map_err(error)?,
        model: STANDARD.encode(&f[&m.model]),
        preview: m.preview.map(|k| STANDARD.encode(&f[&k])),
    })
}
fn limited_read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(error)?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("文件类型或大小无效".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .map_err(error)?
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .map_err(error)?;
    if data.len() > max {
        return Err("文件过大".into());
    }
    Ok(data)
}
fn folder_files(path: &Path) -> Result<Files> {
    let manifest = limited_read(&path.join("manifest.json"), 16384)?;
    let m: Manifest = serde_json::from_slice(&manifest).map_err(error)?;
    let mut files = Files::from([("manifest.json".into(), manifest)]);
    let mut left = MAX - files["manifest.json"].len();
    for name in [Some(m.entry), Some(m.model), m.preview]
        .into_iter()
        .flatten()
    {
        if !filename(&name) {
            return Err("非法素材名称".into());
        }
        let data = limited_read(&path.join(&name), left)?;
        left -= data.len();
        files.insert(name, data);
    }
    files.insert(
        "scene.d.ts".into(),
        include_bytes!("../../examples/scenes/scene.d.ts").to_vec(),
    );
    Ok(files)
}
fn install(db: &Connection, bytes: &[u8]) -> Result<String> {
    let files = unpack(bytes)?;
    let m = validate(&files)?;
    db.execute(
        "INSERT OR IGNORE INTO packages(name,version,archive) VALUES(?,?,?)",
        params![m.name, m.version, bytes],
    )
    .map_err(error)?;
    db.query_row("SELECT key FROM packages WHERE archive=?", [bytes], |r| {
        r.get::<_, i64>(0)
    })
    .map(|k| k.to_string())
    .map_err(error)
}
#[tauri::command]
pub async fn scene_manage(
    window: WebviewWindow,
    operation: String,
    key: String,
) -> Result<Option<String>> {
    settings(&window)?;
    tauri::async_runtime::spawn_blocking(move || manage(&window, &operation, &key))
        .await
        .map_err(error)?
}
fn manage(window: &WebviewWindow, op: &str, key: &str) -> Result<Option<String>> {
    let mut db = library_db(window.app_handle())?;
    let picker = FileDialog::new().set_parent(window);
    match op {
        "enable" => {
            if !key.is_empty() {
                data(window.app_handle(), key)?;
            }
            db.execute("INSERT OR REPLACE INTO selection VALUES(1,?)", [key])
                .map_err(error)?;
        }
        "remove" => {
            let tx = db.transaction().map_err(error)?;
            tx.execute("DELETE FROM packages WHERE key=?", [key])
                .map_err(error)?;
            tx.execute("DELETE FROM selection WHERE active=?", [key])
                .map_err(error)?;
            tx.commit().map_err(error)?;
        }
        "import" | "reload" => {
            let bytes = if op == "import" {
                let Some(path) = picker
                    .set_title("导入提醒场景")
                    .add_filter("场景 ZIP", &["zip"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                limited_read(&path, MAX)?
            } else {
                let Some(path) = picker.set_title("重新加载场景文件夹").pick_folder()
                else {
                    return Ok(None);
                };
                pack(&folder_files(&path)?)?
            };
            return install(&db, &bytes).map(Some);
        }
        "export" => {
            let bytes = archive(&db, key)?;
            let Some(path) = picker
                .set_title("导出提醒场景")
                .add_filter("场景 ZIP", &["zip"])
                .set_file_name("mytip-scene.zip")
                .save_file()
            else {
                return Ok(None);
            };
            let mut tmp =
                tempfile::NamedTempFile::new_in(path.parent().ok_or("无效目录")?).map_err(error)?;
            tmp.write_all(&bytes).map_err(error)?;
            tmp.persist(path).map_err(error)?;
        }
        "create" => {
            let files = example(key).unwrap_or_else(|| example("cat").unwrap());
            let Some(parent) = picker.set_title("选择示例项目的上级目录").pick_folder()
            else {
                return Ok(None);
            };
            let draft = tempfile::Builder::new()
                .prefix("mytip-scene-")
                .tempdir_in(parent)
                .map_err(error)?;
            for (name, bytes) in files {
                fs::write(draft.path().join(name), bytes).map_err(error)?;
            }
            fs::write(
                draft.path().join("创作指南.md"),
                include_bytes!("../../docs/scene-plugins.md"),
            )
            .map_err(error)?;
            return Ok(Some(draft.keep().display().to_string()));
        }
        _ => return Err("未知插件操作".into()),
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn examples_round_trip() {
        for key in EXAMPLES {
            let f = example(key).unwrap();
            assert_eq!(unpack(&pack(&f).unwrap()).unwrap(), f);
        }
    }
    #[test]
    fn invalid_update_preserves_library() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE packages(key INTEGER PRIMARY KEY,name,version,archive UNIQUE)",
        )
        .unwrap();
        let bytes = pack(&example("cat").unwrap()).unwrap();
        let key = install(&db, &bytes).unwrap();
        assert_eq!(key, install(&db, &bytes).unwrap());
        assert!(install(&db, b"corrupt").is_err());
        assert_eq!(archive(&db, &key).unwrap(), bytes);
    }
    #[test]
    fn rejects_external_assets_and_new_api() {
        let mut f = example("cat").unwrap();
        let m: serde_json::Value = serde_json::from_slice(&f["manifest.json"]).unwrap();
        for (key, value) in [
            ("model", serde_json::json!("../cat.glb")),
            ("apiVersion", serde_json::json!(2)),
        ] {
            let mut v = m.clone();
            v[key] = value;
            f.insert("manifest.json".into(), serde_json::to_vec(&v).unwrap());
            assert!(validate(&f).is_err());
        }
    }
    #[test]
    fn archive_paths_and_expansion_are_checked_before_installation() {
        for (name, length) in [("../outside.js", 1), ("large.glb", MAX + 1)] {
            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            zip.write_all(&vec![0; length]).unwrap();
            let data = zip.finish().unwrap().into_inner();
            assert!(data.len() < MAX);
            assert!(unpack(&data).unwrap_err().contains("路径或大小"));
        }
    }

    #[test]
    fn invalid_models_never_replace_an_installed_scene() {
        let mut files = example("bird").unwrap();
        files.remove("character.glb");
        assert!(validate(&files).err().unwrap().contains("缺少模型"));
        files.insert("character.glb".into(), b"invalid".to_vec());
        assert!(validate(&files).err().unwrap().contains("GLB"));
    }
}

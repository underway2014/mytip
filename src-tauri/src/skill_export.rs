use crate::store::{error, Result};
use std::{io::Write, path::Path};
use tauri::WebviewWindow;
use zip::{write::SimpleFileOptions, ZipWriter};

fn write_archive(destination: &Path, executable: &Path) -> Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(destination.parent().ok_or("无效目录")?).map_err(error)?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    zip.start_file("mytip-reminders/SKILL.md", SimpleFileOptions::default())
        .map_err(error)?;
    zip.write_all(include_bytes!("../../skills/mytip-reminders/SKILL.md"))
        .map_err(error)?;
    let path = serde_json::to_string(executable).map_err(error)?;
    writeln!(
        zip,
        "\n本机 MyTip 可执行文件路径（JSON 字符串）：\n\n```json\n{path}\n```"
    )
    .map_err(error)?;
    zip.finish().map_err(error)?;
    temp.persist(destination).map_err(error)?;
    Ok(())
}

#[tauri::command]
pub async fn export_reminder_skill(window: WebviewWindow) -> Result<Option<String>> {
    if window.label() != "settings" {
        return Err("请从设置窗口操作".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("导出 AI Skill")
            .add_filter("Skill ZIP", &["zip"])
            .set_file_name("mytip-reminders.zip")
            .save_file()
        else {
            return Ok(None);
        };
        write_archive(&path, &std::env::current_exe().map_err(error)?)?;
        Ok(Some(path.display().to_string()))
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn zip_contains_installable_skill_with_local_binary_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mytip-reminders.zip");
        let binary = dir.path().join("安装 目录").join("mytip");
        write_archive(&path, &binary).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        assert_eq!(archive.len(), 1);
        let mut skill = String::new();
        archive
            .by_name("mytip-reminders/SKILL.md")
            .unwrap()
            .read_to_string(&mut skill)
            .unwrap();
        assert!(skill.starts_with("---\nname: mytip-reminders\n"));
        assert!(skill.contains(&serde_json::to_string(&binary).unwrap()));
    }
}

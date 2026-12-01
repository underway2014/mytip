use crate::store::Result;
use reqwest::{Client, StatusCode};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{Emitter, Manager, WebviewWindow};

const ORIGIN: &str = "https://mytip.oss-cn-beijing.aliyuncs.com";
const MANIFEST: &str = "lastest.json";
const MAX_MANIFEST: usize = 64 * 1024;

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(rename = "minSupportedVersion", default)]
    minimum: Option<String>,
    #[serde(default)]
    notes: String,
    files: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    required: bool,
    min_supported_version: Option<String>,
    version: String,
    notes: String,
}

#[derive(Default)]
pub struct UpdatePolicy {
    checks: tauri::async_runtime::Mutex<()>,
    required: AtomicBool,
}

impl UpdatePolicy {
    pub fn allow_change(&self, action: &crate::store::Change) -> Result<()> {
        use crate::store::Change::{Create, Edit, Reschedule};
        if self.required.load(Ordering::Acquire)
            && matches!(action, Create { .. } | Edit { .. } | Reschedule { .. })
        {
            return Err("当前版本已停止支持，请更新后再新增或编辑提醒。".into());
        }
        Ok(())
    }
}

fn stable_version(input: &str) -> Result<Version> {
    Version::parse(input)
        .ok()
        .filter(|v| v.pre.is_empty() && v.build.is_empty())
        .ok_or_else(|| "更新清单中的版本号无效。".into())
}

fn installer(version: &Version) -> Result<String> {
    let suffix = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "x64-setup.exe",
        ("macos", "x86_64" | "aarch64") => "universal.dmg",
        ("linux", "x86_64") => "amd64.deb",
        _ => return Err("当前平台暂无安装包。".into()),
    };
    Ok(format!("MyTip_{version}_{suffix}"))
}

fn available(manifest: Manifest, current: &Version) -> Result<Option<Update>> {
    let version = stable_version(&manifest.version)?;
    let minimum = manifest
        .minimum
        .as_deref()
        .map(stable_version)
        .transpose()?;
    if minimum.as_ref().is_some_and(|v| v > &version) {
        return Err("更新清单中的最低支持版本高于可下载版本。".into());
    }
    if version <= *current {
        return Ok(None);
    }
    if !manifest.files.contains(&installer(&version)?) {
        return Err(format!("版本 {version} 尚未发布当前平台的安装包。"));
    }
    Ok(Some(Update {
        required: minimum.as_ref().is_some_and(|v| current < v),
        min_supported_version: manifest.minimum,
        version: manifest.version,
        notes: manifest.notes,
    }))
}

#[tauri::command]
pub async fn check_update(window: WebviewWindow) -> Result<Option<Update>> {
    if !matches!(window.label(), "main" | "settings") {
        return Err("请从设置窗口检查更新。".into());
    }
    let policy = window.state::<UpdatePolicy>();
    let _check = policy.checks.lock().await;
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法初始化更新连接。")?;
    let mut response = client
        .get(format!("{ORIGIN}/{MANIFEST}"))
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .map_err(|_| "无法连接更新源，请检查网络后重试。")?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err("更新清单尚未发布，请稍后再试。".into());
    }
    if !response.status().is_success() {
        return Err(format!("更新源返回 {}，请稍后重试。", response.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "更新清单下载中断，请重试。")?
    {
        if body.len() + chunk.len() > MAX_MANIFEST {
            return Err("更新清单过大。".into());
        }
        body.extend_from_slice(&chunk);
    }
    let manifest = serde_json::from_slice(&body).map_err(|_| "更新清单格式有误。")?;
    let update = available(manifest, &window.app_handle().package_info().version)?;
    policy.required.store(
        update.as_ref().is_some_and(|u| u.required),
        Ordering::Release,
    );
    window
        .emit_to("main", "update-checked", &update)
        .map_err(crate::store::error)?;
    Ok(update)
}

#[tauri::command]
pub async fn open_update_download(window: WebviewWindow, version: String) -> Result<()> {
    if !matches!(window.label(), "main" | "settings") {
        return Err("请从设置窗口下载安装包。".into());
    }
    let version = stable_version(&version)?;
    if version <= window.app_handle().package_info().version {
        return Err("请选择高于当前版本的安装包。".into());
    }
    let url = format!("{ORIGIN}/{}", installer(&version)?);
    tauri::async_runtime::spawn_blocking(move || open::that(url))
        .await
        .map_err(|_| "无法打开下载链接。")?
        .map_err(|_| "无法打开默认浏览器，请检查系统设置后重试。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn manifest(version: &str, files: Vec<String>) -> Manifest {
        Manifest {
            minimum: None,
            version: version.into(),
            notes: "改进提醒".into(),
            files,
        }
    }

    #[test]
    fn minimum_version_controls_editing_only_below_the_threshold() {
        let latest = Version::new(0, 8, 10);
        let check = |current: Version, minimum: &str| {
            let mut m = manifest("0.8.10", vec![installer(&latest).unwrap()]);
            m.minimum = Some(minimum.into());
            available(m, &current)
        };
        assert!(
            check(Version::new(0, 8, 5), "0.8.6")
                .unwrap()
                .unwrap()
                .required
        );
        assert!(
            !check(Version::new(0, 8, 6), "0.8.6")
                .unwrap()
                .unwrap()
                .required
        );
        assert!(check(latest.clone(), "0.8.6").unwrap().is_none());
        assert!(check(latest.clone(), "0.9.0").is_err());
        let legacy: Manifest = serde_json::from_str(r#"{"version":"0.8.10","files":[]}"#).unwrap();
        assert!(legacy.minimum.is_none());
    }

    #[test]
    fn offers_only_newer_stable_releases_with_matching_installer() {
        let current = Version::new(0, 8, 5);
        let name = installer(&Version::new(0, 8, 10)).unwrap();
        let update = available(manifest("0.8.10", vec![name]), &current)
            .unwrap()
            .unwrap();
        assert_eq!(update.version, "0.8.10");
        assert_eq!(update.notes, "改进提醒");
        for previous in ["0.8.4", "0.8.5"] {
            assert!(available(manifest(previous, vec![]), &current)
                .unwrap()
                .is_none());
        }
        assert!(available(
            manifest("0.8.10", vec!["https://other.example/setup.exe".into()]),
            &current
        )
        .is_err());
        for invalid in ["../0.9.0", "1.0.0-beta.1", "1.0.0+build"] {
            assert!(stable_version(invalid).is_err());
        }
    }
}

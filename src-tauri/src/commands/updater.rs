use tauri_plugin_updater::UpdaterExt;

#[derive(serde::Serialize, serde::Deserialize, specta::Type)]
pub struct UpdateInfoDto {
    pub version: String,
    pub notes: Option<String>,
}

fn updater_error(err: impl std::fmt::Display) -> String {
    format!("更新服务不可用：{err}")
}

#[tauri::command]
#[specta::specta]
pub async fn check_for_update(app: tauri::AppHandle) -> Result<Option<UpdateInfoDto>, String> {
    let updater = app.updater().map_err(updater_error)?;
    let update = updater.check().await.map_err(updater_error)?;
    Ok(update.map(|u| UpdateInfoDto {
        version: u.version,
        notes: u.body,
    }))
}

#[tauri::command]
#[specta::specta]
pub async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(updater_error)?;
    let Some(update) = updater.check().await.map_err(updater_error)? else {
        return Err("当前已是最新版本".to_string());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("更新安装失败：{e}"))?;
    app.restart();
}

use crate::error::AppError;
use crate::store::{Storable, Store};
use chrono::{DateTime, Utc};
use rusqlite::{params, Result as RusqliteResult};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::{open_path, open_url};

const QUICKLINKS_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS quicklinks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    link TEXT NOT NULL,
    application TEXT,
    icon TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
)";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Quicklink {
    id: i64,
    name: String,
    link: String,
    application: Option<String>,
    icon: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl Storable for Quicklink {
    fn from_row(row: &rusqlite::Row) -> RusqliteResult<Self> {
        let created_at_ts: i64 = row.get(5)?;
        let updated_at_ts: i64 = row.get(6)?;
        Ok(Quicklink {
            id: row.get(0)?,
            name: row.get(1)?,
            link: row.get(2)?,
            application: row.get(3)?,
            icon: row.get(4)?,
            created_at: DateTime::from_timestamp(created_at_ts, 0).unwrap_or_default(),
            updated_at: DateTime::from_timestamp(updated_at_ts, 0).unwrap_or_default(),
        })
    }
}

pub struct QuicklinkManager {
    store: Store,
}

impl QuicklinkManager {
    pub fn new(app_handle: &AppHandle) -> Result<Self, AppError> {
        let store = Store::new(app_handle, "quicklinks.sqlite")?;
        store.init_table(QUICKLINKS_SCHEMA)?;
        Ok(Self { store })
    }

    fn create_quicklink(
        &self,
        name: String,
        link: String,
        application: Option<String>,
        icon: Option<String>,
    ) -> Result<i64, AppError> {
        validate_quicklink_input(&name, &link)?;
        let now = Utc::now().timestamp();
        self.store.execute(
            "INSERT INTO quicklinks (name, link, application, icon, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![name, link, application, icon, now, now],
        )?;
        Ok(self.store.last_insert_rowid())
    }

    pub fn list_quicklinks(&self) -> Result<Vec<Quicklink>, AppError> {
        self.store.query(
            "SELECT id, name, link, application, icon, created_at, updated_at FROM quicklinks ORDER BY name ASC",
            [],
        )
    }

    fn update_quicklink(
        &self,
        id: i64,
        name: String,
        link: String,
        application: Option<String>,
        icon: Option<String>,
    ) -> Result<(), AppError> {
        validate_quicklink_input(&name, &link)?;
        let now = Utc::now().timestamp();
        self.store.execute(
            "UPDATE quicklinks SET name = ?, link = ?, application = ?, icon = ?, updated_at = ?
             WHERE id = ?",
            params![name, link, application, icon, now, id],
        )?;
        Ok(())
    }

    fn delete_quicklink(&self, id: i64) -> Result<(), AppError> {
        self.store
            .execute("DELETE FROM quicklinks WHERE id = ?", params![id])?;
        Ok(())
    }
}

fn validate_quicklink_input(name: &str, link: &str) -> Result<(), AppError> {
    if name.trim().is_empty() {
        return Err(AppError::Validation("Name cannot be empty".to_string()));
    }
    if link.trim().is_empty() {
        return Err(AppError::Validation("Link cannot be empty".to_string()));
    }
    Ok(())
}

#[tauri::command]
pub fn create_quicklink(
    app: AppHandle,
    name: String,
    link: String,
    application: Option<String>,
    icon: Option<String>,
) -> Result<i64, String> {
    app.state::<QuicklinkManager>()
        .create_quicklink(name, link, application, icon)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_quicklinks(app: AppHandle) -> Result<Vec<Quicklink>, String> {
    app.state::<QuicklinkManager>()
        .list_quicklinks()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_quicklink(
    app: AppHandle,
    id: i64,
    name: String,
    link: String,
    application: Option<String>,
    icon: Option<String>,
) -> Result<(), String> {
    app.state::<QuicklinkManager>()
        .update_quicklink(id, name, link, application, icon)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_quicklink(app: AppHandle, id: i64) -> Result<(), String> {
    app.state::<QuicklinkManager>()
        .delete_quicklink(id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn execute_quicklink(
    app: AppHandle,
    link: String,
    application: Option<String>,
) -> Result<(), String> {
    if let Some(value) = application {
        if value.starts_with("desktop:") {
            return crate::launch_app(value, Some(link)).await;
        }
        // Old quicklinks stored Exec verbatim. Upgrade by exact, unique match only.
        let apps = crate::cache::AppCache::get_apps(&app).map_err(|e| e.to_string())?;
        let mut matches = apps.iter().filter(|app| app.exec == value);
        if let Some(found) = matches.next() {
            if matches.next().is_some() {
                return Err(
                    "Several applications match. Edit the quicklink and choose one.".into(),
                );
            }
            return crate::launch_app(found.id.clone(), Some(link)).await;
        }
        open_path(link, Some(value)).map_err(|e| e.to_string())
    } else if link.starts_with("http://") || link.starts_with("https://") {
        open_url(link, None::<String>).map_err(|e| e.to_string())
    } else {
        open_path(link, None::<String>).map_err(|e| e.to_string())
    }
}

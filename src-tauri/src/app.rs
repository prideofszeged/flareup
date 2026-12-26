use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct App {
    // Namespace desktop IDs so they cannot collide with plugin paths or quicklinks.
    pub id: String,
    pub desktop_file: PathBuf,
    pub source: String,
    pub name: String,
    pub comment: Option<String>,
    pub exec: String,
    pub icon_path: Option<String>,
}

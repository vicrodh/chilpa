//! What the Tags page is read with, off the window's thread.

use super::ids_of;
use crate::Reader;
use serde_json::json;

impl Reader {
    /// The cloud for the picked tags and the occasion lists
    /// (`chilpa_tag_ideas::cloud`), or `{"error"}`.
    pub fn tags_cloud_json(&self, picked_json: &str) -> String {
        chilpa_tag_ideas::cloud(&self.lib, &ids_of(picked_json)).unwrap_or_else(|error| json!({"error": error.to_string()})).to_string()
    }
}

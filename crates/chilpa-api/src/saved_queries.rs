//! The saved queries of the Library, for the window (`chilpa_saved_queries`).
use crate::Chilpa;
pub use chilpa_saved_queries::catalog::*;

impl Chilpa {
    pub fn saved_queries(&self) -> Result<Catalog, String> { list() }
    pub fn save_query(&mut self, name: &str, text: &str) -> Result<Catalog, String> { save(name, text) }
    pub fn rename_query(&mut self, id: &str, name: &str) -> Result<Catalog, String> { rename(id, name) }
    pub fn remove_query(&mut self, id: &str) -> Result<Catalog, String> { remove(id) }
    pub fn saved_query(&self, id: &str) -> Result<String, String> { expression(id) }
}

#[cfg(test)]
mod tests;

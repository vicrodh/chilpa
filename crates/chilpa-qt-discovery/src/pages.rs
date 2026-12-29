//! The pages of a long list a window holds, the least recently read leaving
//! first. When the library changes, what was read stays to be drawn until
//! each page is read again.
use std::collections::VecDeque;

pub const PAGE: usize = 60;
const HELD: usize = 8;

struct Page { at: usize, rows: Vec<String>, old: bool }

#[derive(Default)]
pub struct Pages(VecDeque<Page>);
impl Pages {
    pub fn clear(&mut self) { self.0.clear(); }
    pub fn row(&self, index: usize) -> Option<&str> {
        self.0.iter().find(|page| page.at == index / PAGE)?.rows.get(index % PAGE).map(String::as_str)
    }
    /// Whether the page is held and says what the library says now.
    pub fn has(&self, at: usize) -> bool { self.0.iter().any(|page| page.at == at && !page.old) }
    /// Every page has to be read again.
    pub fn age(&mut self) { for page in &mut self.0 { page.old = true; } }
    pub fn put(&mut self, at: usize, rows: Vec<String>) {
        self.0.retain(|page| page.at != at);
        if self.0.len() == HELD { self.0.pop_front(); }
        self.0.push_back(Page { at, rows, old: false });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_read_is_drawn_until_its_page_is_read_again() {
        let mut pages = Pages::default();
        for at in 0..3 { pages.put(at, vec![format!("old {at}")]); }
        pages.age();
        pages.put(0, vec!["new 0".into()]);
        assert_eq!((pages.row(0), pages.row(PAGE * 2)), (Some("new 0"), Some("old 2")));
        assert!(pages.has(0) && !pages.has(2), "the old one is still asked for");
        pages.put(2, Vec::new());
        assert_eq!(pages.row(PAGE * 2), None);
        for at in 3..20 { pages.put(at, Vec::new()); }
        assert_eq!(pages.0.len(), HELD);
    }
}

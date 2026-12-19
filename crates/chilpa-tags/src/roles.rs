//! The classical roles a file credits: who conducts, which orchestra,
//! ensemble or choir plays, and a named soloist. A file says them in
//! `CONDUCTOR` and in `PERFORMER` as "Name (role)", the form Picard writes.
//! A role this reader does not know, an instrument for one, is left out:
//! the album page shows the roles of a performance, not a session's lineup.

use lofty::tag::{ItemKey, Tag};

/// A role the library keeps for a track, with the name that holds it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RoleCredit {
    /// `conductor`, `orchestra`, `ensemble`, `choir` or `soloist`.
    pub role: &'static str,
    pub name: String,
}

/// The role a parenthesized word names, in the keys the library keeps.
pub fn role_of(word: &str) -> Option<&'static str> {
    match word.trim().to_lowercase().as_str() {
        "conductor" | "chief conductor" => Some("conductor"),
        "orchestra" | "chamber orchestra" | "symphony orchestra" => Some("orchestra"),
        "ensemble" | "vocal ensemble" | "chamber ensemble" => Some("ensemble"),
        "choir" | "chorus" | "choir vocals" => Some("choir"),
        "soloist" | "solo" => Some("soloist"),
        _ => None,
    }
}

/// "Name (role)" taken apart; `None` when no known role stands in the
/// last parentheses.
fn performer(value: &str) -> Option<RoleCredit> {
    let value = value.trim().strip_suffix(')')?;
    let (name, word) = value.rsplit_once('(')?;
    let (name, role) = (name.trim(), role_of(word)?);
    (!name.is_empty()).then(|| RoleCredit { role, name: name.to_string() })
}

/// Every role a tag credits, in the order it names them, each person once
/// per role.
#[cfg(test)]
pub(crate) fn read(tag: &Tag) -> Vec<RoleCredit> {
    read_with_extras(tag, &crate::native::Extras::default())
}

/// Every role credited by either the generic tag or native container fields
/// (`ORCHESTRA`, `ENSEMBLE`, `CHOIR`, `CONDUCTOR`, `PERFORMER`).
pub(crate) fn read_with_extras(tag: &Tag, extras: &crate::native::Extras) -> Vec<RoleCredit> {
    let mut found: Vec<RoleCredit> = Vec::new();
    let mut push = |role: &'static str, name: &str| {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let credit = RoleCredit { role, name: name.to_string() };
        if !found.contains(&credit) {
            found.push(credit);
        }
    };
    for name in tag.get_strings(ItemKey::Conductor) {
        push("conductor", name);
    }
    for name in &extras.conductors {
        push("conductor", name);
    }
    for name in &extras.orchestras {
        push("orchestra", name);
    }
    for name in &extras.ensembles {
        push("ensemble", name);
    }
    for name in &extras.choirs {
        push("choir", name);
    }
    for credit in tag.get_strings(ItemKey::Performer).filter_map(performer) {
        if !found.contains(&credit) {
            found.push(credit);
        }
    }
    for credit in extras.performers.iter().filter_map(|v| performer(v)) {
        if !found.contains(&credit) {
            found.push(credit);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::tag::{ItemValue, TagItem, TagType};

    fn text(key: ItemKey, value: &str) -> TagItem { TagItem::new(key, ItemValue::Text(value.into())) }

    #[test]
    fn conductor_and_performer_roles_are_read_and_instruments_are_not() {
        let mut tag = Tag::new(TagType::VorbisComments);
        tag.push(text(ItemKey::Conductor, "Sir Georg Solti"));
        tag.push(text(ItemKey::Performer, "Wiener Philharmoniker (orchestra)"));
        tag.push(text(ItemKey::Performer, "Wiener Staatsopernchor (Choir)"));
        tag.push(text(ItemKey::Performer, "Someone (guitar)"));
        tag.push(text(ItemKey::Performer, "Sir Georg Solti (conductor)"));
        let found: Vec<_> = read(&tag).into_iter().map(|c| (c.role, c.name)).collect();
        assert_eq!(found, [
            ("conductor", "Sir Georg Solti".to_string()),
            ("orchestra", "Wiener Philharmoniker".to_string()),
            ("choir", "Wiener Staatsopernchor".to_string()),
        ]);
    }
}

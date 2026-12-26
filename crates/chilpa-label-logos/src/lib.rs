//! The logo of a record label, by its MusicBrainz identity: the one
//! fanart.tv has, through Chilpa's proxy, or a freely licensed one.
//!
//! The queue, its two workers and the answers kept are those of
//! `chilpa-portraits`; this says where to look and what a logo is drawn on.
//! What the listener chose instead, or took away, is `chosen`'s.
mod chosen;
mod ground;
pub use chosen::{Choice, Chosen, Refused};
pub use ground::grounded;

use chilpa_meta::{fanart, label::{self, Who}, portrait::{self, Portrait}, text::is_uuid, Net};
use chilpa_portraits::{Answer, Search};

/// The logo of the label `search` names. `records` gives records of that
/// label as (title, artist); it is asked only when several labels share the
/// name.
pub fn find(search: &Search, records: &dyn Fn() -> Vec<(String, String)>) -> (Option<Portrait>, Answer) {
    let net = Net::musicbrainz(search.http);
    let id = if is_uuid(search.id) { Ok(Who::Label(search.id.to_ascii_lowercase())) } else { label::identify(&net, search.name, records, search.stopped) };
    let id = match id {
        Ok(Who::Label(id)) => id,
        Ok(Who::Nobody) => return (None, Answer::Known),
        // A record added later may tell.
        Ok(Who::Unsettled) => return (None, Answer::Partial),
        Err(_) => return (None, Answer::Silent),
    };
    if (search.stopped)() { return (None, Answer::Silent); }
    let mut answer = Answer::Partial;
    if search.proxied {
        match fanart::logos(&Net::proxy(search.http), &id) {
            Ok(Some(logos)) => {
                if let Some(image) = logos.into_iter().next() {
                    return (Some(Portrait { page: format!("https://fanart.tv/label/{id}"), credit: "fanart.tv".into(), mbid: id, image, ..Default::default() }), Answer::Known);
                }
                answer = Answer::Known;
            }
            // A proxy that does not list logos yet.
            Ok(None) => {}
            Err(()) => answer = Answer::Silent,
        }
    }
    match portrait::logo(&net, &id, search.stopped) {
        Ok(Some(logo)) => (Some(logo), Answer::Known),
        Ok(None) => (None, answer),
        Err(_) => (None, Answer::Silent),
    }
}

#[cfg(test)]
mod tests;

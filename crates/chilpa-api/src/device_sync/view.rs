//! I prepare bounded presentation data without sending saved track keys to a frontend.
use super::{Root, Service};
use chilpa_i18n as i18n;
use serde_json::{json, Value};

/// A profile's folder as the window shows it: the folder's name on a player, its path on a card.
fn root_text(root: &Root) -> String {
    match root {
        Root::Mtp { folder } => folder.clone(),
        Root::Mounted { path } => path.display().to_string(),
    }
}

/// The profiles already saved on this storage, each with its folder as the form for this storage
/// takes it: a path for a folder chosen on this computer, a folder name on a player or a card. A
/// folder chosen by hand on a card is named without its folder: its place on the card is not known here.
fn managed(profiles: &[super::Profile], destination: &super::Destination) -> Vec<Value> {
    destination.profiles.iter().filter_map(|id| profiles.iter().find(|profile| profile.id == *id)).map(|profile| {
        let folder = match &profile.root {
            Root::Mounted { path } if destination.id == "mounted" => path.display().to_string(),
            Root::Mtp { folder } if destination.id != "mounted" => folder.clone(),
            _ => String::new(),
        };
        json!({"profile":profile.id,"name":profile.name,"folder":folder})
    }).collect()
}

impl Service {
    pub fn catalog_json(&self, query: &str) -> String {
        self.catalog_page_json(query, "all", 0)
    }
    pub fn catalog_page_json(&self, query: &str, kind: &str, page: usize) -> String {
        let kind = match kind { "playlists" => "playlists", "queries" => "queries", "tracks" => "tracks", "podcasts" => "podcasts", _ => "all" };
        let filter: String = query.chars().take(256).collect();
        let query = filter.to_lowercase();
        let options: Vec<_> = self
            .options()
            .iter()
            .filter(|row| match (&row.pick, kind) {
                (_, "all") | (super::Pick::Playlist { .. }, "playlists")
                | (super::Pick::Query { .. }, "queries") | (super::Pick::Tracks { .. }, "tracks") | (super::Pick::Episode { .. }, "podcasts") => true,
                _ => false,
            })
            .filter(|row| {
                query.is_empty()
                    || row.name.to_lowercase().contains(&query)
                    || row.description.to_lowercase().contains(&query)
            })
            .collect();
        let selection_pages = options.len().div_ceil(200).max(1);
        let selection_page = page.min(selection_pages - 1);
        let selection_total = options.len();
        let options: Vec<Value> = options.into_iter().skip(selection_page * 200).take(200)
            .map(|row| { let mut value = json!(row); value["kind"] = json!(row.pick.kind()); value })
            .collect();
        let profile = self.profile();
        let (picture, picture_version) = self.device_picture();
        let profiles: Vec<_> = self
            .profiles()
            .iter()
            .map(|p| {
                let destination = self.destinations().iter().find(|d| d.profiles.contains(&p.id));
                let detail = destination.filter(|d| d.id != "mounted").map(|d| format!("{} · {}", d.name, d.storage)).unwrap_or_default();
                let kind = super::service::device::device_kind(destination.map_or("", |d| d.id.as_str()), &p.root);
                json!({"id":p.id,"name":p.name,"connected":destination.is_some(),"detail":detail,"folder":root_text(&p.root),"kind":kind})
            })
            .collect();
        let destinations: Vec<_> = self.destinations().iter().map(|d| json!({
            "id":d.id,"name":format!("{} · {}",d.name,d.storage),
            "detail":if d.available.is_empty(){String::new()}else{i18n::t_args("{} available of {}", &[&d.available,&d.capacity])},"writable":d.writable,
            "kind":super::service::device::destination_kind(&d.id),
            "player":d.name,"storage":d.storage,"available":d.available,"capacity":d.capacity,
            "profile":d.profiles.first().cloned().unwrap_or_default(),
            "managed":managed(self.profiles(), d)
        })).collect();
        let folder = profile.map(|p| root_text(&p.root)).unwrap_or_default();
        let selected = self.options().iter().filter(|row| row.checked).count();
        json!({"profile_names":self.profiles().iter().map(|p|&p.name).collect::<Vec<_>>(),
            "profile_values":self.profiles().iter().map(|p|&p.id).collect::<Vec<_>>(),
            "profile_enabled":profiles.iter().map(|p|p["connected"].as_bool().unwrap_or(false)).collect::<Vec<_>>(),
            "destination_names":destinations.iter().map(|d|&d["name"]).collect::<Vec<_>>(),
            "destination_values":self.destinations().iter().map(|d|&d.id).collect::<Vec<_>>(),
            "destination_details":destinations.iter().map(|d|&d["detail"]).collect::<Vec<_>>(),
            "destination_enabled":self.destinations().iter().map(|d|d.writable).collect::<Vec<_>>(),
            "profiles":profiles,"destinations":destinations,"options":options,"profile_folder":folder,"filter":filter,
            "has_profiles":!profiles.is_empty(),"loaded":self.view_loaded(),"has_connected":self.destinations().iter().any(|d|d.id!="mounted"),
            "selection_kind":kind,"selection_page":selection_page,"selection_pages":selection_pages,"selection_total":selection_total,
            "selected":i18n::tf("{} selection","{} selections",selected as i64,&[&selected.to_string()]),
            "storage_detail":destinations.iter().zip(self.destinations()).find(|(_,d)|d.id==self.status().destination).map(|(row,_)|&row["detail"]),
            "can_review":self.selected_storage_matches(),
            // With no storage to sync to, a sandbox that hides the cards says how to reach one.
            "storage_notice":Some(self.storage_notice()).filter(|notice| !notice.is_empty() || self.selected_storage_matches())
                .unwrap_or_else(crate::sandbox::removable_media_notice),
            "removable_notice":crate::sandbox::removable_media_notice(),
            "device_kind":self.device_kind(),"device_picture":picture,"device_picture_version":picture_version,"device_picture_error":self.picture_error(),
            "change_count":self.change_count(),"change_shown":self.shown_changes(),"page_count":self.shown_count().div_ceil(200).max(1)}).to_string()
    }
    pub fn status_json(&self) -> String {
        let status = self.status();
        let mut value = serde_json::to_value(status).unwrap_or(Value::Null);
        let recovery = status.error.as_ref().is_some_and(|error| error.recovery);
        let label = match status.phase.as_str() {
            "discovering" | "reconnecting" => i18n::mark("Looking for players…"),
            "loading" => i18n::mark("Loading device profiles…"),
            "pairing" => i18n::mark("Adding storage…"),
            "forgetting" => i18n::mark("Removing saved profile…"),
            "releasing" => i18n::mark("Releasing the player…"),
            "ejecting" => i18n::mark("Ejecting…"),
            "saving" => i18n::mark("Saving selection…"),
            "selecting" => i18n::mark("Reading Library selection…"),
            "browsing" => i18n::mark("Loading music…"),
            "reading" => i18n::mark("Reading the player…"),
            "picture" => i18n::mark("Saving the device picture…"),
            "downloading" => i18n::mark("Downloading episodes…"),
            "preparing" => i18n::mark("Reviewing changes…"),
            "transferring" if status.review_stage == "fetching" => i18n::mark("Downloading from your servers…"),
            "transferring" if status.verifying => i18n::mark("Verifying copied files…"),
            "transferring" => i18n::mark("Syncing music…"),
            "cancelling" => i18n::mark("Cancelling…"),
            "done" if status.skipped_count > 0 => i18n::mark("Sync complete, with files left out"),
            "done" => i18n::mark("Sync complete"),
            // A stopped job is named by what stopped: only a sync was a sync, and so is the
            // interrupted one a review found.
            "cancelled" if status.syncing() || recovery => i18n::mark("Sync cancelled"),
            "cancelled" => i18n::mark("Operation cancelled"),
            "review" if self.change_count() == 0 => i18n::mark("Your music is up to date"),
            "review" => i18n::mark("Ready to sync"),
            "error" if status.syncing() || recovery => i18n::mark("Sync needs attention"),
            "error" => i18n::mark("Operation stopped with errors"),
            _ => i18n::mark("Choose music for this storage"),
        };
        value["review_stage_label"] = json!(i18n::t(match status.review_stage.as_str() {
            "selection" => i18n::mark("Resolving selected music"),
            "selection_files" => i18n::mark("Checking local files"),
            "servers" => i18n::mark("Asking your servers"),
            "connecting" => i18n::mark("Opening device connection"),
            "profile" => i18n::mark("Checking storage identity"),
            "sources" => i18n::mark("Reading file sizes"),
            "playlists" => i18n::mark("Preparing playlists"),
            "destination" => i18n::mark("Checking destination files"),
            "space" => i18n::mark("Checking available space"),
            "registry" => i18n::mark("Reading the player's list of synced files"),
            "matching" => i18n::mark("Comparing music already on the player"),
            "covers" => i18n::mark("Preparing album covers"),
            _ => "",
        }));
        value["review_progress_text"] = json!(if status.total > 0 {
            i18n::t_args("{} of {}", &[&status.completed.to_string(), &status.total.to_string()])
        } else { String::new() });
        value["label"] = json!(i18n::t(label));
        value["review_note"] = json!(if status.metadata_review {i18n::t("Quick review by size")} else {String::new()});
        value["summary"] = json!(i18n::t_args(
            if matches!(status.phase.as_str(), "done" | "ejecting") {i18n::mark("{} copied · {} updated · {} removed · {} unchanged")}
            else if status.metadata_review {i18n::mark("{} to copy · {} to update · {} to remove · {} already present")} else {i18n::mark("{} to copy · {} to update · {} to remove · {} unchanged")},
            &[
                &status.copies.to_string(),
                &status.updates.to_string(),
                &status.removals.to_string(),
                &status.unchanged.to_string()
            ]
        ));
        value["progress"] = json!(if status.total == 0 {
            0.0
        } else if status.total_bytes > 0 && status.phase != "done" {
            status.done_bytes as f64 / status.total_bytes as f64
        } else {
            status.completed as f64 / status.total as f64
        });
        value["progress_text"] = json!(super::service::transfer_text(status));
        value["ending"] = self.ending();
        value["leaving_warning"] = json!(if status.most_leaves() {
            i18n::t_args("{} of the {} songs this computer keeps there will leave the player.", &[&status.leaving.to_string(), &status.leaving_of.to_string()])
        } else { String::new() });
        let reviewed = !status.plan.is_empty();
        value["can_sync"] = json!(reviewed && (self.change_count() > 0 || status.adopted > 0 || status.released > 0));
        value["copy_bytes_text"] = json!(super::bytes(status.copy_bytes));
        value["removal_bytes_text"] = json!(super::bytes(status.removal_bytes));
        value["available_after_text"] = json!(if reviewed { i18n::t_args("{} free after sync", &[&super::bytes(status.available_after)]) } else { String::new() });
        value["adopted_text"] = json!(if status.adopted == 0 { String::new() } else {
            i18n::tf("{} file already on the player", "{} files already on the player", status.adopted as i64, &[&status.adopted.to_string()]) });
        value["approval_labels"] = json!({
            "managed": i18n::tf("I approve removing {} managed file", "I approve removing {} managed files", status.removals_managed as i64, &[&status.removals_managed.to_string()]),
            "other": i18n::tf("I approve removing {} file from another Chilpa", "I approve removing {} files from another Chilpa", status.removals_other as i64, &[&status.removals_other.to_string()]),
            "foreign": i18n::tf("I approve removing {} file not from Chilpa", "I approve removing {} files not from Chilpa", status.removals_foreign as i64, &[&status.removals_foreign.to_string()]),
        });
        value.to_string()
    }
    pub fn changes_json(&self, page: usize) -> String {
        serde_json::to_string(&self.change_page(page.saturating_mul(200), 200))
            .unwrap_or_else(|_| "[]".into())
    }
}

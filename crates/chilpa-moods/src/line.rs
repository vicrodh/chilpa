//! What a pass said, in a line for whoever has room for only one.

use chilpa_sonic::Progress;

/// `None` for what is not worth a word.
pub fn line(event: &Progress) -> Option<String> {
    Some(match event {
        Progress::Moods | Progress::NothingToResume | Progress::NotNow => return None,
        Progress::Counted { .. } => chilpa_i18n::t("Analyzing Mood"),
        Progress::Advanced { title, .. } => format!("Mood · {title}"),
        Progress::Skipped => chilpa_i18n::t("Mood is off. Enable it in Mood models."),
        Progress::Cancelled => chilpa_i18n::t("Mood analysis cancelled."),
        Progress::Done { analyzed, .. } => chilpa_i18n::tf("Mood: {} track analyzed", "Mood: {} tracks analyzed", *analyzed as i64, &[&analyzed.to_string()]),
        Progress::Away { away, .. } => chilpa_i18n::tf("{} track cannot be reached now. Moods goes on when it is.", "{} tracks cannot be reached now. Moods goes on when they are.",
            *away as i64, &[&away.to_string()]),
        Progress::Failed { reason, .. } => chilpa_i18n::t_args("Mood analysis stopped: {}", &[reason]),
    })
}

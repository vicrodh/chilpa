//! What a sandbox hides of the cards and drives of this computer.

/// Whether the sandbox hides where memory cards and USB drives are mounted:
/// none of those places is there.
pub(crate) fn removable_media_hidden() -> bool {
    chilpa_dirs::sandbox() != chilpa_dirs::Sandbox::None && !chilpa_dirs::removable_media_roots().iter().any(|root| root.is_dir())
}

/// What the devices screen says while the sandbox hides them, naming the
/// folder the sandbox would have to be given. Empty when nothing is hidden.
pub(crate) fn removable_media_notice() -> String {
    if !removable_media_hidden() {
        return String::new();
    }
    let root = chilpa_dirs::removable_media_roots().into_iter().next().unwrap_or_default();
    chilpa_i18n::t_args(
        "Chilpa's sandbox hides memory cards and USB drives. Choose a folder on one, or allow Chilpa to read {}.",
        &[&root.display().to_string()],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn outside_a_sandbox_nothing_is_hidden_and_nothing_is_said() {
        assert!(!super::removable_media_hidden());
        assert!(super::removable_media_notice().is_empty());
    }
}

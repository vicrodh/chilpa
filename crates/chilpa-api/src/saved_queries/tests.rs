use crate::Chilpa;

#[test]
fn facade_reopens_saved_queries_without_a_library_or_queue_changes() {
    const CHILD: &str = "CHILPA_SAVED_QUERIES_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "saved_queries::tests::facade_reopens_saved_queries_without_a_library_or_queue_changes", "--nocapture"])
            .env(CHILD, "1").envs(crate::test_support::profile_environment(root.path())).output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let mut first = Chilpa::new();
    let saved = first.save_query("Empty result is valid", r#"(genre:"No such genre" | title:"AND")"#).unwrap();
    first.remember_preference_checked("appearance.theme", "dark").unwrap();
    assert!(first.queue.is_empty());
    assert!(first.library.is_none(), "managing queries does not open the library");
    drop(first);
    let mut second = Chilpa::new();
    assert_eq!(second.saved_queries().unwrap(), saved);
    assert_eq!(second.saved_query(&saved.entries[0].id).unwrap(), saved.entries[0].expression);
    assert_eq!(second.preference("appearance.theme").as_deref(), Some("dark"));
    second.rename_query(&saved.entries[0].id, "Renamed").unwrap();
    second.remove_query(&saved.entries[0].id).unwrap();
    assert!(second.saved_queries().unwrap().entries.is_empty());
    assert!(second.queue.is_empty());
}

#[test]
fn checking_a_query_refuses_what_saving_it_refuses() {
    for text in ["rating:0..99", "year:2000..1900", "(rating:6..8 | genre:jazz)"] {
        assert_eq!(crate::library_query::check(text)["ok"], false);
        assert!(super::save("Refused", text).is_err());
    }
}

mod common;
use notanautoclicker::config::Config;

#[test]
fn repeated_atomic_saves_leave_one_complete_loadable_file() {
    let path = common::temp_path("atomic-settings");
    let mut first = Config::default();
    first.set("generation", "first");
    first.set("future.key", "preserved");
    first.save(&path).unwrap();
    let mut second = Config::load(&path).unwrap();
    second.set("generation", "second");
    second.save(&path).unwrap();
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.get("generation"), Some("second"));
    assert_eq!(loaded.get("future.key"), Some("preserved"));
    let parent = path.parent().unwrap();
    let name = path.file_name().unwrap().to_string_lossy();
    let leftovers = std::fs::read_dir(parent)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!(".{name}."))
        })
        .count();
    assert_eq!(
        leftovers, 0,
        "successful replacement must not leave temporary settings files"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_replacement_error_does_not_turn_the_destination_directory_into_a_file() {
    let path = common::temp_path("atomic-destination-directory");
    std::fs::create_dir(&path).unwrap();
    let mut config = Config::default();
    config.set("safe", "value");
    assert!(config.save(&path).is_err());
    assert!(
        path.is_dir(),
        "failed replacement must preserve the existing destination object"
    );
    std::fs::remove_dir(path).unwrap();
}

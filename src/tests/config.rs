use crate::config::Config;

#[test]
fn try_default_deserializes() {
    let config = Config::try_default().unwrap();

    assert_eq!(config.log_store_limit, 1024);
    assert_eq!(config.max_concurrency, 64);
    assert_eq!(config.theme.gutter_padding, 3);
    assert_eq!(config.theme.tabs_width_percentage, 25);
    assert_eq!(config.theme.logs_view_percentage, 75);
}

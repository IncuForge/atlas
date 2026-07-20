use std::path::Path;

use std::time::SystemTime;

use super::{
    configure_custom_provider, configure_mcp_server, configure_search_backend,
    delete_session_file_within, module_url_for_path, parse_stored_session, CompassRuntime,
};

#[test]
fn pi_catalog_path_is_passed_to_node_as_a_file_url() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let catalog = directory.path().join("Pi catalog with spaces.js");
    let module_url = module_url_for_path(&catalog).expect("module URL");
    let round_trip = url::Url::parse(&module_url)
        .expect("valid URL")
        .to_file_path()
        .expect("file URL");

    assert_eq!(round_trip, catalog);
}

#[test]
fn session_deletion_stays_inside_the_pi_session_directory() {
    let root = tempfile::tempdir().expect("session root");
    let session_file = root.path().join("session.jsonl");
    std::fs::write(&session_file, "{}\n").expect("session fixture");
    delete_session_file_within(&session_file, root.path()).expect("delete session");
    assert!(!session_file.exists());

    let outside = tempfile::NamedTempFile::new().expect("outside fixture");
    assert!(delete_session_file_within(outside.path(), root.path()).is_err());
}

#[test]
fn blank_search_credential_preserves_the_existing_key() {
    let mut search = serde_json::json!({
        "backends": {
            "serper": { "enabled": false, "apiKey": "SERPER_API_KEY" }
        }
    });

    configure_search_backend(&mut search, "serper", Some("apiKey"), "").unwrap();

    assert_eq!(search["backends"]["serper"]["enabled"], true);
    assert_eq!(search["backends"]["serper"]["apiKey"], "SERPER_API_KEY");
}

#[test]
fn search_backend_uses_the_provider_specific_credential_field() {
    let mut search = serde_json::json!({});

    configure_search_backend(
        &mut search,
        "searxng",
        Some("instanceUrl"),
        "http://localhost:8888",
    )
    .unwrap();

    assert_eq!(search["backends"]["searxng"]["enabled"], true);
    assert_eq!(
        search["backends"]["searxng"]["instanceUrl"],
        "http://localhost:8888"
    );
}

#[test]
fn custom_provider_preserves_other_models_json_fields() {
    let mut models = serde_json::json!({
        "otherSetting": true,
        "providers": { "existing": { "baseUrl": "https://existing.test" } }
    });

    configure_custom_provider(
        &mut models,
        "local-test",
        "openai-completions",
        "http://localhost:1234/v1",
        &["model-a".to_owned(), "model-b".to_owned()],
    )
    .unwrap();

    assert_eq!(models["otherSetting"], true);
    assert_eq!(
        models["providers"]["existing"]["baseUrl"],
        "https://existing.test"
    );
    assert_eq!(
        models["providers"]["local-test"]["models"][1]["id"],
        "model-b"
    );
}

#[test]
fn mcp_server_supports_stdio_and_preserves_other_servers() {
    let mut config = serde_json::json!({
        "settings": { "directTools": false },
        "mcpServers": { "existing": { "url": "https://mcp.example.test" } }
    });

    configure_mcp_server(
        &mut config,
        "filesystem",
        "npx",
        &[
            "-y".to_owned(),
            "@modelcontextprotocol/server-filesystem".to_owned(),
        ],
        "",
    )
    .unwrap();

    assert_eq!(config["settings"]["directTools"], false);
    assert_eq!(
        config["mcpServers"]["existing"]["url"],
        "https://mcp.example.test"
    );
    assert_eq!(config["mcpServers"]["filesystem"]["command"], "npx");
    assert_eq!(config["mcpServers"]["filesystem"]["args"][0], "-y");
}

#[test]
fn explicit_binary_is_used_for_probe_and_launch() {
    let runtime = CompassRuntime::with_binary("/opt/pi/bin/pi");

    assert_eq!(runtime.pi_binary(), Path::new("/opt/pi/bin/pi"));
}

#[cfg(unix)]
#[test]
fn resolves_pi_from_the_supplied_login_shell_path() {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::tempdir().expect("temporary directory");
    let pi = directory.path().join("pi");
    std::fs::write(&pi, "#!/bin/sh\nexit 0\n").expect("Pi fixture");
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755))
        .expect("executable Pi fixture");

    let runtime = CompassRuntime::with_binary("pi")
        .with_search_path(Some(directory.path().to_string_lossy().into_owned()));

    assert_eq!(runtime.pi_binary(), pi);
}

#[test]
fn reads_pi_session_metadata_without_changing_the_session() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("session.jsonl");
    std::fs::write(
        &path,
        concat!(
            "{\"type\":\"session\",\"version\":3,\"id\":\"pi-session\",\"timestamp\":\"2026-07-15T00:00:00Z\",\"cwd\":\"/tmp/project\"}\n",
            "{\"type\":\"message\",\"id\":\"a\",\"parentId\":null,\"timestamp\":\"2026-07-15T00:00:01Z\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Continue this work\"}],\"timestamp\":1}}\n",
            "{\"type\":\"session_info\",\"id\":\"b\",\"parentId\":\"a\",\"timestamp\":\"2026-07-15T00:00:02Z\",\"name\":\"Named session\"}\n"
        ),
    )
    .expect("write fixture");

    let session =
        parse_stored_session(path.clone(), SystemTime::UNIX_EPOCH).expect("valid Pi session");
    assert_eq!(session.path, path);
    assert_eq!(session.id, "pi-session");
    assert_eq!(session.working_directory, Path::new("/tmp/project"));
    assert_eq!(session.name.as_deref(), Some("Named session"));
    assert_eq!(session.first_message, "Continue this work");
    assert_eq!(session.message_count, 1);
}

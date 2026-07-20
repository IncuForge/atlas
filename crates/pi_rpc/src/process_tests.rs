use std::ffi::OsString;
use std::path::PathBuf;

use super::{PiCompatibility, PiLaunchOptions, compatibility_for, parse_pi_version};

#[test]
fn launch_arguments_keep_pi_as_an_external_rpc_process() {
    let options = PiLaunchOptions {
        provider: Some("anthropic".to_owned()),
        model: Some("claude-sonnet-4".to_owned()),
        models: vec![
            "anthropic/claude-sonnet-4:high".to_owned(),
            "openai/gpt-5:medium".to_owned(),
        ],
        session_name: Some("Atlas work".to_owned()),
        session_file: Some(PathBuf::from("session.jsonl")),
        session_directory: Some(PathBuf::from("sessions")),
        persist_session: false,
        excluded_tools: vec!["web_search".to_owned(), "web_read".to_owned()],
        disable_skills: true,
        skills: vec![PathBuf::from("skills/review/SKILL.md")],
        ..PiLaunchOptions::default()
    };

    assert_eq!(
        options.arguments(),
        vec![
            OsString::from("--mode"),
            OsString::from("rpc"),
            OsString::from("--provider"),
            OsString::from("anthropic"),
            OsString::from("--model"),
            OsString::from("claude-sonnet-4"),
            OsString::from("--models"),
            OsString::from("anthropic/claude-sonnet-4:high,openai/gpt-5:medium"),
            OsString::from("--name"),
            OsString::from("Atlas work"),
            OsString::from("--session"),
            OsString::from("session.jsonl"),
            OsString::from("--no-session"),
            OsString::from("--session-dir"),
            OsString::from("sessions"),
            OsString::from("--exclude-tools"),
            OsString::from("web_search,web_read"),
            OsString::from("--no-skills"),
            OsString::from("--skill"),
            OsString::from("skills/review/SKILL.md"),
        ]
    );
}

#[test]
fn parses_plain_and_decorated_pi_versions() {
    let plain = parse_pi_version("0.80.6\n").unwrap();
    assert_eq!((plain.major, plain.minor, plain.patch), (0, 80, 6));
    assert_eq!(plain.display, "0.80.6");

    let decorated = parse_pi_version("pi v0.81.0-beta.1").unwrap();
    assert_eq!(
        (decorated.major, decorated.minor, decorated.patch),
        (0, 81, 0)
    );
    assert_eq!(decorated.display, "0.81.0-beta.1");
}

#[test]
fn classifies_tested_older_and_newer_pi_versions() {
    let old = parse_pi_version("0.79.9").unwrap();
    let tested = parse_pi_version("0.80.6").unwrap();
    let newer = parse_pi_version("1.0.0").unwrap();

    assert_eq!(compatibility_for(&old), PiCompatibility::RequiresUpgrade);
    assert_eq!(compatibility_for(&tested), PiCompatibility::Tested);
    assert_eq!(compatibility_for(&newer), PiCompatibility::NewerUntested);
}

#[cfg(unix)]
#[test]
fn probes_an_external_pi_executable_from_a_path_with_spaces_and_unicode() {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::Builder::new()
        .prefix("Atlas Pi ✓ ")
        .tempdir()
        .expect("temporary Pi directory");
    let binary = directory.path().join("pi test");
    std::fs::write(&binary, "#!/bin/sh\nprintf '0.80.6\\n'\n").expect("fake Pi executable");
    let mut permissions = std::fs::metadata(&binary)
        .expect("fake Pi metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&binary, permissions).expect("fake Pi permissions");

    let probe = futures_lite::future::block_on(
        PiLaunchOptions {
            binary: binary.clone(),
            ..PiLaunchOptions::default()
        }
        .probe(),
    )
    .expect("probe fake Pi");

    assert_eq!(probe.binary, binary);
    assert_eq!(probe.version.display, "0.80.6");
    assert_eq!(probe.compatibility, PiCompatibility::Tested);
}

#[cfg(windows)]
#[test]
fn probes_an_external_windows_pi_command_shim() {
    let directory = tempfile::Builder::new()
        .prefix("Atlas Pi ✓ ")
        .tempdir()
        .expect("temporary Pi directory");
    let binary = directory.path().join("pi.cmd");
    std::fs::write(&binary, "@echo off\r\necho 0.80.6\r\n").expect("fake Pi command shim");

    let probe = futures_lite::future::block_on(
        PiLaunchOptions {
            binary: binary.clone(),
            ..PiLaunchOptions::default()
        }
        .probe(),
    )
    .expect("probe fake Pi command shim");

    assert_eq!(probe.binary, binary);
    assert_eq!(probe.version.display, "0.80.6");
    assert_eq!(probe.compatibility, PiCompatibility::Tested);
}

use std::ffi::OsString;
use std::path::PathBuf;

use super::{PiCompatibility, PiLaunchOptions, compatibility_for, parse_pi_version};

#[test]
fn launch_arguments_keep_pi_as_an_external_rpc_process() {
    let options = PiLaunchOptions {
        provider: Some("anthropic".to_owned()),
        model: Some("claude-sonnet-4".to_owned()),
        session_name: Some("Atlas work".to_owned()),
        session_file: Some(PathBuf::from("session.jsonl")),
        session_directory: Some(PathBuf::from("sessions")),
        persist_session: false,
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
            OsString::from("--name"),
            OsString::from("Atlas work"),
            OsString::from("--session"),
            OsString::from("session.jsonl"),
            OsString::from("--no-session"),
            OsString::from("--session-dir"),
            OsString::from("sessions"),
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

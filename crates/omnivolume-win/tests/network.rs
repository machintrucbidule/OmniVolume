//! Checks of the HTTPS download against the project's public repository.
//! They need the network, so they are ignored by default. Run them with:
//!
//!     cargo test -p omnivolume-win --test network -- --ignored

use omnivolume_win::http::{self, HttpError};

const HOST: &str = "github.com";
// A small file that is not going to change, reached through a redirection
// to another host, like the release downloads are.
const LICENSE: &str = "/machintrucbidule/OmniVolume/raw/main/LICENSE-MIT";
const AGENT: &str = "OmniVolume-tests";

#[test]
#[ignore = "needs the network"]
fn a_file_is_fetched_through_a_redirection() {
    let body = http::get(HOST, LICENSE, AGENT, 64 * 1024).expect("download");
    let text = String::from_utf8(body).expect("text");
    assert!(text.starts_with("MIT License"), "{text:.60}");
}

#[test]
#[ignore = "needs the network"]
fn a_missing_file_is_an_error_not_an_empty_answer() {
    let missing = "/machintrucbidule/OmniVolume/raw/main/no-such-file";
    match http::get(HOST, missing, AGENT, 64 * 1024) {
        Err(HttpError::Status(404)) => {}
        other => panic!("expected status 404, got {other:?}"),
    }
}

#[test]
#[ignore = "needs the network"]
fn an_answer_over_the_limit_is_refused() {
    match http::get(HOST, LICENSE, AGENT, 100) {
        Err(HttpError::TooLarge(100)) => {}
        other => panic!("expected the size limit, got {other:?}"),
    }
}

// The three files the update check reads from the latest release.
const LATEST: &str = "/machintrucbidule/OmniVolume/releases/latest/download/";

#[test]
#[ignore = "needs the network and a published release"]
fn the_latest_release_states_a_plain_version() {
    let body = http::get(HOST, &format!("{LATEST}version.txt"), AGENT, 64).expect("download");
    let text = String::from_utf8(body).expect("text");
    assert!(
        omnivolume_core::update::Version::parse(&text).is_some(),
        "{text:?}"
    );
}

#[test]
#[ignore = "needs the network and a published release"]
fn the_latest_executable_matches_its_published_checksum() {
    let executable = http::get(
        HOST,
        &format!("{LATEST}OmniVolume.exe"),
        AGENT,
        32 * 1024 * 1024,
    )
    .expect("executable");
    let checksum =
        http::get(HOST, &format!("{LATEST}OmniVolume.exe.sha256"), AGENT, 4096).expect("checksum");
    let checksum = String::from_utf8(checksum).expect("text");
    assert!(executable.starts_with(b"MZ"), "not a Windows executable");
    assert!(omnivolume_core::update::matches_checksum(
        &executable,
        &checksum
    ));
}

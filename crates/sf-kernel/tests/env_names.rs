//! The kernel switches are read under the name `NORSE_PARACAD_*`.

use std::collections::HashMap;
use std::ffi::OsString;

use sf_kernel::env_flag_in;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| map.get(k).map(OsString::from)
}

#[test]
fn nothing_set_means_off() {
    assert!(!env_flag_in("OCCT_LOG", env(&[])));
}

#[test]
fn the_name_switches_it_on() {
    assert!(env_flag_in(
        "OCCT_LOG",
        env(&[("NORSE_PARACAD_OCCT_LOG", "1")])
    ));
}

#[test]
fn an_empty_value_is_off() {
    assert!(!env_flag_in(
        "OCCT_LOG",
        env(&[("NORSE_PARACAD_OCCT_LOG", "")])
    ));
}

/// Only the full name counts: the bare name without the prefix is somebody else's variable.
#[test]
fn the_bare_name_does_not_count() {
    assert!(!env_flag_in("OCCT_LOG", env(&[("OCCT_LOG", "1")])));
}

#[test]
fn the_flags_are_independent() {
    let e = env(&[("NORSE_PARACAD_SERIAL_MESH", "1")]);
    assert!(!env_flag_in("SERIAL_BOOLEANS", e));
}

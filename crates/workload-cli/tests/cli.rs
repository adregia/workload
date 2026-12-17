//! End-to-end integration tests exercising the compiled `workload` binary.

use std::process::{Command, Output};

use proptest::prelude::*;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_workload"))
        .args(args)
        .output()
        .expect("the workload binary should start")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("output should be UTF-8")
}

#[test]
fn version_flags_print_the_crate_version() {
    for flag in ["--version", "-V"] {
        let out = run(&[flag]);
        assert!(out.status.success(), "{flag} should succeed");
        assert_eq!(
            text(&out.stdout),
            format!("workload {}\n", workload::VERSION)
        );
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn no_arguments_prints_usage() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    insta::assert_snapshot!("usage", text(&out.stderr));
}

proptest! {
    // Each case spawns a child process, so keep the case count modest.
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn unknown_first_argument_prints_usage(arg in "[ -~]{1,16}") {
        prop_assume!(arg != "--version" && arg != "-V");
        let out = run(&[&arg]);
        prop_assert_eq!(out.status.code(), Some(2));
        prop_assert!(out.stdout.is_empty());
        prop_assert_eq!(text(&out.stderr), "usage: workload --version\n");
    }
}

use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn help_lists_commands() {
    Command::cargo_bin("mdz")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("pack")
                .and(predicate::str::contains("unpack"))
                .and(predicate::str::contains("check")),
        );
}

#[test]
fn check_without_path_exits_2() {
    Command::cargo_bin("mdz")
        .unwrap()
        .arg("check")
        .assert()
        .code(2);
}

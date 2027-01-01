//! rbcop output on tests/fixtures must equal RuboCop's (expected.txt, recorded by scripts/check-fixtures.sh).

mod common;

#[test]
fn matches_rubocop_on_fixtures() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let out = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .args(["--force-default-config", "--format", "emacs"])
        .arg(dir)
        .output()
        .unwrap();
    let actual: String = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| format!("{}\n", l.rsplit_once("/fixtures/").unwrap().1))
        .collect();
    let expected = std::fs::read_to_string(format!("{dir}/expected.txt")).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(out.status.code(), Some(1));
}

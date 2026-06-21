//! Drive the compiled `scip-vala` binary to cover the CLI entry point.

use std::path::PathBuf;
use std::process::Command;

use protobuf::Message;
use scip::types::Index;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_scip-vala"))
}

fn tmpdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scip-vala-cli-{}-{}", tag, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn writes_a_decodable_index() {
    let dir = tmpdir("ok");
    let src = dir.join("a.vala");
    std::fs::write(&src, "public class A { public int x; }").unwrap();
    let out = dir.join("index.scip");

    // --fail-on-error on clean source must still succeed (0 errors is not > 0).
    let status = bin()
        .arg("--fail-on-error")
        .arg("--project-root")
        .arg(&dir)
        .arg("--project-name")
        .arg("cliproj")
        .arg("-o")
        .arg(&out)
        .arg(&src)
        .status()
        .expect("run scip-vala");
    assert!(status.success(), "exit: {status:?}");

    let bytes = std::fs::read(&out).expect("index written");
    let index = Index::parse_from_bytes(&bytes).expect("decodable index");
    let doc = &index.documents[0];
    assert_eq!(doc.relative_path, "a.vala");
    assert!(doc
        .occurrences
        .iter()
        .any(|o| o.symbol == "scip-vala vala cliproj . A#"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn fail_on_error_exits_nonzero_and_writes_nothing() {
    let dir = tmpdir("err");
    let src = dir.join("bad.vala");
    // A type error: assigning a string to an int.
    std::fs::write(
        &src,
        "public class B { public int n; public B () { this.n = \"x\"; } }",
    )
    .unwrap();
    let out = dir.join("index.scip");

    let status = bin()
        .arg("--fail-on-error")
        .arg("--project-root")
        .arg(&dir)
        .arg("-o")
        .arg(&out)
        .arg(&src)
        .status()
        .expect("run scip-vala");

    assert!(!status.success(), "should fail on analysis errors");
    assert!(!out.exists(), "no index should be written on failure");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn errors_without_fail_flag_still_write_an_index() {
    let dir = tmpdir("warn");
    let src = dir.join("bad.vala");
    std::fs::write(
        &src,
        "public class B { public int n; public B () { this.n = \"x\"; } }",
    )
    .unwrap();
    let out = dir.join("index.scip");

    let status = bin()
        .arg("--project-root")
        .arg(&dir)
        .arg("-o")
        .arg(&out)
        .arg(&src)
        .status()
        .expect("run scip-vala");

    // Without --fail-on-error, errors are non-fatal and an index is produced.
    assert!(status.success(), "exit: {status:?}");
    assert!(out.exists(), "index should still be written");

    std::fs::remove_dir_all(&dir).ok();
}

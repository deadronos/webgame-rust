use std::fs;
use std::path::PathBuf;

use galaxy_sim::bridge::typescript_contract;

fn contract_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/engine/bridge.generated.ts")
}

/// The committed TypeScript bridge contract must exactly match the Rust DTO definitions.
/// Set `BLESS_BRIDGE_CONTRACT=1` (or run `npm run contract:generate`) to refresh it.
#[test]
fn generated_typescript_contract_is_current() {
    let expected = typescript_contract();
    let path = contract_path();

    if std::env::var_os("BLESS_BRIDGE_CONTRACT").is_some() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create generated contract directory");
        }
        fs::write(&path, expected).expect("write generated TypeScript bridge contract");
        return;
    }

    let actual = fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!(
            "missing generated bridge contract at {}: {err}\nRun `npm run contract:generate`",
            path.display()
        )
    });
    assert_eq!(
        actual, expected,
        "generated bridge contract is stale; run `npm run contract:generate`"
    );
}

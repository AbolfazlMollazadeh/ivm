use super::*;

// Public registry metadata for the release the embedded table was built from
// (https://registry.npmjs.org/@ip-location-db/iptoasn-country/2.3.2026061719).
const V: &str = "2.3.2026061719";
const INTEGRITY: &str = "sha512-w8X6VwxJqRb/vThegaarJaRG7yHi51RSLAYOUFX+aCRIsEv0UukgaNr2uhsq2yxZyVAXMkT7DjZux5w9C4v3hg==";
const SIG: &str = "MEUCICcHT0rKvQoyonqWOaMebWtDelbG6ux5HhsJfzj7KKqOAiEAon9laIVx0ZRdc4PHQFNvS1YoIeDUZZ36zEVMoCD8MNk=";

fn sigs(keyid: &str, sig: &str) -> Vec<RegistrySig> {
    vec![RegistrySig {
        keyid: keyid.into(),
        sig: sig.into(),
    }]
}

#[test]
fn the_registry_signature_verifies_and_tampering_fails() {
    verify_signature(V, INTEGRITY, &sigs(NPM_KEY_ID, SIG)).unwrap();
    assert!(verify_signature("2.3.2026061720", INTEGRITY, &sigs(NPM_KEY_ID, SIG)).is_err());
    let other = INTEGRITY.replace("w8X6", "w8X7");
    assert!(verify_signature(V, &other, &sigs(NPM_KEY_ID, SIG)).is_err());
    assert!(verify_signature(V, INTEGRITY, &sigs("SHA256:other", SIG)).is_err());
    assert!(verify_signature(V, INTEGRITY, &[]).is_err());
}

#[test]
fn integrity_and_versions_compare_strictly() {
    let d = b"abc";
    let i = format!(
        "sha512-{}",
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha512::digest(d))
    );
    assert!(integrity_matches(&i, d));
    assert!(!integrity_matches(&i, b"abd"));
    assert!(!integrity_matches("sha1-xyz", d));
    assert!(newer("2.3.2026121900", V));
    assert!(!newer(V, V));
    assert!(!newer("2.3.x", V));
    assert!(!newer("2.2.2027010100", V));
}

#[test]
fn build_matches_the_python_reference_on_a_small_table() {
    // 1.0.0.0-1.0.0.255 US, 1.0.4.0-1.0.7.255 AU, gap after.
    let csv = b"16777216,16777471,us\n16778240,16779263,au\n";
    let t = build(csv, 32, 32).unwrap();
    let rec = |s: u32, cc: &[u8]| [s.to_le_bytes().to_vec(), cc.to_vec()].concat();
    let want = [
        rec(16777216, b"US"),
        rec(16777472, b"--"),
        rec(16778240, b"AU"),
        rec(16779264, b"--"),
    ]
    .concat();
    assert_eq!(t, want);
    assert!(build(b"1,2\n", 32, 32).is_err());
    assert!(build(b"5,1,US\n", 32, 32).is_err());
    assert!(build(b"1,99999999999,US\n", 32, 32).is_err());
}

#[test]
fn unpack_rejects_garbage() {
    assert!(unpack(b"not gzip").is_err());
}

/// With IVM_GEOIP_TGZ pointing at the 2.3.2026061719 tarball, the Rust build
/// reproduces the embedded tables byte for byte.
#[test]
fn rebuild_reproduces_the_embedded_table_when_the_tarball_is_given() {
    let Ok(p) = std::env::var("IVM_GEOIP_TGZ") else {
        return;
    };
    let tgz = std::fs::read(p).unwrap();
    assert!(integrity_matches(INTEGRITY, &tgz));
    let (a, b) = unpack(&tgz).expect("unpack");
    assert_eq!(build(&a, 32, 32).unwrap(), super::super::V4);
    assert_eq!(build(&b, 128, 64).unwrap(), super::super::V6);
}

fn meta(version: &str, tarball: &str, sig: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "name": PACKAGE, "version": version,
        "dist": { "integrity": INTEGRITY, "tarball": tarball,
                  "signatures": [{ "keyid": NPM_KEY_ID, "sig": sig }] }
    }))
    .unwrap()
}
const BASE: &str = "https://registry.npmjs.org/";
const TGZ: &str = "https://registry.npmjs.org/@ip-location-db/iptoasn-country/-/iptoasn-country-2.3.2026061719.tgz";

#[test]
fn plan_checks_version_signature_and_tarball_path() {
    assert_eq!(
        plan(&meta(V, TGZ, SIG), BASE, V).unwrap(),
        None,
        "same version: nothing to do"
    );
    let p = plan(&meta(V, TGZ, SIG), BASE, "2.3.0").unwrap().unwrap();
    assert_eq!(
        p.path,
        "@ip-location-db/iptoasn-country/-/iptoasn-country-2.3.2026061719.tgz"
    );
    // A forged newer version fails the signature before any download.
    assert!(
        plan(&meta("2.3.2099010100", TGZ, SIG), BASE, V)
            .unwrap_err()
            .contains("signature")
    );
    // A tarball on another host or path is refused.
    assert!(plan(&meta(V, "https://evil.example/x.tgz", SIG), BASE, "2.3.0").is_err());
    assert!(
        plan(
            &meta(V, &TGZ.replace("2026061719.tgz", "2026061718.tgz"), SIG),
            BASE,
            "2.3.0"
        )
        .is_err()
    );
    assert!(plan(b"{}", BASE, V).is_err());
}

/// Full offline pipeline with the real tarball (IVM_GEOIP_TGZ): install,
/// reload from disk, and reject a tampered copy.
#[test]
fn install_and_reload_with_the_real_tarball() {
    let Ok(path) = std::env::var("IVM_GEOIP_TGZ") else {
        return;
    };
    let tgz = std::fs::read(path).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = plan(&meta(V, TGZ, SIG), BASE, "2.3.0").unwrap().unwrap();
    let mut bad = tgz.clone();
    let n = bad.len() / 2;
    bad[n] ^= 1;
    assert!(
        install_tarball(dir.path(), &p, &bad)
            .unwrap_err()
            .contains("SHA-512")
    );
    assert_eq!(
        install_tarball(dir.path(), &p, &tgz).unwrap(),
        format!("installed {V}")
    );
    let m: Meta =
        serde_json::from_slice(&std::fs::read(dir.path().join("geoip/meta.json")).unwrap())
            .unwrap();
    assert_eq!(m.version, V);
    assert_eq!(
        std::fs::read(dir.path().join("geoip/country-v4.bin")).unwrap(),
        super::super::V4
    );
}

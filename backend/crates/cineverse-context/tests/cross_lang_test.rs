use cineverse_context::verify_context_token;
use std::process::Command;

#[test]
fn test_node_ed25519_verified_in_rust() {
    let output = Command::new("node")
        .arg("../../../scripts/test_cross_language_context.js")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Chạy script node thất bại");

    assert!(output.status.success(), "Node script trả về lỗi: {:?}", output);

    let output_str = String::from_utf8(output.stdout).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&output_str).unwrap();

    let pub_key_hex = parsed["publicKeyHex"].as_str().unwrap();
    let token = parsed["token"].as_str().unwrap();

    let mut pub_key_bytes = [0u8; 32];
    hex::decode_to_slice(pub_key_hex, &mut pub_key_bytes).unwrap();

    let verified = verify_context_token(token, &pub_key_bytes, "catalog-service")
        .expect("Rust verify token do Node.js Ed25519 ký thất bại");

    assert_eq!(verified.sub, "cross-lang-user-uuid");
    assert_eq!(verified.role, "admin");
    assert!(verified.is_admin());
    assert!(verified.has_scope("catalog:read"));
}

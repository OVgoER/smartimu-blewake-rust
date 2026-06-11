use std::{env, fs, path::PathBuf};

use smartimu_profile::{NodeProfileSnapshot, NodeProfileValidator, encode_node_profile};

fn main() {
    println!("cargo:rustc-link-arg=-Tlinkall.x");
    println!("cargo:rerun-if-changed=config/default.toml");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let config_path = manifest_dir.join("config").join("default.toml");
    let config_str = fs::read_to_string(&config_path).expect("read node default.toml");

    let profile: NodeProfileSnapshot =
        toml::from_str(&config_str).expect("parse node default.toml");
    NodeProfileValidator::validate(&profile).expect("validate node default.toml");

    let mut buf = [0u8; smartimu_profile::CONFIG_PAYLOAD_CAPACITY];
    let len = encode_node_profile(&profile, &mut buf).expect("encode node profile");
    let bytes = &buf[..len];

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let generated = out_dir.join("default_profile.rs");
    let mut body = String::from("pub const DEFAULT_NODE_PROFILE_BYTES: &[u8] = &[\n");
    for chunk in bytes.chunks(16) {
        body.push_str("    ");
        for b in chunk {
            body.push_str(&format!("{b}, "));
        }
        body.push('\n');
    }
    body.push_str("];\n");
    fs::write(generated, body).expect("write generated node profile");
}

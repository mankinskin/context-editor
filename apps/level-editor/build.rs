fn main() {
    println!("cargo:rerun-if-env-changed=CTX_BUILD_FINGERPRINT");
    if let Ok(fp) = std::env::var("CTX_BUILD_FINGERPRINT") {
        let trimmed = fp.trim();
        if !trimmed.is_empty() {
            println!("cargo:rustc-env=CTX_BUILD_FINGERPRINT={trimmed}");
        }
    }
}

//! The texts of the interface and the themes are embedded by a macro: without this, a language added
//! to `i18n/` or a file added to `themes/` would not be noticed until the code changes.

fn main() {
    println!("cargo::rerun-if-changed=i18n");
    println!("cargo::rerun-if-changed=themes");
}

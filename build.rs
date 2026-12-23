//! The texts of the interface are embedded by a macro: without this, a language added to `i18n/`
//! would not be noticed until the code changes.

fn main() {
    println!("cargo::rerun-if-changed=i18n");
}

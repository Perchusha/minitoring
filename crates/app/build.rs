include!("../resources.rs");

fn main() {
    // Only the graph view needs these; loading them at start would cost tens of megabytes.
    for dll in ["d3d11", "dcomp"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    embed(&["minitoring.ico", "minitoring-off.ico"], "Minitoring overlay", "minitoring.exe");
}

// Included by both build scripts: icons, manifest and the version from Cargo.toml.
fn embed(icons: &[&str], description: &str, exe: &str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let root = root.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
    let version = env!("CARGO_PKG_VERSION");
    let numbers = format!("{},0", version.split('-').next().unwrap().replace('.', ","));
    let mut rc = String::new();
    for (i, icon) in icons.iter().enumerate() {
        println!("cargo:rerun-if-changed={root}/assets/{icon}");
        rc += &format!("{} ICON \"{root}/assets/{icon}\"\n", i + 1);
    }
    println!("cargo:rerun-if-changed={root}/crates/app/app.manifest");
    println!("cargo:rerun-if-changed={root}/crates/resources.rs");
    rc += &format!(
        r#"1 24 "{root}/crates/app/app.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "Minitoring"
      VALUE "ProductVersion", "{version}"
      VALUE "LegalCopyright", "MIT License"
      VALUE "OriginalFilename", "{exe}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let file = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("resources.rc");
    std::fs::write(&file, rc).unwrap();
    embed_resource::compile(&file, embed_resource::NONE).manifest_required().unwrap();
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = prost_build::Config::new();
    config.protoc_executable(protoc_bin_vendored::protoc_bin_path()?);
    config.btree_map(["."]);
    config.type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]");
    config.compile_protos(&["../../proto/topobuf.proto"], &["../../proto"])?;
    println!("cargo:rerun-if-changed=../../proto/topobuf.proto");
    Ok(())
}

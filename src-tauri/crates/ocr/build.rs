//! On Windows, ONNX Runtime refers to these system libraries. `ort` names them only when it
//! downloads ONNX Runtime itself, which this project does not allow.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        for library in ["dxguid", "dxcore", "dxgi", "d3d12", "directml"] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
}

//! On Windows the shaders are compiled here, so the program neither loads the compiler nor waits for it.
use std::path::Path;

const ENTRIES: [(&str, &str); 6] =
    [("mesh_vertex", "vs_4_0"), ("mesh_pixel", "ps_4_0"), ("effect_vertex", "vs_4_0"), ("effect_pixel", "ps_4_0"), ("blur_vertex", "vs_4_0"), ("blur_pixel", "ps_4_0")];

fn main() {
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Windows N comes without Media Foundation. Loading it at the first use lets the program start there.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for argument in ["delayimp.lib", "/DELAYLOAD:mfplat.dll", "/DELAYLOAD:mfreadwrite.dll"] {
            println!("cargo:rustc-link-arg-bins={argument}");
        }
    }
    let out = std::env::var("OUT_DIR").unwrap();
    let body = std::fs::read_to_string("shaders/glass.fx").unwrap();
    let body = (0..5).fold(body, |s, i| s.replace(&format!("G[{i}]"), &format!("G({i})")).replace(&format!("P[{i}]"), &format!("P({i})")));
    let source = std::fs::read_to_string("shaders/direct3d.fx").unwrap().replace("BODY", &body);
    for (entry, target) in ENTRIES {
        std::fs::write(Path::new(&out).join(entry), compile(&source, entry, target)).unwrap();
    }
    resources(&out);
}

#[cfg(windows)]
fn compile(source: &str, entry: &str, target: &str) -> Vec<u8> {
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::core::PCSTR;
    let bytes = |blob: ID3DBlob| unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec() };
    let (name, kind) = (format!("{entry}\0"), format!("{target}\0"));
    let (mut code, mut errors) = (None, None);
    let result = unsafe {
        D3DCompile(source.as_ptr().cast(), source.len(), None, None, None, PCSTR(name.as_ptr()), PCSTR(kind.as_ptr()), D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut errors))
    };
    match (result, code) {
        (Ok(()), Some(code)) => bytes(code),
        (e, _) => panic!("{entry}: {e:?} {}", errors.map(|b| String::from_utf8_lossy(&bytes(b)).into_owned()).unwrap_or_default()),
    }
}

/// Another system can check the Windows code, but only Windows can make a program that draws.
#[cfg(not(windows))]
fn compile(_: &str, _: &str, _: &str) -> Vec<u8> {
    println!("cargo:warning=shaders were not compiled, this program will not draw");
    vec![]
}

/// The icon, the version and the manifest.
fn resources(out: &str) {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.replace('.', ",");
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/");
    let script = format!(
        r#"#pragma code_page(65001)
1 ICON "{folder}/assets/Lunora.ico"
1 24 "{folder}/assets/Lunora.manifest"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
{{
  BLOCK "StringFileInfo" {{
    BLOCK "040904b0" {{
      VALUE "FileDescription", "Lunora"
      VALUE "ProductName", "Lunora"
      VALUE "InternalName", "Lunora"
      VALUE "OriginalFilename", "Lunora.exe"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    }}
  }}
  BLOCK "VarFileInfo" {{ VALUE "Translation", 0x409, 1200 }}
}}
"#
    );
    let file = Path::new(out).join("lunora.rc");
    std::fs::write(&file, script).unwrap();
    embed_resource::compile(file, embed_resource::NONE).manifest_required().unwrap();
}

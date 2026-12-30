use std::{env, fs, path::PathBuf};

fn ryzen_sdk() {
    println!("cargo:rustc-check-cfg=cfg(ryzen_sdk)");
    println!("cargo:rerun-if-env-changed=RUSTLAND_RYZEN_SDK");
    let custom = env::var_os("RUSTLAND_RYZEN_SDK");
    let root = custom
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\AMD\RyzenMasterMonitoringSDK"));
    let include = root.join("include");
    if !include.join("ICPUEx.h").is_file() {
        assert!(
            custom.is_none(),
            "RUSTLAND_RYZEN_SDK must point at the SDK root"
        );
        println!("cargo:warning=AMD SDK headers absent, building with Afterburner support only");
        return;
    }
    println!("cargo:rerun-if-changed={}", include.display());
    println!("cargo:rerun-if-changed=src/ryzen.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .static_crt(true)
        .include(include)
        .file("src/ryzen.cpp")
        .flag("/EHsc")
        .flag("/wd4091")
        .compile("ryzen");
    println!("cargo:rustc-link-lib=advapi32");
    println!("cargo:rustc-cfg=ryzen_sdk");
}

fn main() {
    static_vcruntime::metabuild();
    ryzen_sdk();
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sizes = [16i32, 32, 48, 64];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::<u8>::new();
    for n in sizes {
        let start = 6 + sizes.len() * 16 + images.len();
        let mask = (n + 31) / 32 * 4 * n;
        let len = 40 + n * n * 4 + mask;
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend(len.to_le_bytes());
        ico.extend((start as u32).to_le_bytes());
        for v in [40, n, n * 2, 0x200001, 0, n * n * 4, 0, 0, 0, 0] {
            images.extend(v.to_le_bytes());
        }
        for y in 0..n {
            for x in 0..n {
                let mut sum = [0u32; 4];
                for j in 0..4 {
                    for i in 0..4 {
                        let coord =
                            |p, q| (p as f32 + (q as f32 + 0.5) / 4.) * 32. / n as f32 - 16.;
                        let (u, v) = (coord(x, i), coord(y, j));
                        if (u.abs() - 8.).max(0.).hypot((v.abs() - 8.).max(0.)) > 7.8 {
                            continue;
                        }
                        let mut rgb = [23, 21, 19];
                        for (k, h) in [2., 6., 9., 5., 2.].into_iter().enumerate() {
                            if (u - (k as f32 - 2.) * 4.7).hypot((v.abs() - h).max(0.)) < 1.65 {
                                rgb = [
                                    [219, 240, 120],
                                    [244, 218, 126],
                                    [255, 189, 137],
                                    [255, 170, 167],
                                    [255, 162, 201],
                                ][k];
                            }
                        }
                        for c in 0..3 {
                            sum[c] += rgb[c];
                        }
                        sum[3] += 1;
                    }
                }
                for c in 0..3 {
                    images.push((sum[c] / sum[3].max(1)) as u8);
                }
                images.push((sum[3] * 255 / 16) as u8);
            }
        }
        images.resize(images.len() + mask as usize, 0);
    }
    ico.extend(images);
    let icon = out.join("rustland.ico");
    fs::write(&icon, ico).unwrap();
    let rc = out.join("rustland.rc");
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    fs::write(
        &rc,
        format!(
            r#"1 ICON "{}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "ProductName", "Rustland"
            VALUE "FileDescription", "Rustland desktop island"
            VALUE "InternalName", "rustland"
            VALUE "OriginalFilename", "Rustland.exe"
            VALUE "ProductVersion", "{version}"
            VALUE "FileVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
            icon.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}

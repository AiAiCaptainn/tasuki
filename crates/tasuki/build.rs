//! Embeds Tasuki's icon and version details in `tasuki.exe`, so Explorer,
//! shortcuts and Task Manager show them.
//!
//! The resources are written straight into a compiled resource (`.res`) file,
//! which the MSVC linker accepts as an input. That avoids both a build-time
//! crate and needing the Windows SDK's resource compiler (`rc.exe`).
//! `assets/tasuki.ico` comes from `cargo run --example make_icon`.

use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const LANGUAGE: u16 = 0x0409; // English (United States)
const CODE_PAGE: u16 = 1200; // UTF-16
/// MOVEABLE | PURE | DISCARDABLE, as rc.exe marks icons.
const ICON_FLAGS: u16 = 0x1030;
/// MOVEABLE | PURE, as rc.exe marks version information.
const VERSION_FLAGS: u16 = 0x0030;

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon_path = manifest.join("../../assets/tasuki.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());
    println!("cargo:rerun-if-changed=build.rs");
    embed_notices();
    // Built into install.rs's release information (plan.md 6.14).
    println!("cargo:rerun-if-env-changed=TASUKI_REPOSITORY");

    // Only the MSVC linker takes a .res file directly.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        println!("cargo:warning=not an MSVC Windows target: no icon or version details embedded");
        return;
    }

    let icon = match fs::read(&icon_path) {
        Ok(icon) => icon,
        Err(error) => fail(&format!("could not read {}: {error}", icon_path.display())),
    };
    let mut res = Vec::new();
    // A .res file starts with an empty entry that marks its format.
    resource(&mut res, 0, 0, 0, 0, &[]);
    if let Err(error) = icon_resources(&mut res, &icon) {
        fail(&format!("{}: {error}", icon_path.display()));
    }
    resource(
        &mut res,
        RT_VERSION,
        1,
        VERSION_FLAGS,
        LANGUAGE,
        &version_info(),
    );

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default()).join("tasuki.res");
    if let Err(error) = fs::write(&out, &res) {
        fail(&format!("could not write {}: {error}", out.display()));
    }
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// The third-party licences the installer puts next to the program: the
/// file `scripts/package.py` makes (named by `TASUKI_NOTICES`), or a note
/// in builds made without it.
fn embed_notices() {
    println!("cargo:rerun-if-env-changed=TASUKI_NOTICES");
    let text = match env::var_os("TASUKI_NOTICES") {
        Some(path) => {
            println!("cargo:rerun-if-changed={}", PathBuf::from(&path).display());
            match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => fail(&format!(
                    "could not read TASUKI_NOTICES ({}): {error}",
                    PathBuf::from(path).display()
                )),
            }
        }
        None => "This is a development build. Release builds list the licences of \
                 the third-party work they include here.\n"
            .to_owned(),
    };
    let out =
        PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default()).join("THIRD-PARTY-LICENSES.txt");
    if let Err(error) = fs::write(&out, text) {
        fail(&format!("could not write {}: {error}", out.display()));
    }
}

fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    std::process::exit(1);
}

/// One entry of a .res file: a RESOURCEHEADER with numeric type and name,
/// then the data, padded to four bytes.
fn resource(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) {
    let header = [
        (data.len() as u32).to_le_bytes(),
        32u32.to_le_bytes(), // header size
    ];
    for part in header {
        out.extend_from_slice(&part);
    }
    // In the marker entry the type and name are ordinal 0 as well.
    for id in [kind, name] {
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes()); // data version
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&language.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // version
    out.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    out.extend_from_slice(data);
    pad(out);
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Splits an ICO file into one RT_ICON per image plus the RT_GROUP_ICON that
/// lists them. The group is the same as the ICO's directory, except each
/// entry names its image's resource ID instead of a file offset.
fn icon_resources(out: &mut Vec<u8>, ico: &[u8]) -> Result<(), String> {
    let word = |at: usize| -> Result<u16, String> {
        ico.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or_else(|| "the file is cut short".to_owned())
    };
    let dword = |at: usize| -> Result<u32, String> {
        ico.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| "the file is cut short".to_owned())
    };
    if word(0)? != 0 || word(2)? != 1 {
        return Err("not an icon file".to_owned());
    }
    let count = word(4)?;
    let mut group = Vec::new();
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&count.to_le_bytes());
    for index in 0..count {
        let entry = 6 + 16 * usize::from(index);
        let size = dword(entry + 8)? as usize;
        let offset = dword(entry + 12)? as usize;
        let image = ico
            .get(offset..offset + size)
            .ok_or_else(|| format!("image {index} lies outside the file"))?;
        let id = index + 1;
        resource(out, RT_ICON, id, ICON_FLAGS, LANGUAGE, image);
        // Width, height, colours, reserved, planes, bit count, size.
        group.extend_from_slice(&ico[entry..entry + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    resource(out, RT_GROUP_ICON, 1, ICON_FLAGS, LANGUAGE, &group);
    Ok(())
}

/// A VS_VERSIONINFO block, as rc.exe would build from a VERSIONINFO
/// statement.
fn version_info() -> Vec<u8> {
    let part = |name: &str| -> u16 {
        env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    };
    let (major, minor, patch) = (
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH"),
    );
    let version_ms = (u32::from(major) << 16) | u32::from(minor);
    let version_ls = u32::from(patch) << 16;

    let mut fixed = Vec::new();
    for value in [
        0xFEEF04BD, // signature
        0x0001_0000,
        version_ms, // file version
        version_ls,
        version_ms, // product version
        version_ls,
        0x3F,        // flags mask
        0,           // flags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,           // subtype
        0,           // date
        0,
    ] {
        fixed.extend_from_slice(&u32::to_le_bytes(value));
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", "Tasuki"),
        ("ProductName", "Tasuki"),
        ("FileVersion", version.as_str()),
        ("ProductVersion", version.as_str()),
        ("OriginalFilename", "tasuki.exe"),
        ("InternalName", "tasuki"),
        (
            "LegalCopyright",
            "Copyright (c) 2026 Captain Ai. MIT licence.",
        ),
    ]
    .iter()
    .map(|(key, value)| {
        let text = utf16(value);
        block(key, &text, (text.len() / 2) as u16, 1, &[])
    })
    .collect();
    let table = block(
        &format!("{LANGUAGE:04X}{CODE_PAGE:04X}"),
        &[],
        0,
        1,
        &strings,
    );
    let string_info = block("StringFileInfo", &[], 0, 1, &[table]);

    let mut translation = Vec::new();
    translation.extend_from_slice(&LANGUAGE.to_le_bytes());
    translation.extend_from_slice(&CODE_PAGE.to_le_bytes());
    let var = block("Translation", &translation, 4, 0, &[]);
    let var_info = block("VarFileInfo", &[], 0, 1, &[var]);

    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        0,
        &[string_info, var_info],
    )
}

/// One node of a version resource: length, value length, type (1 = text),
/// the key in UTF-16, the value and the children, each on a four-byte
/// boundary. The length covers everything but trailing padding.
fn block(key: &str, value: &[u8], value_length: u16, kind: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend_from_slice(&value_length.to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&utf16(key));
    pad(&mut out);
    out.extend_from_slice(value);
    for child in children {
        pad(&mut out);
        out.extend_from_slice(child);
    }
    let length = out.len() as u16;
    out[0..2].copy_from_slice(&length.to_le_bytes());
    out
}

/// UTF-16LE with a terminating null.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

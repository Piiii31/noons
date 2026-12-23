//! Prefer one portable Windows CLI asset from the latest stable release.
//! Never run installers, trust model-supplied URLs or unpack arbitrary paths.
use flow_core::{ReleaseAsset, ToolRef};
use serde_json::Value;
use sha2::{Digest, Sha256};
use skill_hub::{Fetch, Hub, SkillFile, SkillFiles};
use std::io::{Cursor, Read};

fn compatible(name: &str, arch: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if [
        "install", "setup", "unins", "debug", "symbols", "source", "gui", "desktop", "darwin",
        "linux", "macos", "android", "msi",
    ]
    .iter()
    .any(|s| name.contains(s))
    {
        return false;
    }
    let zip = name.ends_with(".zip");
    if !zip && !name.ends_with(".exe") {
        return false;
    }
    let parts = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .collect::<Vec<_>>();
    let has = |s: &str| parts.contains(&s);
    if zip
        && !["windows", "win", "win64", "win32", "msvc", "mingw"]
            .iter()
            .any(|s| has(s))
    {
        return false;
    }
    let arm = has("arm64") || has("aarch64");
    let x64 = has("x64") || has("amd64") || name.contains("x86_64") || has("win64");
    if (has("x86") && !name.contains("x86_64")) || has("i686") || has("386") || has("win32") {
        return false;
    }
    match arch {
        "x86_64" => !arm && !has("arm"),
        "aarch64" => arm && !x64,
        _ => false,
    }
}

fn pick(metadata: &Value, arch: &str) -> Option<ReleaseAsset> {
    if metadata["draft"] != false || metadata["prerelease"] != false {
        return None;
    }
    let tag = metadata["tag_name"].as_str()?;
    if tag.is_empty()
        || tag.len() > 128
        || tag.contains("..")
        || !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
    {
        return None;
    }
    let mut matches = metadata["assets"].as_array()?.iter().filter_map(|item| {
        let name = item["name"].as_str()?;
        if item["state"] != "uploaded" || !compatible(name, arch) {
            return None;
        }
        let digest = item["digest"].as_str()?.strip_prefix("sha256:")?;
        let bytes = item["size"].as_u64()?;
        if digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || !(1..=25 * 1024 * 1024).contains(&bytes)
        {
            return None;
        }
        Some(ReleaseAsset {
            tag: tag.into(),
            asset: name.into(),
            sha256: digest.to_ascii_lowercase(),
            bytes,
        })
    });
    let asset = matches.next()?;
    matches.next().is_none().then_some(asset)
}

pub(super) async fn latest<F: Fetch>(hub: &Hub<F>, repo: &str) -> Option<ReleaseAsset> {
    if !cfg!(windows) {
        return None;
    }
    let metadata =
        tokio::time::timeout(std::time::Duration::from_secs(5), hub.latest_release(repo))
            .await
            .ok()?
            .ok()?;
    pick(&metadata, std::env::consts::ARCH)
}

fn checksum(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const MAX: u64 = 80 * 1024 * 1024;

fn executable(bytes: Vec<u8>, asset: &ReleaseAsset) -> Result<Vec<u8>, String> {
    if asset.bytes != bytes.len() as u64 || checksum(&bytes) != asset.sha256 {
        return Err("The release download changed. Refresh and review it again.".into());
    }
    let program = if asset.asset.to_ascii_lowercase().ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        if zip.len() > 256 {
            return Err("Expected a small portable CLI package".into());
        }
        let mut found = None;
        for i in 0..zip.len() {
            let mut item = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = item.name().map_err(|e| e.to_string())?.to_ascii_lowercase();
            if name.ends_with(".dll") {
                return Err(
                    "This release needs additional libraries. Use a source installation.".into(),
                );
            }
            if !name.ends_with(".exe") {
                continue;
            }
            if item.enclosed_name().is_none()
                || !item.is_file()
                || item.is_symlink()
                || item.size() > MAX
                || found.is_some()
                || !compatible(&name, std::env::consts::ARCH)
            {
                return Err("Expected exactly one portable command-line executable.".into());
            }
            let mut data = Vec::new();
            (&mut item)
                .take(MAX + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            if data.len() as u64 > MAX {
                return Err("Executable is too large".into());
            }
            found = Some(data);
        }
        found.ok_or("The asset contains no portable executable.")?
    } else {
        bytes
    };
    // Check the PE signature and target processor before marking the download usable.
    let offset = program
        .get(60..64)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
        .unwrap_or(0);
    let machine = if cfg!(target_arch = "aarch64") {
        0xaa64u16
    } else {
        0x8664u16
    };
    if !program.starts_with(b"MZ")
        || offset < 64
        || program.get(offset..offset.saturating_add(4)) != Some(&b"PE\0\0"[..])
        || program.get(offset + 4..offset + 6) != Some(&machine.to_le_bytes()[..])
    {
        return Err("This release is not a Windows executable for this processor.".into());
    }
    Ok(program)
}

pub(super) async fn download<F: Fetch>(
    hub: &Hub<F>,
    tool: &ToolRef,
    asset: &ReleaseAsset,
) -> Result<SkillFiles, String> {
    if !cfg!(windows) || !compatible(&asset.asset, std::env::consts::ARCH) {
        return Err("Review a release for this computer.".into());
    }
    let source = hub
        .look(&tool.repo, Some(&asset.tag))
        .await
        .map_err(|e| e.to_string())?;
    if source.sha != tool.git_ref {
        return Err("The release tag changed. Review the program again.".into());
    }
    let bytes = hub.release_bytes(tool).await.map_err(|e| e.to_string())?;
    let program = executable(bytes, asset)?;
    Ok(SkillFiles {
        files: vec![
            SkillFile {
                path: "program.exe".into(),
                bytes: program,
                executable: true,
            },
            SkillFile {
                path: "README.md".into(),
                bytes: source.readme.into_bytes(),
                executable: false,
            },
        ],
        skipped: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_unambiguous_portable_binaries_for_this_platform() {
        let mut meta = json!({"tag_name":"v1.3","prerelease":false,"draft":false,"assets":[]});
        for name in [
            "demo-windows-arm64.zip",
            "demo-setup-x64.exe",
            "demo-linux-x64.zip",
            "demo-windows-x86_64.zip",
        ] {
            meta["assets"].as_array_mut().unwrap().push(json!({"name":name,"state":"uploaded","digest":format!("sha256:{}","a".repeat(64)),"size":120}));
        }
        let chosen = pick(&meta, "x86_64").unwrap();
        assert_eq!(chosen.asset, "demo-windows-x86_64.zip");
        assert!(executable(vec![0; 120], &chosen).is_err());
        assert_eq!(
            pick(&meta, "aarch64").unwrap().asset,
            "demo-windows-arm64.zip"
        );
        meta["assets"][0]["name"] = json!("another-win-x64.exe");
        assert!(pick(&meta, "x86_64").is_none());
        meta["prerelease"] = json!(true);
        assert!(pick(&meta, "aarch64").is_none());
    }
    #[test]
    fn accepts_a_verified_portable_file_and_rejects_a_changed_byte() {
        let mut pe = vec![0u8; 140];
        pe[..2].copy_from_slice(b"MZ");
        pe[60] = 80;
        pe[80..84].copy_from_slice(b"PE\0\0");
        pe[84..86].copy_from_slice(
            &if cfg!(target_arch = "aarch64") {
                0xaa64u16
            } else {
                0x8664u16
            }
            .to_le_bytes(),
        );
        let asset = ReleaseAsset {
            tag: "v1".into(),
            asset: "sample.exe".into(),
            bytes: 140,
            sha256: checksum(&pe),
        };
        assert_eq!(executable(pe.clone(), &asset).unwrap(), pe);
        pe[99] = 1;
        assert!(executable(pe, &asset).is_err());
    }
}

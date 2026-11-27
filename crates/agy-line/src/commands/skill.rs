//! SHA-256 tamper-protected `/agy-line` Agent Skill installer and uninstaller.

use crate::platform::AgyPaths;
use crate::runtime::io::{atomic_write_bytes, now_epoch_ms, read_bounded_file};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;

const SKILL_MD: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/SKILL.md"));

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SkillManifest {
    sha256: String,
    installed_at_ms: i64,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn cmd_skill_path(paths: &AgyPaths) {
    println!("{}", paths.skill_path.display());
}

pub fn cmd_skill_install(paths: &AgyPaths, force: bool) -> Result<(), String> {
    let bundled_hash = sha256_hex(SKILL_MD.as_bytes());

    if paths.skill_path.exists() {
        let (existing_bytes, _) = read_bounded_file(&paths.skill_path, 512 * 1024)
            .map_err(|e| format!("failed to inspect existing skill file: {e}"))?;
        let existing_hash = sha256_hex(&existing_bytes);

        let manifest_hash = read_bounded_file(&paths.skill_manifest_path, 16 * 1024)
            .ok()
            .and_then(|(b, _)| serde_json::from_slice::<SkillManifest>(&b).ok())
            .map(|m| m.sha256);

        let matches_known =
            existing_hash == bundled_hash || manifest_hash.as_deref() == Some(&existing_hash);

        if !matches_known && !force {
            return Err(format!(
                "refusing to overwrite locally modified {}; pass --force to replace",
                paths.skill_path.display()
            ));
        }
    }

    atomic_write_bytes(&paths.skill_path, SKILL_MD.as_bytes())
        .map_err(|e| format!("failed to install skill: {e}"))?;

    let manifest = SkillManifest {
        sha256: bundled_hash,
        installed_at_ms: now_epoch_ms(),
    };
    let m_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("failed to encode skill manifest: {e}"))?;
    atomic_write_bytes(&paths.skill_manifest_path, &m_bytes)
        .map_err(|e| format!("failed to write skill manifest: {e}"))?;

    println!(
        "Installed /agy-line skill at {}",
        paths.skill_path.display()
    );
    Ok(())
}

pub fn cmd_skill_uninstall(paths: &AgyPaths, force: bool) -> Result<(), String> {
    if !paths.skill_path.exists() {
        println!("Skill is not installed at {}", paths.skill_path.display());
        return Ok(());
    }

    let (existing_bytes, _) = read_bounded_file(&paths.skill_path, 512 * 1024)
        .map_err(|e| format!("failed to inspect skill file: {e}"))?;
    let existing_hash = sha256_hex(&existing_bytes);
    let bundled_hash = sha256_hex(SKILL_MD.as_bytes());
    let manifest_hash = read_bounded_file(&paths.skill_manifest_path, 16 * 1024)
        .ok()
        .and_then(|(b, _)| serde_json::from_slice::<SkillManifest>(&b).ok())
        .map(|m| m.sha256);

    let is_pristine =
        existing_hash == bundled_hash || manifest_hash.as_deref() == Some(&existing_hash);
    if !is_pristine && !force {
        return Err(format!(
            "refusing to remove modified {}; pass --force to delete",
            paths.skill_path.display()
        ));
    }

    fs::remove_file(&paths.skill_path).map_err(|e| format!("failed to remove skill file: {e}"))?;
    if let Some(dir) = paths.skill_path.parent() {
        let _ = fs::remove_dir(dir);
    }
    let _ = fs::remove_file(&paths.skill_manifest_path);

    println!(
        "Uninstalled /agy-line skill from {}",
        paths.skill_path.display()
    );
    Ok(())
}

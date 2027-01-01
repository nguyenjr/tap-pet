use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::db::queries::DiscoveredPet;
use crate::ipc::protocol::{
    allowed_sprite_mime_type, is_safe_single_filename, is_valid_slug, PetPackEntry,
};
use crate::ipc::types::PetAssetMeta;

pub const DEFAULT_CELL_WIDTH: u32 = 192;
pub const DEFAULT_CELL_HEIGHT: u32 = 208;
pub const DEFAULT_COLUMNS: u32 = 8;
pub const ATLAS_VERSION_V1: u8 = 1;
pub const ATLAS_VERSION_V2: u8 = 2;

/// Reserved slugs for bundled starter Pet Packs that cannot be overwritten by imports.
pub const BUNDLED_PET_SLUGS: &[&str] = &["default", "slime"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportPetPackStatus {
    Imported,
    NeedsOverwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ImportPetPackResult {
    pub status: ImportPetPackStatus,
    pub slug: String,
    pub display_name: String,
    pub target_dir: Option<String>,
}

pub const fn rows_for_atlas_version(atlas_version: u8) -> u32 {
    if atlas_version == ATLAS_VERSION_V2 {
        11
    } else {
        9
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPetPack {
    pub slug: String,
    pub display_name: String,
    pub root_dir: PathBuf,
    pub source_path: String,
    pub sprite_file: String,
    pub atlas_version: u8,
    pub cell_width: u32,
    pub cell_height: u32,
    pub columns: u32,
    pub rows: u32,
    pub kind: Option<String>,
}

impl ParsedPetPack {
    pub fn to_discovered_pet(&self, now_secs: i64) -> DiscoveredPet {
        DiscoveredPet {
            slug: self.slug.clone(),
            display_name: self.display_name.clone(),
            source_path: self.source_path.clone(),
            atlas_version: self.atlas_version,
            sprite_file: self.sprite_file.clone(),
            kind: self.kind.clone(),
            is_available: true,
            is_unlocked: true,
            use_as_enemy: true,
            last_seen_at: now_secs,
        }
    }

    pub fn to_pack_entry(&self) -> PetPackEntry {
        PetPackEntry {
            slug: self.slug.clone(),
            root_dir: self.root_dir.clone(),
            is_available: true,
        }
    }

    pub fn to_asset_meta(&self) -> PetAssetMeta {
        PetAssetMeta {
            slug: self.slug.clone(),
            display_name: self.display_name.clone(),
            sprite_url: format!("pet-asset://localhost/{}/{}", self.slug, self.sprite_file),
            atlas_version: self.atlas_version,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
            columns: self.columns,
            rows: self.rows,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsePackError {
    MissingManifest(PathBuf),
    InvalidJson(String),
    InvalidSlug(String),
    MissingSpritesheet(PathBuf),
    InvalidSpritesheetName(String),
}

impl std::fmt::Display for ParsePackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingManifest(p) => write!(f, "missing pet.json in {}", p.display()),
            Self::InvalidJson(msg) => write!(f, "invalid pet.json: {msg}"),
            Self::InvalidSlug(s) => write!(f, "invalid pet pack slug: {s:?}"),
            Self::MissingSpritesheet(p) => write!(f, "missing spritesheet file: {}", p.display()),
            Self::InvalidSpritesheetName(n) => {
                write!(f, "invalid spritesheet filename (must be .png/.webp): {n:?}")
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub packs: Vec<ParsedPetPack>,
    pub warnings: Vec<String>,
}

/// Pure helper that detects `atlas_version` (1 = 8×9, 2 = 8×11) from spritesheet dimensions.
pub fn detect_atlas_version(
    image_width: u32,
    image_height: u32,
    cell_width: u32,
    cell_height: u32,
) -> (u8, u32, u32) {
    let cols = if cell_width > 0 && image_width >= cell_width {
        (image_width / cell_width).max(1)
    } else {
        DEFAULT_COLUMNS
    };
    let rows = if cell_height > 0 && image_height >= cell_height {
        image_height / cell_height
    } else {
        9
    };

    if rows >= 11 {
        (2, cols, 11)
    } else {
        (1, cols, 9)
    }
}

fn non_empty_str<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(val) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn positive_u32(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<u32> {
    for key in keys {
        if let Some(val) = obj.get(*key).and_then(Value::as_u64) {
            if val > 0 && val <= u64::from(u32::MAX) {
                return Some(val as u32);
            }
        }
    }
    None
}

fn is_safe_sprite_filename(name: &str) -> bool {
    is_safe_single_filename(name) && allowed_sprite_mime_type(name).is_some()
}

/// Permissively parses a local Pet Pack directory containing `pet.json` and a `.png`/`.webp` spritesheet.
pub fn parse_pet_pack_dir(dir: &Path) -> Result<ParsedPetPack, ParsePackError> {
    let manifest_path = dir.join("pet.json");
    if !manifest_path.is_file() {
        return Err(ParsePackError::MissingManifest(dir.to_path_buf()));
    }

    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| ParsePackError::InvalidJson(e.to_string()))?;
    let parsed: Value =
        serde_json::from_str(&raw).map_err(|e| ParsePackError::InvalidJson(e.to_string()))?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| ParsePackError::InvalidJson("root JSON value must be an object".into()))?;

    let folder_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim();

    let slug = non_empty_str(obj, &["slug"])
        .unwrap_or(folder_name)
        .to_string();
    if !is_valid_slug(&slug) {
        return Err(ParsePackError::InvalidSlug(slug));
    }

    let display_name = non_empty_str(obj, &["display_name", "name"])
        .unwrap_or(&slug)
        .to_string();

    let sprite_file = match non_empty_str(obj, &["sprite_file", "spritesheet", "sprite"]) {
        Some(name) => name.to_string(),
        None => {
            if dir.join("spritesheet.png").is_file() {
                "spritesheet.png".to_string()
            } else if dir.join("spritesheet.webp").is_file() {
                "spritesheet.webp".to_string()
            } else {
                return Err(ParsePackError::MissingSpritesheet(
                    dir.join("spritesheet.png"),
                ));
            }
        }
    };

    if !is_safe_sprite_filename(&sprite_file) {
        return Err(ParsePackError::InvalidSpritesheetName(sprite_file));
    }

    let sprite_path = dir.join(&sprite_file);
    if !sprite_path.is_file() {
        return Err(ParsePackError::MissingSpritesheet(sprite_path));
    }

    let cell_width = positive_u32(obj, &["cell_width", "frame_width"]).unwrap_or(DEFAULT_CELL_WIDTH);
    let cell_height =
        positive_u32(obj, &["cell_height", "frame_height"]).unwrap_or(DEFAULT_CELL_HEIGHT);
    let explicit_cols = positive_u32(obj, &["columns", "cols"]);
    let explicit_rows = positive_u32(obj, &["rows"]);
    let explicit_atlas_version = positive_u32(obj, &["atlas_version"]).and_then(|v| match v {
        1 => Some(1u8),
        2 => Some(2u8),
        _ => None,
    });

    let (atlas_version, columns, rows) = if let Some(version) = explicit_atlas_version {
        let default_rows = if version == 2 { 11 } else { 9 };
        (
            version,
            explicit_cols.unwrap_or(DEFAULT_COLUMNS),
            explicit_rows.unwrap_or(default_rows),
        )
    } else if let Some(r) = explicit_rows {
        let version = if r >= 11 { 2 } else { 1 };
        (version, explicit_cols.unwrap_or(DEFAULT_COLUMNS), r)
    } else if let Ok((w, h)) = image::image_dimensions(&sprite_path) {
        let (v, detected_cols, detected_rows) = detect_atlas_version(w, h, cell_width, cell_height);
        (v, explicit_cols.unwrap_or(detected_cols), detected_rows)
    } else {
        (1, explicit_cols.unwrap_or(DEFAULT_COLUMNS), 9)
    };

    let kind = non_empty_str(obj, &["kind", "category"]).map(ToOwned::to_owned);
    let canonical_root = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let source_path = canonical_root.to_string_lossy().to_string();

    Ok(ParsedPetPack {
        slug,
        display_name,
        root_dir: canonical_root,
        source_path,
        sprite_file,
        atlas_version,
        cell_width,
        cell_height,
        columns,
        rows,
        kind,
    })
}

/// Scans the bundled `"default"` Pet Pack and all configured watch directories.
/// Malformed packs are isolated into `ScanResult.warnings` without affecting valid packs.
pub fn scan_pet_pack_roots(default_pet_dir: &Path, watch_dirs: &[PathBuf]) -> ScanResult {
    let mut result = ScanResult::default();
    let mut seen_slugs = HashSet::new();

    let mut default_pack = match parse_pet_pack_dir(default_pet_dir) {
        Ok(mut pack) => {
            pack.slug = "default".to_string();
            pack.source_path = "bundled://default".to_string();
            pack
        }
        Err(err) => {
            result.warnings.push(format!(
                "Default Pet Pack manifest fallback ({err}); using built-in metadata"
            ));
            ParsedPetPack {
                slug: "default".to_string(),
                display_name: "Tap Pet".to_string(),
                root_dir: default_pet_dir.to_path_buf(),
                source_path: "bundled://default".to_string(),
                sprite_file: "spritesheet.png".to_string(),
                atlas_version: 1,
                cell_width: DEFAULT_CELL_WIDTH,
                cell_height: DEFAULT_CELL_HEIGHT,
                columns: DEFAULT_COLUMNS,
                rows: 9,
                kind: Some("companion".to_string()),
            }
        }
    };
    default_pack.root_dir =
        fs::canonicalize(default_pet_dir).unwrap_or_else(|_| default_pet_dir.to_path_buf());
    seen_slugs.insert(default_pack.slug.clone());
    result.packs.push(default_pack);

    // Also include sibling bundled starter Enemy Pet Pack (`slime-enemy`) when present.
    if let Some(parent) = default_pet_dir.parent() {
        let slime_dir = parent.join("slime-enemy");
        if slime_dir.is_dir() {
            match parse_pet_pack_dir(&slime_dir) {
                Ok(mut pack) => {
                    pack.source_path = format!("bundled://{}", pack.slug);
                    if seen_slugs.insert(pack.slug.clone()) {
                        result.packs.push(pack);
                    }
                }
                Err(err) => {
                    result.warnings.push(format!(
                        "Failed to load bundled slime-enemy Pet Pack: {err}"
                    ));
                }
            }
        }
    }

    for watch_dir in watch_dirs {
        let Ok(entries) = fs::read_dir(watch_dir) else {
            continue;
        };

        let mut subdirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();

        for subdir in subdirs {
            match parse_pet_pack_dir(&subdir) {
                Ok(pack) => {
                    if seen_slugs.contains(&pack.slug) {
                        result.warnings.push(format!(
                            "Skipping duplicate Pet Pack slug '{}' at {}",
                            pack.slug,
                            subdir.display()
                        ));
                        continue;
                    }
                    seen_slugs.insert(pack.slug.clone());
                    result.packs.push(pack);
                }
                Err(err) => {
                    result.warnings.push(format!(
                        "Skipping malformed Pet Pack at {}: {err}",
                        subdir.display()
                    ));
                }
            }
        }
    }

    result
}

/// Validates a Pet Pack directory and copies its manifest + spritesheet into `target_watch_root/<slug>`.
///
/// Rejects collisions with bundled slugs (`default`, `slime`). When `<slug>` already exists in
/// `target_watch_root` and `overwrite` is `false`, returns `ImportPetPackStatus::NeedsOverwrite`
/// so the UI can prompt for confirmation before replacing files.
pub fn import_pet_pack_from_dir(
    source_dir: &Path,
    target_watch_root: &Path,
    overwrite: bool,
) -> Result<ImportPetPackResult, String> {
    if !source_dir.is_dir() {
        return Err(format!(
            "selected path is not a directory: {}",
            source_dir.display()
        ));
    }

    let parsed = parse_pet_pack_dir(source_dir).map_err(|e| e.to_string())?;
    if BUNDLED_PET_SLUGS.contains(&parsed.slug.as_str()) {
        return Err(format!(
            "cannot import Pet Pack with reserved bundled slug '{}'; please rename 'slug' in pet.json",
            parsed.slug
        ));
    }

    let dest_dir = target_watch_root.join(&parsed.slug);
    if dest_dir.exists() && !overwrite {
        return Ok(ImportPetPackResult {
            status: ImportPetPackStatus::NeedsOverwrite,
            slug: parsed.slug,
            display_name: parsed.display_name,
            target_dir: None,
        });
    }

    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("failed to create destination folder: {e}"))?;

    let src_manifest = source_dir.join("pet.json");
    let dst_manifest = dest_dir.join("pet.json");
    if fs::canonicalize(&src_manifest).ok() != fs::canonicalize(&dst_manifest).ok() {
        fs::copy(&src_manifest, &dst_manifest)
            .map_err(|e| format!("failed to copy pet.json: {e}"))?;
    }

    let src_sprite = source_dir.join(&parsed.sprite_file);
    let dst_sprite = dest_dir.join(&parsed.sprite_file);
    if fs::canonicalize(&src_sprite).ok() != fs::canonicalize(&dst_sprite).ok() {
        fs::copy(&src_sprite, &dst_sprite)
            .map_err(|e| format!("failed to copy spritesheet '{}': {e}", parsed.sprite_file))?;
    }

    Ok(ImportPetPackResult {
        status: ImportPetPackStatus::Imported,
        slug: parsed.slug,
        display_name: parsed.display_name,
        target_dir: Some(dest_dir.to_string_lossy().to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use tempfile::tempdir;

    fn write_test_png(path: &Path, width: u32, height: u32) {
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(width, height);
        img.save(path).unwrap();
    }

    #[test]
    fn detects_v1_8x9_and_v2_8x11_from_image_dimensions() {
        assert_eq!(detect_atlas_version(1536, 1872, 192, 208), (1, 8, 9));
        assert_eq!(detect_atlas_version(1536, 2288, 192, 208), (2, 8, 11));
    }

    #[test]
    fn parses_permissive_pet_json_with_fallbacks_and_unknown_fields() {
        let tmp = tempdir().unwrap();
        let pack_dir = tmp.path().join("neko-bot");
        fs::create_dir_all(&pack_dir).unwrap();
        // 8x11 spritesheet (1536 x 2288)
        write_test_png(&pack_dir.join("sheet.png"), 192 * 8, 208 * 11);

        // Omit slug and atlas_version; use `name` and `spritesheet`; include unknown fields
        fs::write(
            pack_dir.join("pet.json"),
            r#"{
                "name": "Neko Bot",
                "spritesheet": "sheet.png",
                "author": "someone",
                "custom_tags": ["retro", "cyber"]
            }"#,
        )
        .unwrap();

        let parsed = parse_pet_pack_dir(&pack_dir).unwrap();
        assert_eq!(parsed.slug, "neko-bot");
        assert_eq!(parsed.display_name, "Neko Bot");
        assert_eq!(parsed.sprite_file, "sheet.png");
        assert_eq!(parsed.atlas_version, 2);
        assert_eq!(parsed.columns, 8);
        assert_eq!(parsed.rows, 11);
    }

    #[test]
    fn isolates_malformed_packs_while_loading_valid_packs() {
        let tmp = tempdir().unwrap();
        let default_dir = tmp.path().join("default-pet");
        fs::create_dir_all(&default_dir).unwrap();
        write_test_png(&default_dir.join("spritesheet.png"), 192 * 8, 208 * 9);
        fs::write(
            default_dir.join("pet.json"),
            r#"{"slug": "default", "display_name": "Tap Pet", "sprite_file": "spritesheet.png"}"#,
        )
        .unwrap();

        let watch_dir = tmp.path().join("codex-pets");
        let valid_dir = watch_dir.join("fox-pack");
        let broken_json_dir = watch_dir.join("broken-json");
        let missing_sprite_dir = watch_dir.join("no-sprite");
        fs::create_dir_all(&valid_dir).unwrap();
        fs::create_dir_all(&broken_json_dir).unwrap();
        fs::create_dir_all(&missing_sprite_dir).unwrap();

        write_test_png(&valid_dir.join("spritesheet.png"), 192 * 8, 208 * 9);
        fs::write(
            valid_dir.join("pet.json"),
            r#"{"display_name": "Pixel Fox"}"#,
        )
        .unwrap();

        fs::write(broken_json_dir.join("pet.json"), "{ not valid json").unwrap();
        fs::write(
            missing_sprite_dir.join("pet.json"),
            r#"{"display_name": "Ghost", "sprite": "missing.png"}"#,
        )
        .unwrap();

        let scan = scan_pet_pack_roots(&default_dir, &[watch_dir]);
        assert_eq!(scan.packs.len(), 2);
        assert_eq!(scan.packs[0].slug, "default");
        assert_eq!(scan.packs[0].source_path, "bundled://default");
        assert_eq!(scan.packs[1].slug, "fox-pack");
        assert_eq!(scan.packs[1].atlas_version, 1);
        assert_eq!(scan.warnings.len(), 2);
    }

    #[test]
    fn scans_bundled_slime_enemy_alongside_default_pet() {
        let resources_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
        let default_dir = resources_dir.join("default-pet");
        let scan = scan_pet_pack_roots(&default_dir, &[]);

        let default_pack = scan.packs.iter().find(|p| p.slug == "default").unwrap();
        assert_eq!(default_pack.atlas_version, 2);
        assert_eq!(default_pack.rows, 11);

        let slime_pack = scan.packs.iter().find(|p| p.slug == "slime").unwrap();
        assert_eq!(slime_pack.atlas_version, 1);
        assert_eq!(slime_pack.kind.as_deref(), Some("enemy"));
        assert_eq!(slime_pack.source_path, "bundled://slime");
    }

    #[test]
    fn import_pet_pack_validates_rejects_bundled_slugs_and_prompts_overwrite() {
        let tmp = tempdir().unwrap();
        let watch_root = tmp.path().join("pets");

        // 1. Rejects reserved bundled slug
        let reserved_src = tmp.path().join("src-slime");
        fs::create_dir_all(&reserved_src).unwrap();
        write_test_png(&reserved_src.join("spritesheet.png"), 192 * 8, 208 * 9);
        fs::write(
            reserved_src.join("pet.json"),
            r#"{"slug": "slime", "display_name": "Fake Slime"}"#,
        )
        .unwrap();
        let err = import_pet_pack_from_dir(&reserved_src, &watch_root, false).unwrap_err();
        assert!(err.contains("reserved bundled slug"));

        // 2. Valid import succeeds
        let cat_src = tmp.path().join("src-cat");
        fs::create_dir_all(&cat_src).unwrap();
        write_test_png(&cat_src.join("spritesheet.png"), 192 * 8, 208 * 9);
        fs::write(
            cat_src.join("pet.json"),
            r#"{"slug": "pixel-cat", "display_name": "Pixel Cat"}"#,
        )
        .unwrap();
        let first = import_pet_pack_from_dir(&cat_src, &watch_root, false).unwrap();
        assert_eq!(first.status, ImportPetPackStatus::Imported);
        assert_eq!(first.slug, "pixel-cat");
        assert!(watch_root.join("pixel-cat").join("pet.json").is_file());
        assert!(watch_root.join("pixel-cat").join("spritesheet.png").is_file());

        // 3. Re-import without overwrite returns NeedsOverwrite
        let second = import_pet_pack_from_dir(&cat_src, &watch_root, false).unwrap();
        assert_eq!(second.status, ImportPetPackStatus::NeedsOverwrite);

        // 4. Re-import with overwrite=true succeeds
        let third = import_pet_pack_from_dir(&cat_src, &watch_root, true).unwrap();
        assert_eq!(third.status, ImportPetPackStatus::Imported);
    }
}

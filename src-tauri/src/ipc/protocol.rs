use std::fs;
use std::path::{Path, PathBuf};

/// Registered Pet Pack entry available to the `pet-asset://` resolver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetPackEntry {
    pub slug: String,
    pub root_dir: PathBuf,
    pub is_available: bool,
}

/// Validated asset file resolved by `resolve_pet_asset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetSource {
    pub path: PathBuf,
    pub mime_type: &'static str,
}

/// Security and lookup errors returned by `resolve_pet_asset` and URI parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    InvalidUri,
    InvalidSlug,
    PackNotFound,
    PackUnavailable,
    InvalidFilename,
    UnsupportedExtension,
    SymlinkEscape,
    FileNotFound,
    Io(String),
}

/// Parses a `pet-asset://localhost/<slug>/<filename>` (or WebView2
/// `http://pet-asset.localhost/<slug>/<filename>`) URI into `(slug, filename)`.
pub fn parse_pet_asset_uri(uri: &str) -> Result<(String, String), AssetError> {
    let without_query = uri.split(['?', '#']).next().unwrap_or("");
    let rest = without_query
        .strip_prefix("pet-asset://localhost/")
        .or_else(|| without_query.strip_prefix("http://pet-asset.localhost/"))
        .or_else(|| without_query.strip_prefix("https://pet-asset.localhost/"))
        .ok_or(AssetError::InvalidUri)?;

    let mut segments = rest.split('/');
    let slug = segments.next().unwrap_or("");
    let filename = segments.next().ok_or(AssetError::InvalidUri)?;
    if segments.next().is_some() {
        return Err(AssetError::InvalidFilename);
    }

    if slug.is_empty() {
        return Err(AssetError::InvalidSlug);
    }

    Ok((slug.to_string(), filename.to_string()))
}

pub fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && !slug.contains(['/', '\\', ':', '\0'])
        && slug != "."
        && slug != ".."
        && !slug.contains("..")
}

pub fn is_safe_single_filename(filename: &str) -> bool {
    if filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename.contains("..")
        || filename.contains(['/', '\\', ':', '\0'])
    {
        return false;
    }
    !Path::new(filename).is_absolute()
}

pub fn allowed_sprite_mime_type(filename: &str) -> Option<&'static str> {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// Ensures `canonical_target` resides strictly inside `canonical_root`.
pub fn verify_within_root(
    canonical_root: &Path,
    canonical_target: &Path,
) -> Result<(), AssetError> {
    if canonical_target.starts_with(canonical_root) {
        Ok(())
    } else {
        Err(AssetError::SymlinkEscape)
    }
}

/// Pure security resolver for `pet-asset://` requests.
///
/// Enforces:
/// - `<slug>` exists in `catalog` with `is_available == true`
/// - `<filename>` contains no path separators, `..`, drive letters, NULs, or UNC prefixes
/// - Extension is strictly `.png` or `.webp` (case-insensitive)
/// - Canonicalized file path resides strictly within canonicalized Pet Pack root directory
pub fn resolve_pet_asset(
    catalog: &[PetPackEntry],
    slug: &str,
    filename: &str,
) -> Result<AssetSource, AssetError> {
    if !is_valid_slug(slug) {
        return Err(AssetError::InvalidSlug);
    }

    if !is_safe_single_filename(filename) {
        return Err(AssetError::InvalidFilename);
    }

    let mime_type =
        allowed_sprite_mime_type(filename).ok_or(AssetError::UnsupportedExtension)?;

    let pack = catalog
        .iter()
        .find(|entry| entry.slug == slug)
        .ok_or(AssetError::PackNotFound)?;

    if !pack.is_available {
        return Err(AssetError::PackUnavailable);
    }

    let canonical_root = fs::canonicalize(&pack.root_dir).map_err(|_| AssetError::PackUnavailable)?;
    let candidate = canonical_root.join(filename);
    let canonical_target = fs::canonicalize(&candidate).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AssetError::FileNotFound
        } else {
            AssetError::Io(err.to_string())
        }
    })?;

    verify_within_root(&canonical_root, &canonical_target)?;

    if !canonical_target.is_file() {
        return Err(AssetError::FileNotFound);
    }

    Ok(AssetSource {
        path: canonical_target,
        mime_type,
    })
}

/// Handles a Tauri `pet-asset://` URI scheme request against the registered catalog.
pub fn handle_pet_asset_request(
    catalog: &[PetPackEntry],
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri().to_string();
    let response_with_status = |status: u16, body: Vec<u8>, content_type: &str| {
        tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", content_type)
            .header("Access-Control-Allow-Origin", "*")
            .body(body)
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
    };

    let (slug, filename) = match parse_pet_asset_uri(&uri) {
        Ok(parts) => parts,
        Err(_) => return response_with_status(400, b"Invalid pet-asset URI".to_vec(), "text/plain"),
    };

    match resolve_pet_asset(catalog, &slug, &filename) {
        Ok(asset) => match fs::read(&asset.path) {
            Ok(bytes) => response_with_status(200, bytes, asset.mime_type),
            Err(_) => response_with_status(404, b"Asset read error".to_vec(), "text/plain"),
        },
        Err(AssetError::PackNotFound | AssetError::PackUnavailable | AssetError::FileNotFound) => {
            response_with_status(404, b"Asset not found".to_vec(), "text/plain")
        }
        Err(
            AssetError::InvalidUri
            | AssetError::InvalidSlug
            | AssetError::InvalidFilename
            | AssetError::UnsupportedExtension
            | AssetError::SymlinkEscape,
        ) => response_with_status(403, b"Forbidden asset path".to_vec(), "text/plain"),
        Err(AssetError::Io(_)) => {
            response_with_status(500, b"Internal asset error".to_vec(), "text/plain")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn make_pack(root: &std::path::Path, slug: &str, is_available: bool) -> PetPackEntry {
        let pack_dir = root.join(slug);
        fs::create_dir_all(&pack_dir).unwrap();
        PetPackEntry {
            slug: slug.to_string(),
            root_dir: pack_dir,
            is_available,
        }
    }

    #[test]
    fn parses_pet_asset_and_webview2_localhost_uris() {
        assert_eq!(
            parse_pet_asset_uri("pet-asset://localhost/default/spritesheet.png"),
            Ok(("default".to_string(), "spritesheet.png".to_string()))
        );
        assert_eq!(
            parse_pet_asset_uri("http://pet-asset.localhost/cat-01/sheet.webp?v=1"),
            Ok(("cat-01".to_string(), "sheet.webp".to_string()))
        );
        assert_eq!(
            parse_pet_asset_uri("pet-asset://localhost/default/nested/spritesheet.png"),
            Err(AssetError::InvalidFilename)
        );
        assert_eq!(
            parse_pet_asset_uri("pet-asset://localhost/default"),
            Err(AssetError::InvalidUri)
        );
    }

    #[test]
    fn resolves_valid_png_and_webp_assets() {
        let tmp = tempdir().unwrap();
        let pack = make_pack(tmp.path(), "default", true);
        let png_path = pack.root_dir.join("spritesheet.png");
        let webp_path = pack.root_dir.join("alt.WEBP");
        fs::write(&png_path, b"png").unwrap();
        fs::write(&webp_path, b"webp").unwrap();

        let catalog = vec![pack];

        let res_png = resolve_pet_asset(&catalog, "default", "spritesheet.png").unwrap();
        assert_eq!(res_png.mime_type, "image/png");
        assert_eq!(res_png.path, fs::canonicalize(&png_path).unwrap());

        let res_webp = resolve_pet_asset(&catalog, "default", "alt.WEBP").unwrap();
        assert_eq!(res_webp.mime_type, "image/webp");
        assert_eq!(res_webp.path, fs::canonicalize(&webp_path).unwrap());
    }

    #[test]
    fn rejects_unavailable_or_unknown_packs() {
        let tmp = tempdir().unwrap();
        let pack = make_pack(tmp.path(), "offline-pet", false);
        fs::write(pack.root_dir.join("spritesheet.png"), b"png").unwrap();
        let catalog = vec![pack];

        assert_eq!(
            resolve_pet_asset(&catalog, "offline-pet", "spritesheet.png"),
            Err(AssetError::PackUnavailable)
        );
        assert_eq!(
            resolve_pet_asset(&catalog, "missing-pet", "spritesheet.png"),
            Err(AssetError::PackNotFound)
        );
    }

    #[test]
    fn rejects_traversal_absolute_drive_letter_and_unc_paths() {
        let tmp = tempdir().unwrap();
        let pack = make_pack(tmp.path(), "default", true);
        let catalog = vec![pack];

        for bad in [
            "../secret.png",
            "..\\secret.png",
            "sub/spritesheet.png",
            "sub\\spritesheet.png",
            "C:\\Windows\\win.png",
            "C:spritesheet.png",
            "\\\\server\\share\\spritesheet.png",
            "/etc/passwd.png",
            "",
            "..",
            "sprite\0.png",
        ] {
            assert_eq!(
                resolve_pet_asset(&catalog, "default", bad),
                Err(AssetError::InvalidFilename),
                "expected InvalidFilename for {bad:?}"
            );
        }
    }

    #[test]
    fn rejects_non_png_or_webp_extensions() {
        let tmp = tempdir().unwrap();
        let pack = make_pack(tmp.path(), "default", true);
        fs::write(pack.root_dir.join("pet.json"), b"{}").unwrap();
        fs::write(pack.root_dir.join("evil.svg"), b"<svg/>").unwrap();
        fs::write(pack.root_dir.join("readme.txt"), b"hi").unwrap();
        let catalog = vec![pack];

        for bad in ["pet.json", "evil.svg", "readme.txt", "noext"] {
            assert_eq!(
                resolve_pet_asset(&catalog, "default", bad),
                Err(AssetError::UnsupportedExtension),
                "expected UnsupportedExtension for {bad:?}"
            );
        }
    }

    #[test]
    fn rejects_symlink_escaping_pack_root() {
        let tmp = tempdir().unwrap();
        let pack = make_pack(tmp.path(), "default", true);
        let outside = tmp.path().join("outside.png");
        fs::write(&outside, b"secret").unwrap();

        let link_path = pack.root_dir.join("escape.png");
        #[cfg(windows)]
        let symlink_result = std::os::windows::fs::symlink_file(&outside, &link_path);
        #[cfg(unix)]
        let symlink_result = std::os::unix::fs::symlink(&outside, &link_path);

        // On Windows without Developer Mode / elevation, symlink creation may return
        // ERROR_PRIVILEGE_NOT_HELD (1314). Also test our canonical containment helper directly
        // so symlink escape enforcement is always verified even without OS symlink privileges.
        if symlink_result.is_ok() {
            let catalog = vec![pack.clone()];
            assert_eq!(
                resolve_pet_asset(&catalog, "default", "escape.png"),
                Err(AssetError::SymlinkEscape)
            );
        }

        let canonical_root = fs::canonicalize(&pack.root_dir).unwrap();
        let canonical_outside = fs::canonicalize(&outside).unwrap();
        assert_eq!(
            verify_within_root(&canonical_root, &canonical_outside),
            Err(AssetError::SymlinkEscape)
        );
    }
}

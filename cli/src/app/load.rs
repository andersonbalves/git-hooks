//! Reading the catalog from disk.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::domain::catalog::{CONFIG_FILE, Catalog, LOCK_FILE, LoadedLock};
use crate::domain::config::CatalogConfig;
use crate::domain::ids::Slug;
use crate::domain::license::{is_license_file, is_whitelisted};
use crate::domain::lock::LockFile;
use crate::domain::manifest::MirrorsFile;
use crate::infra::{fs as files, paths, yaml};

use super::build::LicenseTexts;

/// Why the catalog could not be read at all. Findings cover everything that
/// was read and is wrong; this is for what could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LoadError(pub String);

/// Reads the config, the manifest, every hooks file and every lock, and
/// applies the layout rules.
pub fn catalog(root: &Path) -> Result<Catalog, LoadError> {
    let config_text = files::read(&root.join(CONFIG_FILE))
        .map_err(|error| LoadError(format!("{CONFIG_FILE}: {error}")))?;
    let config: CatalogConfig = yaml::from_str(&config_text)
        .map_err(|error| LoadError(format!("{CONFIG_FILE}: {error}")))?;

    let manifest_path = paths::manifest_path(root);
    let manifest_text = files::read(&manifest_path)
        .map_err(|error| LoadError(format!("{}: {error}", paths::display(&manifest_path, root))))?;
    let manifest: MirrorsFile =
        yaml::parse_manifest(&manifest_text).map_err(|error| LoadError(error.to_string()))?;

    let sources = files::load_hooks(root, &config.source_root);
    let locks: Vec<LoadedLock> = manifest
        .mirrors
        .iter()
        .map(|(slug, entry)| LoadedLock {
            slug: slug.clone(),
            result: read_lock(root, &entry.relative_dir(slug, &config.source_root)),
        })
        .collect();

    Ok(Catalog::assemble(config, manifest, sources, locks))
}

/// A missing lock is not a reading failure: it is reported by the catalog.
fn read_lock(root: &Path, dir: &Path) -> Result<Option<LockFile>, String> {
    let path = root.join(dir).join(LOCK_FILE);
    match files::read(&path) {
        Ok(text) => yaml::from_str(&text)
            .map(Some)
            .map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// The manifest exactly as stored, for editors that must keep its comments.
pub fn manifest_text(root: &Path) -> Result<String, LoadError> {
    let path = paths::manifest_path(root);
    files::read(&path)
        .map_err(|error| LoadError(format!("{}: {error}", paths::display(&path, root))))
}

/// The text of every license file listed in each mirror's lock.
pub fn license_texts(root: &Path, catalog: &Catalog) -> LicenseTexts {
    catalog
        .mirrors
        .iter()
        .filter_map(|mirror| {
            let lock = mirror.lock.as_ref()?;
            let texts: Vec<(String, String)> = lock
                .files
                .keys()
                .filter(|name| is_license_file(name))
                .filter_map(|name| {
                    let text = read_lossy(&root.join(&mirror.dir).join(name))?;
                    Some((name.clone(), text))
                })
                .collect();
            Some((mirror.slug.clone(), texts))
        })
        .collect()
}

fn read_lossy(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Mirror-directory files that look like catalog content (hooks or license
/// files) but are in no lock: nobody can vouch for where they came from.
pub fn unmanaged_files(root: &Path, catalog: &Catalog) -> HashMap<Slug, Vec<String>> {
    catalog
        .mirrors
        .iter()
        .filter_map(|mirror| {
            let lock = mirror.lock.as_ref()?;
            let names = files::sorted_entries(&root.join(&mirror.dir))
                .ok()?
                .into_iter()
                .filter(|path| path.is_file())
                .filter_map(|path| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .filter(|name| {
                    is_whitelisted(name, &mirror.entry.extra_files)
                        && !lock.files.contains_key(name)
                        && name != "README.md"
                })
                .collect::<Vec<_>>();
            (!names.is_empty()).then(|| (mirror.slug.clone(), names))
        })
        .collect()
}

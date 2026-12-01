//! `diff`: what changed upstream between the pinned commit and a target.

use crate::domain::catalog::Catalog;
use crate::domain::check::RefKind;
use crate::domain::ids::Slug;
use crate::infra::github::GitHubApi;

/// The comparison for one mirror, from the pinned commit (or ref) to `to`
/// (or the mirror's own ref, for branch followers).
pub fn run(
    catalog: &Catalog,
    github: &dyn GitHubApi,
    slug: &Slug,
    to: Option<&str>,
) -> Result<crate::infra::github::Comparison, String> {
    let Some(mirror) = catalog.mirror(slug) else {
        return Err(format!("`{slug}` is not in mirrors.yaml"));
    };
    let (owner, repo) = (slug.owner(), slug.repo());
    let tags = github.tags(owner, repo)?;
    let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();

    let base = mirror
        .lock
        .as_ref()
        .and_then(|lock| lock.commit.as_ref().map(|sha| sha.as_str().to_string()))
        .unwrap_or_else(|| mirror.reference.clone());
    let head = match to {
        Some(to) => to.to_string(),
        None => match crate::domain::check::classify(&mirror.reference, &names) {
            RefKind::Branch => mirror.reference.clone(),
            _ => {
                return Err(format!(
                    "`{slug}` is pinned at `{}`; pass the target with `--to`",
                    mirror.reference
                ));
            }
        },
    };
    github.compare(owner, repo, &base, &head)
}

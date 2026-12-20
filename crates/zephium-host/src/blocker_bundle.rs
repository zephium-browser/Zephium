//! The same authenticated inputs for packaging and runtime fallback.

use zephium_blocker_service::{
    EmbeddedReleaseAsset, LicensePolicy, ReleaseCatalogSeed, UpdateLimits,
};

const RELEASE_SEED_LICENSES: [&str; 2] = ["CC-BY-SA-3.0", "GPL-3.0-only"];
const RELEASE_SEED_MAX_MANIFEST_BYTES: usize = 16 * 1024;
const RELEASE_SEED_MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024;
const RELEASE_SEED_MAX_TOTAL_SOURCE_BYTES: u64 = 8 * 1024 * 1024;

pub(super) const RELEASE_SEED_CATALOG: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/catalog.json");
const RELEASE_SEED_ENVELOPE: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/release-seed.json");
const RELEASE_SEED_EASYLIST: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/easylist.txt.gz");
const RELEASE_SEED_EASYPRIVACY: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/easyprivacy.txt.gz");
const RELEASE_SEED_UBLOCK_FILTERS: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-filters.txt.gz");
const RELEASE_SEED_UBLOCK_QUICK_FIXES: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-quick-fixes.txt.gz");
const RELEASE_SEED_UBLOCK_LINK_SHORTENERS: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-link-shorteners.txt.gz");
const RELEASE_SEED_UBLOCK_PRIVACY: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-privacy.txt.gz");
const RELEASE_SEED_UBLOCK_RESOURCE_ABUSE: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-resource-abuse.txt.gz");
const RELEASE_SEED_UBLOCK_UNBREAK: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-unbreak.txt.gz");
const RELEASE_SEED_UBLOCK_BADWARE: &[u8] =
    include_bytes!("../../../assets/blocker-seed/v1/ublock-badware.txt.gz");

pub(crate) fn bundled_release_seed() -> std::io::Result<ReleaseCatalogSeed> {
    release_seed_from_embedded(
        RELEASE_SEED_CATALOG,
        RELEASE_SEED_ENVELOPE,
        embedded_release_assets(),
    )
}

pub(super) fn release_seed_from_embedded(
    catalog: &'static [u8],
    envelope: &'static [u8],
    assets: Vec<EmbeddedReleaseAsset>,
) -> std::io::Result<ReleaseCatalogSeed> {
    let limits = UpdateLimits {
        max_manifest_bytes: RELEASE_SEED_MAX_MANIFEST_BYTES,
        max_sources: 9,
        max_source_bytes: RELEASE_SEED_MAX_SOURCE_BYTES,
        max_total_source_bytes: RELEASE_SEED_MAX_TOTAL_SOURCE_BYTES,
        ..UpdateLimits::default()
    };
    let licenses = LicensePolicy::new(RELEASE_SEED_LICENSES)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    ReleaseCatalogSeed::from_embedded_gzip(catalog, envelope, assets, limits, licenses)
        .map_err(|error| std::io::Error::other(format!("invalid embedded blocker seed: {error}")))
}

pub(super) fn embedded_release_assets() -> Vec<EmbeddedReleaseAsset> {
    vec![
        EmbeddedReleaseAsset::new("easylist.txt", RELEASE_SEED_EASYLIST),
        EmbeddedReleaseAsset::new("easyprivacy.txt", RELEASE_SEED_EASYPRIVACY),
        EmbeddedReleaseAsset::new("ublock-filters.txt", RELEASE_SEED_UBLOCK_FILTERS),
        EmbeddedReleaseAsset::new("ublock-quick-fixes.txt", RELEASE_SEED_UBLOCK_QUICK_FIXES),
        EmbeddedReleaseAsset::new(
            "ublock-link-shorteners.txt",
            RELEASE_SEED_UBLOCK_LINK_SHORTENERS,
        ),
        EmbeddedReleaseAsset::new("ublock-privacy.txt", RELEASE_SEED_UBLOCK_PRIVACY),
        EmbeddedReleaseAsset::new(
            "ublock-resource-abuse.txt",
            RELEASE_SEED_UBLOCK_RESOURCE_ABUSE,
        ),
        EmbeddedReleaseAsset::new("ublock-unbreak.txt", RELEASE_SEED_UBLOCK_UNBREAK),
        EmbeddedReleaseAsset::new("ublock-badware.txt", RELEASE_SEED_UBLOCK_BADWARE),
    ]
}

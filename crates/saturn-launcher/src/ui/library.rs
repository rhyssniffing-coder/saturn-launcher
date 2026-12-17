use saturn_launcher::{
    MinecraftDir, Store,
    catalog::{Catalog, Channel, Offer, OfferKind},
    installed::{self, Installed},
    version::Loader,
};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
    Saturn,
}

impl Family {
    pub const ALL: [Self; 6] = [
        Self::Vanilla,
        Self::Fabric,
        Self::Quilt,
        Self::Forge,
        Self::NeoForge,
        Self::Saturn,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
            Self::Saturn => "Saturn",
        }
    }

    pub fn of(loader: Loader) -> Self {
        match loader {
            Loader::Fabric => Self::Fabric,
            Loader::Quilt => Self::Quilt,
            Loader::Forge => Self::Forge,
            Loader::NeoForge => Self::NeoForge,
            _ => Self::Vanilla,
        }
    }

    pub fn accepts(self, offer: &Offer) -> bool {
        match offer.kind {
            OfferKind::Minecraft(_) => self == Self::Vanilla,
            OfferKind::LoaderBuild(loader) => self != Self::Saturn && self == Self::of(loader),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChannelFilter {
    All,
    Release,
    Snapshot,
    Historical,
}

impl ChannelFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All channels",
            Self::Release => "Releases",
            Self::Snapshot => "Snapshots",
            Self::Historical => "Historical",
        }
    }
}

pub(super) fn filtered_offers(
    catalog: &Catalog,
    family: Family,
    channel: ChannelFilter,
    query: &str,
) -> Vec<usize> {
    let query = query.trim().to_ascii_lowercase();
    let channels: std::collections::HashMap<&str, Channel> = catalog
        .offers
        .iter()
        .filter_map(|offer| {
            if let OfferKind::Minecraft(channel) = offer.kind {
                Some((offer.game_version.as_str(), channel))
            } else {
                None
            }
        })
        .collect();
    catalog
        .offers
        .iter()
        .enumerate()
        .filter_map(|(index, offer)| {
            let actual_channel = match offer.kind {
                OfferKind::Minecraft(channel) => Some(channel),
                OfferKind::LoaderBuild(_) => channels.get(offer.game_version.as_str()).copied(),
            };
            let matches_channel = match channel {
                ChannelFilter::All => true,
                ChannelFilter::Release => actual_channel == Some(Channel::Release),
                ChannelFilter::Snapshot => actual_channel == Some(Channel::Snapshot),
                ChannelFilter::Historical => matches!(
                    actual_channel,
                    Some(Channel::Alpha | Channel::Beta | Channel::Old)
                ),
            };
            (family.accepts(offer)
                && matches_channel
                && (query.is_empty()
                    || offer.id.to_ascii_lowercase().contains(&query)
                    || offer.game_version.to_ascii_lowercase().contains(&query)
                    || offer.loader_version.to_ascii_lowercase().contains(&query)))
            .then_some(index)
        })
        .collect()
}

pub(super) fn native_matches_filter(
    game: &str,
    build: &str,
    channel: ChannelFilter,
    query: &str,
) -> bool {
    let query = query.trim().to_ascii_lowercase();
    let release = game.split('.').all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()));
    let matches_channel = match channel {
        ChannelFilter::All => true,
        ChannelFilter::Release => release,
        ChannelFilter::Snapshot => !release,
        ChannelFilter::Historical => false,
    };
    matches_channel && (query.is_empty() || game.to_ascii_lowercase().contains(&query)
        || build.to_ascii_lowercase().contains(&query) || "saturn".contains(&query))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    External(PathBuf),
    Store,
}

impl Source {
    pub fn minecraft(&self, store: &Store) -> MinecraftDir {
        match self {
            Self::External(root) => MinecraftDir::new(root),
            Self::Store => store.minecraft(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::External(_) => "Minecraft folder",
            Self::Store => "Saturn library",
        }
    }
}

#[derive(Clone)]
pub(super) struct LocalVersion {
    pub version: Installed,
    pub source: Source,
}

pub(super) fn inventory(store: &Store, external: Option<PathBuf>) -> Vec<LocalVersion> {
    let mut sources = Vec::new();
    if let Some(root) = external {
        sources.push(Source::External(root));
    }
    sources.push(Source::Store);
    let mut seen = HashSet::new();
    let mut versions = Vec::new();
    for source in sources {
        let mc = source.minecraft(store);
        for id in mc.installed() {
            if seen.insert(id.clone()) {
                versions.push(LocalVersion {
                    version: installed::one(store, &mc, &id),
                    source: source.clone(),
                });
            }
        }
    }
    versions.sort_by(|a, b| {
        saturn_launcher::version::version_key(&b.version.game_version)
            .cmp(&saturn_launcher::version::version_key(
                &a.version.game_version,
            ))
            .then_with(|| a.version.id.cmp(&b.version.id))
    });
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(id: &str, game: &str, kind: OfferKind) -> Offer {
        Offer {
            id: id.into(),
            game_version: game.into(),
            kind,
            loader_version: String::new(),
            profile_url: String::new(),
            installer_url: String::new(),
            release_time: String::new(),
            recommended: false,
        }
    }

    #[test]
    fn loader_channels_follow_the_minecraft_manifest() {
        let catalog = Catalog {
            offers: vec![
                offer("1.21.1", "1.21.1", OfferKind::Minecraft(Channel::Release)),
                offer("25w03a", "25w03a", OfferKind::Minecraft(Channel::Snapshot)),
                offer(
                    "fabric-stable",
                    "1.21.1",
                    OfferKind::LoaderBuild(Loader::Fabric),
                ),
                offer(
                    "fabric-preview",
                    "25w03a",
                    OfferKind::LoaderBuild(Loader::Fabric),
                ),
            ],
            ..Catalog::default()
        };
        assert_eq!(
            filtered_offers(&catalog, Family::Fabric, ChannelFilter::Release, ""),
            vec![2]
        );
        assert_eq!(
            filtered_offers(&catalog, Family::Fabric, ChannelFilter::Snapshot, "PREVIEW"),
            vec![3]
        );
        assert!(filtered_offers(&catalog, Family::Saturn, ChannelFilter::All, "").is_empty());
    }

    #[test]
    fn native_filters_do_not_invent_other_versions() {
        assert!(native_matches_filter("26.3", "0.1.0", ChannelFilter::Release, "26.3"));
        assert!(native_matches_filter("26.3", "0.1.0", ChannelFilter::All, "SATURN"));
        assert!(!native_matches_filter("26.3", "0.1.0", ChannelFilter::Snapshot, ""));
        assert!(!native_matches_filter("26.3", "0.1.0", ChannelFilter::Release, "1.21"));
        assert!(native_matches_filter("26w03a", "0.1.0", ChannelFilter::Snapshot, ""));
        assert!(!native_matches_filter("26.3", "0.1.0", ChannelFilter::Historical, ""));
    }

    #[test]
    fn external_pool_paths_are_not_rewritten_as_store_paths() {
        let store = Store::with_root(PathBuf::from("test-library"));
        let source = Source::External(PathBuf::from("existing-minecraft"));
        let mc = source.minecraft(&store);
        assert_eq!(
            mc.versions_dir(),
            PathBuf::from("existing-minecraft/versions")
        );
        assert_eq!(
            Source::Store.minecraft(&store).versions_dir(),
            store.versions()
        );
    }
}

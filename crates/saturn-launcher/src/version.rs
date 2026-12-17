//! Reading a version profile out of a `.minecraft` folder.
//!
//! The shape here is Mojang's, with one wrinkle that matters: Fabric and other
//! loaders ship a profile whose `inheritsFrom` points at the vanilla version, and
//! you have to merge the two before anything is launchable. Merging is shallow
//! for scalars (child wins) and additive for arrays (libraries, arguments).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum VersionError {
    #[error("no such version installed: {0}")]
    NotFound(String),
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("bad JSON in {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("inheritance loop at {0}")]
    Loop(String),
    #[error("unsafe version or library path: {0}")]
    UnsafePath(String),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    /// Feature gates, e.g. `{"is_demo_user": true}`. Mojang uses them for
    /// `--demo`, `--width/--height` and `--quickPlay*`; the value is the state
    /// the feature must be in, not a suggestion.
    #[serde(default)]
    pub features: Option<BTreeMap<String, serde_json::Value>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsRule {
    pub name: Option<String>,
    pub version: Option<String>,
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDownloads {
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: Option<BTreeMap<String, Artifact>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Artifact {
    pub path: Option<String>,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub name: String,
    pub downloads: Option<LibraryDownloads>,
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
    #[serde(default)]
    pub natives: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub extract: Option<Extract>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<serde_json::Value>,
    #[serde(default)]
    pub jvm: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndexRef {
    pub id: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub total_size: Option<u64>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersion {
    pub component: Option<String>,
    #[serde(default, deserialize_with = "de_major_version")]
    pub major_version: Option<u32>,
}

/// Parse `javaVersion.majorVersion` from either an integer or a float.
///
/// Mojang's own version manifests write `"majorVersion": 21`, but profiles written
/// by third-party installers (and some older launcher exports) write `21.0`. Serde
/// rejects the float against a plain `Option<u32>`, and because `scan()` filters
/// out versions that fail to resolve, the whole version silently disappears from
/// the list rather than reporting an error.
///
/// Found on this machine: `d`, `Fabric 1.21.11` and `Sodium Balanced 1.1` were all
/// invisible to `saturn list` for exactly this reason.
fn de_major_version<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{self, Visitor};
    use std::fmt;

    struct MajorVersionVisitor;

    impl<'de> Visitor<'de> for MajorVersionVisitor {
        type Value = Option<u32>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an integer or float Java major version, or null")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            u32::try_from(v)
                .map(Some)
                .map_err(|_| E::custom(format!("java major version {v} out of range")))
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            if v < 0 {
                return Err(E::custom(format!("negative java major version {v}")));
            }
            u32::try_from(v)
                .map(Some)
                .map_err(|_| E::custom(format!("java major version {v} out of range")))
        }

        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
            // 21.0 -> 21. Reject anything with a real fractional part rather than
            // truncating: a value like 21.5 is a malformed manifest, not a hint.
            if !v.is_finite() || v < 0.0 {
                return Err(E::custom(format!("invalid java major version {v}")));
            }
            let rounded = v.round();
            if (v - rounded).abs() > f64::EPSILON {
                return Err(E::custom(format!(
                    "java major version {v} is not a whole number"
                )));
            }
            u32::try_from(rounded as u64)
                .map(Some)
                .map_err(|_| E::custom(format!("java major version {v} out of range")))
        }
    }

    deserializer.deserialize_any(MajorVersionVisitor)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionJson {
    pub id: String,
    #[serde(default)]
    pub inherits_from: Option<String>,
    #[serde(default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(default)]
    pub java_version: Option<JavaVersion>,
    #[serde(default, rename = "type")]
    pub type_: Option<String>,
}

/// A version with its inheritance chain already flattened.
#[derive(Debug, Clone)]
pub struct ResolvedVersion {
    pub id: String,
    pub main_class: String,
    pub libraries: Vec<Library>,
    pub arguments: Arguments,
    pub legacy_arguments: Option<String>,
    pub asset_index_id: String,
    pub version_type: String,
    pub java_major: Option<u32>,
    /// Which client this profile starts, worked out from the merged chain.
    pub loader: Loader,
    /// The vanilla version this profile runs on, which for a loader profile is
    /// the one it inherits from. A list that shows `fabric-loader-0.16.9-1.21.1`
    /// as its own game version is the thing that makes a version picker murky.
    pub game_version: String,
    /// Every jar that has to exist before launch, in classpath order.
    pub classpath: Vec<PathBuf>,
    /// Native jars to unpack, with the extract rules for each.
    pub natives: Vec<(PathBuf, Vec<String>)>,
    pub client_jar: PathBuf,
    pub missing: Vec<String>,
}

/// The three pools a version profile is read against. Normally they are the
/// folders of one `.minecraft`, but a Saturn store keeps its profiles apart from
/// its shared jars, so the paths are fields rather than a rule.
#[derive(Debug, Clone)]
pub struct MinecraftDir {
    pub root: PathBuf,
    versions: PathBuf,
    libraries: PathBuf,
    assets: PathBuf,
}

impl MinecraftDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            libraries: root.join("libraries"),
            assets: root.join("assets"),
            versions: root.join("versions"),
            root,
        }
    }

    /// A view of the Saturn store: profiles under the store, jars and assets
    /// wherever the store's pool points, which may be another install.
    pub fn store(
        versions: impl Into<PathBuf>,
        libraries: impl Into<PathBuf>,
        assets: impl Into<PathBuf>,
    ) -> Self {
        let versions = versions.into();
        let root = versions
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            libraries: libraries.into(),
            assets: assets.into(),
            versions,
            root,
        }
    }

    /// Best guess at the user's install, matching what the official launcher uses.
    pub fn detect() -> Option<Self> {
        let candidates = [
            dirs::data_dir().map(|d| d.join(".minecraft")),
            dirs::home_dir().map(|d| d.join(".minecraft")),
            dirs::home_dir().map(|d| d.join("Library/Application Support/minecraft")),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|p| p.join("versions").is_dir())
            .map(Self::new)
    }

    pub fn versions_dir(&self) -> PathBuf {
        self.versions.clone()
    }

    pub fn libraries_dir(&self) -> PathBuf {
        self.libraries.clone()
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.assets.clone()
    }

    /// Installed version ids, newest-looking first.
    ///
    /// A folder only counts when it holds a profile that reads as one. Official
    /// and loader installs leave behind siblings like
    /// `fabric-loader-…-natives` and half-written names, and treating those as
    /// versions is how a version list turns into a junk drawer.
    pub fn installed(&self) -> Vec<String> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(self.versions_dir()) else {
            return out;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !entry.path().join(format!("{name}.json")).is_file() {
                continue;
            }
            if self
                .load_json(&name)
                .ok()
                .filter(|j| j.id == name)
                .is_none()
            {
                continue;
            }
            out.push(name);
        }
        // Newest version first, so 26.3 sits above 1.12.2 rather than
        // alphabetically beside it.
        out.sort_by(|a, b| version_key(b).cmp(&version_key(a)));
        out
    }

    fn load_json(&self, id: &str) -> Result<VersionJson, VersionError> {
        if !crate::store::is_safe_segment(id) {
            return Err(VersionError::UnsafePath(id.into()));
        }
        let path = self.versions_dir().join(id).join(format!("{id}.json"));
        let raw = std::fs::read_to_string(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                VersionError::NotFound(id.to_string())
            } else {
                VersionError::Io {
                    path: path.clone(),
                    source: e,
                }
            }
        })?;
        serde_json::from_str(&raw).map_err(|e| VersionError::Json { path, source: e })
    }

    /// Flatten `inheritsFrom` into one profile and work out the classpath.
    pub fn resolve(&self, id: &str) -> Result<ResolvedVersion, VersionError> {
        let mut chain: Vec<VersionJson> = Vec::new();
        let mut seen = Vec::new();
        let mut cursor = Some(id.to_string());

        while let Some(current) = cursor {
            if seen.contains(&current) || seen.len() >= 32 {
                return Err(VersionError::Loop(current));
            }
            seen.push(current.clone());
            let json = self.load_json(&current)?;
            cursor = json.inherits_from.clone();
            chain.push(json);
        }

        // Base first, then each child on top.
        chain.reverse();

        let mut main_class = None;
        let mut libraries: Vec<Library> = Vec::new();
        let mut game_args: Vec<serde_json::Value> = Vec::new();
        let mut jvm_args: Vec<serde_json::Value> = Vec::new();
        let mut legacy_arguments = None;
        let mut asset_index_id = None;
        let mut version_type = None;
        let mut java_major = None;

        for json in &chain {
            if let Some(mc) = &json.main_class {
                main_class = Some(mc.clone());
            }
            for library in &json.libraries {
                let key = library_key(&library.name);
                libraries.retain(|previous| library_key(&previous.name) != key);
                libraries.push(library.clone());
            }
            if let Some(args) = &json.arguments {
                game_args.extend(args.game.iter().cloned());
                jvm_args.extend(args.jvm.iter().cloned());
            }
            if let Some(legacy) = &json.minecraft_arguments {
                legacy_arguments = Some(legacy.clone());
            }
            if let Some(ai) = &json.asset_index {
                asset_index_id = Some(ai.id.clone());
            }
            if let Some(t) = &json.type_ {
                version_type = Some(t.clone());
            }
            if let Some(jv) = &json.java_version {
                if let Some(major) = jv.major_version {
                    java_major = Some(major);
                }
            }
        }

        let mut classpath = Vec::new();
        let mut natives = Vec::new();
        let mut missing = Vec::new();

        for lib in &libraries {
            if !rules_allow(lib.rules.as_deref()) {
                continue;
            }

            // Native classifier (LWJGL etc.) — unpacked, not classpathed.
            if let Some(native_map) = &lib.natives {
                if let Some(classifier_tpl) = native_map.get(os_name()) {
                    let classifier = classifier_tpl.replace("${arch}", arch_bits());
                    if let Some(dl) = &lib.downloads {
                        if let Some(cls) = &dl.classifiers {
                            if let Some(art) = cls.get(&classifier) {
                                let relative = artifact_path(art, &lib.name);
                                if !safe_library_path(&relative) {
                                    return Err(VersionError::UnsafePath(
                                        relative.display().to_string(),
                                    ));
                                }
                                let path = self.libraries_dir().join(relative);
                                if path.is_file() {
                                    let exclude = lib
                                        .extract
                                        .as_ref()
                                        .map(|e| e.exclude.clone())
                                        .unwrap_or_default();
                                    natives.push((path, exclude));
                                } else {
                                    missing.push(format!("{} (native)", lib.name));
                                }
                            }
                        }
                    }
                }
            }

            let relative = match lib.downloads.as_ref().and_then(|dl| dl.artifact.as_ref()) {
                Some(art) => Some(artifact_path(art, &lib.name)),
                None if lib.downloads.is_none() => maven_path(&lib.name),
                None => None,
            };
            if let Some(relative) = relative {
                if !safe_library_path(&relative) {
                    return Err(VersionError::UnsafePath(relative.display().to_string()));
                }
                let path = self.libraries_dir().join(relative);
                if path.is_file() {
                    classpath.push(path);
                } else {
                    missing.push(lib.name.clone());
                }
            } else if lib.downloads.is_none() {
                missing.push(format!("{} (invalid coordinate)", lib.name));
            }
        }

        // A loader profile (Fabric) has no jar of its own; it runs the vanilla
        // jar from the version it inherits. Walk the chain for the nearest jar.
        let mut client_jar = self.versions_dir().join(id).join(format!("{id}.jar"));
        if !client_jar.is_file() {
            for json in chain.iter().rev() {
                let candidate = self
                    .versions_dir()
                    .join(&json.id)
                    .join(format!("{}.jar", json.id));
                if candidate.is_file() {
                    client_jar = candidate;
                    break;
                }
            }
        }
        if !client_jar.is_file() {
            missing.push(format!("{id}.jar (client)"));
        }
        classpath.push(client_jar.clone());

        // Named from the whole merged chain: a Fabric profile inherits vanilla's
        // main class only until its own line lands on top.
        let loader = Loader::detect(id, main_class.as_deref().unwrap_or_default(), &libraries);
        // The bottom of the chain is the vanilla build, however deep the
        // inheritance goes.
        let game_version = chain
            .first()
            .map(|j| j.id.clone())
            .unwrap_or_else(|| id.to_string());

        Ok(ResolvedVersion {
            id: id.to_string(),
            game_version,
            main_class: main_class.unwrap_or_else(|| "net.minecraft.client.main.Main".into()),
            libraries,
            arguments: Arguments {
                game: game_args,
                jvm: jvm_args,
            },
            legacy_arguments,
            asset_index_id: asset_index_id.unwrap_or_else(|| "legacy".into()),
            version_type: version_type.unwrap_or_else(|| "release".into()),
            java_major,
            loader,
            classpath,
            natives,
            client_jar,
            missing,
        })
    }
}

/// Mojang's rule evaluation: absent rules means allowed; otherwise the last
/// matching rule wins.
///
/// `enabled` is the launcher's feature set, matched against each rule's
/// `features` map. Libraries rarely use feature rules, so [`rules_allow`]
/// covers that case with an empty set.
pub fn rules_allow(rules: Option<&[Rule]>) -> bool {
    rules_allow_with(rules, &BTreeSet::new())
}

pub fn rules_allow_with(rules: Option<&[Rule]>, enabled: &BTreeSet<String>) -> bool {
    let Some(rules) = rules else { return true };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        if rule_matches_with(rule, enabled) {
            allowed = rule.action == "allow";
        }
    }
    allowed
}

fn rule_matches_with(rule: &Rule, enabled: &BTreeSet<String>) -> bool {
    if !os_matches(rule) {
        return false;
    }
    // A rule naming a feature the launcher has not switched on does not apply.
    // Treating it as a match is what made every launch land in demo mode: the
    // profile gates `--demo` behind `is_demo_user`, which nothing enables.
    if let Some(features) = &rule.features {
        for (name, want) in features {
            let expected = match want {
                serde_json::Value::Bool(b) => *b,
                _ => true,
            };
            if enabled.contains(name.as_str()) != expected {
                return false;
            }
        }
    }
    true
}

fn os_matches(rule: &Rule) -> bool {
    let Some(os) = &rule.os else { return true };
    if let Some(name) = &os.name {
        if name != os_name() {
            return false;
        }
    }
    if let Some(arch) = &os.arch {
        let want = if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else {
            "x86"
        };
        if arch != want {
            return false;
        }
    }
    true
}

pub fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

fn arch_bits() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "64"
    } else {
        "32"
    }
}

/// Which client a profile actually starts.
///
/// Deciding this from `main_class` alone is what made every modded profile look
/// like a guess: Forge's modern profiles enter through a bootstrap launcher that
/// does not say "forge" at all. The library coordinates are the reliable signal,
/// because a loader always ships its own artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
    LiteLoader,
    OptiFine,
    /// A profile whose name we cannot place, kept visible rather than mislabeled.
    Other,
}

impl Loader {
    pub fn label(self) -> &'static str {
        match self {
            Loader::Vanilla => "Vanilla",
            Loader::Fabric => "Fabric",
            Loader::Quilt => "Quilt",
            Loader::Forge => "Forge",
            Loader::NeoForge => "NeoForge",
            Loader::LiteLoader => "LiteLoader",
            Loader::OptiFine => "OptiFine",
            Loader::Other => "Unknown",
        }
    }

    pub fn is_modded(self) -> bool {
        !matches!(self, Loader::Vanilla)
    }

    /// Identify a profile from what it runs and what it loads.
    pub fn detect(id: &str, main_class: &str, libraries: &[Library]) -> Loader {
        // The id is strongest for OptiFine, which rides on top of another
        // profile and keeps its main class.
        let id = id.to_ascii_lowercase();
        let main_class = main_class.to_ascii_lowercase();
        let mut names: String = libraries
            .iter()
            .map(|l| l.name.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        names.push(' ');

        let has = |needle: &str| names.contains(needle);

        if main_class.contains("neoforged") || has("net.neoforged") || id.contains("neoforge") {
            Loader::NeoForge
        } else if main_class.contains("minecraftforge")
            || has("net.minecraftforge")
            || id.contains("forge")
        {
            Loader::Forge
        } else if main_class.contains("quiltmc")
            || has("org.quiltmc.quilt_loader")
            || id.contains("quilt")
        {
            Loader::Quilt
        } else if main_class.contains("fabricmc")
            || has("net.fabricmc.fabric-loader")
            || id.contains("fabric")
        {
            Loader::Fabric
        } else if main_class.contains("liteloader")
            || has("com.mumfrey")
            || id.contains("liteloader")
        {
            Loader::LiteLoader
        } else if id.contains("optifine") || has("optifine") {
            Loader::OptiFine
        } else if main_class.contains("minecraft.client.main") || main_class.is_empty() {
            Loader::Vanilla
        } else {
            Loader::Other
        }
    }
}

/// A sort key that puts 26.3 above 1.21.1 above 1.10 above 1.9.
///
/// Minecraft ids are dotted numbers that do not order lexically — `1.9` would
/// sort newer than `1.10` — so each segment is compared as a number, with the
/// text after it (`a` in `1.20.1-a`) as the tie-break. ids that do not start
/// with a digit are pre-release shapes and land below releases.
pub fn version_key(id: &str) -> (u8, Vec<(bool, u64, String)>) {
    let id = id.trim();
    let rank = if id.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        2
    } else {
        1
    };
    let segments = id
        .split('.')
        .map(|segment| {
            let digits: String = segment.chars().take_while(|c| c.is_ascii_digit()).collect();
            let rest = segment[digits.len()..].to_ascii_lowercase();
            (digits.is_empty(), digits.parse::<u64>().unwrap_or(0), rest)
        })
        .collect();
    (rank, segments)
}

/// Newest first, then by name for ids that key the same.
pub fn sort_versions(ids: &mut [String]) {
    ids.sort_by(|a, b| version_key(b).cmp(&version_key(a)).then_with(|| b.cmp(a)));
}

fn library_key(coordinate: &str) -> String {
    let (coordinate, extension) = coordinate.split_once('@').unwrap_or((coordinate, "jar"));
    let mut parts = coordinate.split(':');
    format!(
        "{}:{}:{}:{extension}",
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.nth(1).unwrap_or("")
    )
}

pub fn safe_library_path(path: &std::path::Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && !path.to_string_lossy().contains([':', '\0'])
        && (cfg!(windows) || !path.to_string_lossy().contains('\\'))
        && path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

pub fn maven_path(coordinate: &str) -> Option<PathBuf> {
    let (coordinate, extension) = coordinate.split_once('@').unwrap_or((coordinate, "jar"));
    let parts: Vec<_> = coordinate.split(':').collect();
    if !(3..=4).contains(&parts.len())
        || extension.is_empty()
        || !extension.chars().all(|c| c.is_ascii_alphanumeric())
        || parts.iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || !part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
        })
    {
        return None;
    }
    let classifier = parts.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    let path = PathBuf::from(format!(
        "{}/{}/{}/{}-{}{classifier}.{extension}",
        parts[0].replace('.', "/"),
        parts[1],
        parts[2],
        parts[1],
        parts[2]
    ));
    safe_library_path(&path).then_some(path)
}

/// `downloads.artifact.path` is usually present; fall back to deriving it from
/// the Maven coordinate `group:artifact:version[:classifier]`.
pub fn artifact_path(art: &Artifact, coord: &str) -> PathBuf {
    if let Some(p) = &art.path {
        return PathBuf::from(p);
    }
    maven_path(coord).unwrap_or_else(|| PathBuf::from(coord))
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn coordinate_paths_support_classifiers_and_reject_traversal() {
        assert_eq!(
            maven_path("a.b:c:1:natives@zip"),
            Some(PathBuf::from("a/b/c/1/c-1-natives.zip"))
        );
        for bad in ["a:b", "a:../x:1", "a:b:../../x", "a:b:1@../exe"] {
            assert!(maven_path(bad).is_none());
        }
        assert!(!safe_library_path(std::path::Path::new("../escape.jar")));
        assert!(!safe_library_path(std::path::Path::new("C:/escape.jar")));
        assert_eq!(library_key("a:b:1"), library_key("a:b:2"));
        assert_ne!(library_key("a:b:1:native"), library_key("a:b:1"));
    }

    #[test]
    fn missing_maven_library_is_reported_not_silently_dropped() {
        let root = std::env::temp_dir().join(format!("saturn-maven-test-{}", std::process::id()));
        let mc = MinecraftDir::new(&root);
        let dir = mc.versions_dir().join("fixture");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fixture.json"), r#"{"id":"fixture","mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}]}"#).unwrap();
        let resolved = mc.resolve("fixture").unwrap();
        assert!(
            resolved
                .missing
                .contains(&"net.fabricmc:fabric-loader:0.16.9".into())
        );
        assert_eq!(resolved.loader, Loader::Fabric);
        std::fs::remove_dir_all(root).unwrap();
    }
}

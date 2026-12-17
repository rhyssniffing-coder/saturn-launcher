//! Java mod services. All network/file work runs on a caller-owned worker.
//! Provider credentials never travel to file hosts; staged jars are published
//! without replacing another mod. Native Saturn packs are a separate feature.

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MODRINTH: &str = "https://api.modrinth.com/v2";
const CURSEFORGE: &str = "https://api.curseforge.com/v1";
const MAX_JAR: u64 = 256 * 1024 * 1024;
const PAGE_SIZE: u32 = 20;
static INSTALL_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Modrinth,
    CurseForge,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Modrinth => "Modrinth",
            Self::CurseForge => "CurseForge",
        }
    }
    fn base(self) -> &'static str {
        match self {
            Self::Modrinth => MODRINTH,
            Self::CurseForge => CURSEFORGE,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    pub provider: Provider,
    pub query: String,
    pub game_version: String,
    pub loader: String,
    pub category: String,
    pub offset: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub icon_url: String,
    pub web_url: String,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub projects: Vec<Project>,
    pub total: u64,
}

/// One downloadable build of a project that fits the active profile.
#[derive(Debug, Clone, Default)]
pub struct ModVersion {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub release_type: String,
    pub published: String,
    pub downloads: u64,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct ModProgress {
    pub label: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone)]
pub struct InstalledMod {
    pub name: String,
    pub filename: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub provider: Option<Provider>,
    /// The provider's project id when the launcher installed this file.
    pub project: Option<String>,
    pub version: Option<String>,
    pub version_name: Option<String>,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Receipt {
    provider: Provider,
    project: String,
    version: String,
    #[serde(default)]
    version_name: String,
    name: String,
    filename: String,
    sha1: String,
    #[serde(default)]
    icon_url: String,
}

struct FilePlan {
    receipt: Receipt,
    url: String,
    size: u64,
}

fn validate_query(query: &SearchQuery) -> Result<(), String> {
    if query.game_version.is_empty()
        || !matches!(
            query.loader.as_str(),
            "fabric" | "forge" | "neoforge" | "quilt"
        )
    {
        return Err("Select a Fabric, Forge, NeoForge or Quilt profile first.".into());
    }
    if query.query.len() > 256
        || query.game_version.len() > 64
        || query.category.len() > 64
        || query.offset > 10_000
    {
        return Err("Search filters are too long.".into());
    }
    Ok(())
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("SaturnLauncher/0.1 (desktop mod manager)")
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

fn api(
    http: &Client,
    provider: Provider,
    route: &str,
    params: &[(String, String)],
) -> Result<Value, String> {
    let mut request = http
        .get(format!("{}{route}", provider.base()))
        .query(params);
    if provider == Provider::CurseForge {
        let key = std::env::var("SATURN_CURSEFORGE_API_KEY").ok().filter(|key| !key.trim().is_empty())
            .ok_or("CurseForge requires an API key. Set SATURN_CURSEFORGE_API_KEY before opening the launcher, or use Modrinth.")?;
        request = request.header("x-api-key", key);
    }
    let mut response = request
        .send()
        .map_err(|e| format!("{} is unreachable: {e}", provider.label()))?;
    if !response.status().is_success() {
        return Err(format!(
            "{} returned HTTP {}.{}",
            provider.label(),
            response.status(),
            if response.status().as_u16() == 429 {
                " Try again later."
            } else {
                ""
            }
        ));
    }
    let mut bytes = Vec::new();
    (&mut response)
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("The mod service returned an oversized response.".into());
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("Could not read {}'s response: {e}", provider.label()))
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}
fn identifier(id: &str) -> Result<&str, String> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("The mod service returned an invalid project identifier.".into());
    }
    Ok(id)
}

fn facets(query: &SearchQuery) -> String {
    let mut facets = vec![
        vec!["project_type:mod".to_owned()],
        vec![format!("versions:{}", query.game_version)],
        vec![format!("categories:{}", query.loader)],
        vec!["client_side:required".into(), "client_side:optional".into()],
    ];
    if !query.category.is_empty() {
        facets.push(vec![format!("categories:{}", query.category)]);
    }
    json!(facets).to_string()
}

fn cf_loader(loader: &str) -> Result<u32, String> {
    match loader {
        "forge" => Ok(1),
        "fabric" => Ok(4),
        "quilt" => Ok(5),
        "neoforge" => Ok(6),
        _ => Err("Choose a compatible mod loader.".into()),
    }
}

pub fn search(query: &SearchQuery) -> Result<SearchResults, String> {
    validate_query(query)?;
    let http = client()?;
    match query.provider {
        Provider::Modrinth => {
            let value = api(
                &http,
                query.provider,
                "/search",
                &[
                    ("query".into(), query.query.clone()),
                    ("facets".into(), facets(query)),
                    ("index".into(), "downloads".into()),
                    ("limit".into(), PAGE_SIZE.to_string()),
                    ("offset".into(), query.offset.to_string()),
                ],
            )?;
            let projects = value["hits"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|hit| {
                    let id = text(hit, "project_id");
                    Project {
                        web_url: format!("https://modrinth.com/mod/{id}"),
                        id,
                        title: text(hit, "title"),
                        description: text(hit, "description"),
                        author: text(hit, "author"),
                        icon_url: text(hit, "icon_url"),
                        downloads: hit["downloads"].as_u64().unwrap_or(0),
                    }
                })
                .collect();
            Ok(SearchResults {
                projects,
                total: value["total_hits"].as_u64().unwrap_or(0),
            })
        }
        Provider::CurseForge => {
            let mut params = vec![
                ("gameId".into(), "432".into()),
                ("classId".into(), "6".into()),
                ("searchFilter".into(), query.query.clone()),
                ("gameVersion".into(), query.game_version.clone()),
                (
                    "modLoaderType".into(),
                    cf_loader(&query.loader)?.to_string(),
                ),
                ("sortField".into(), "6".into()),
                ("sortOrder".into(), "desc".into()),
                ("pageSize".into(), PAGE_SIZE.to_string()),
                ("index".into(), query.offset.to_string()),
            ];
            if !query.category.is_empty() {
                let category = query
                    .category
                    .parse::<u32>()
                    .map_err(|_| "CurseForge categories use numeric category IDs.")?;
                params.push(("categoryId".into(), category.to_string()));
            }
            let value = api(&http, query.provider, "/mods/search", &params)?;
            let projects = value["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|hit| hit["isAvailable"].as_bool() != Some(false))
                .map(|hit| Project {
                    id: hit["id"].as_u64().unwrap_or(0).to_string(),
                    title: text(hit, "name"),
                    description: text(hit, "summary"),
                    author: hit["authors"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|a| text(a, "name"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    downloads: hit["downloadCount"].as_f64().unwrap_or(0.0) as u64,
                    icon_url: text(&hit["logo"], "url"),
                    web_url: text(&hit["links"], "websiteUrl"),
                })
                .collect();
            Ok(SearchResults {
                projects,
                total: value["pagination"]["totalCount"].as_u64().unwrap_or(0),
            })
        }
    }
}

/// The builds of `project` that fit the active profile, newest first. The
/// provider filters by loader and game version, so every row can be offered
/// with confidence; a project with no such build returns an empty list.
pub fn list_versions(query: &SearchQuery, project: &str) -> Result<Vec<ModVersion>, String> {
    validate_query(query)?;
    identifier(project)?;
    let http = client()?;
    match query.provider {
        Provider::Modrinth => {
            let value = api(
                &http,
                query.provider,
                &format!("/project/{project}/version"),
                &[
                    ("loaders".into(), json!([query.loader]).to_string()),
                    (
                        "game_versions".into(),
                        json!([query.game_version]).to_string(),
                    ),
                ],
            )?;
            Ok(mr_versions(&value, query))
        }
        Provider::CurseForge => {
            let value = api(
                &http,
                query.provider,
                &format!("/mods/{project}/files"),
                &[
                    ("gameVersion".into(), query.game_version.clone()),
                    (
                        "modLoaderType".into(),
                        cf_loader(&query.loader)?.to_string(),
                    ),
                    ("pageSize".into(), "50".into()),
                ],
            )?;
            Ok(cf_versions(&value["data"], query))
        }
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn mr_versions(value: &Value, query: &SearchQuery) -> Vec<ModVersion> {
    let mut versions: Vec<ModVersion> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter(|version| mr_compatible(version, query))
        .filter_map(|version| {
            let files = version["files"].as_array()?;
            let file = files
                .iter()
                .find(|file| file["primary"].as_bool() == Some(true))
                .or_else(|| files.first())?;
            let number = text(version, "version_number");
            let name = if number.is_empty() {
                text(version, "name")
            } else {
                number
            };
            Some(ModVersion {
                id: text(version, "id"),
                name,
                file_name: text(file, "filename"),
                game_versions: strings(&version["game_versions"]),
                loaders: strings(&version["loaders"]),
                release_type: text(version, "version_type"),
                published: text(version, "date_published"),
                downloads: version["downloads"].as_u64().unwrap_or(0),
                size: file["size"].as_u64().unwrap_or(0),
            })
        })
        .filter(|version| !version.id.is_empty() && !version.file_name.is_empty())
        .collect();
    versions.sort_by(|a, b| b.published.cmp(&a.published));
    versions.truncate(40);
    versions
}

fn cf_versions(value: &Value, query: &SearchQuery) -> Vec<ModVersion> {
    let mut versions: Vec<ModVersion> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter(|file| cf_compatible(file, query))
        .filter_map(|file| {
            let id = file["id"].as_u64()?.to_string();
            let file_name = text(file, "fileName");
            let display_name = text(file, "displayName");
            Some(ModVersion {
                id,
                name: if display_name.is_empty() {
                    file_name.clone()
                } else {
                    display_name
                },
                file_name,
                game_versions: strings(&file["gameVersions"]),
                loaders: vec![query.loader.clone()],
                release_type: match file["releaseType"].as_u64() {
                    Some(2) => "beta".into(),
                    Some(3) => "alpha".into(),
                    _ => "release".into(),
                },
                published: text(file, "fileDate"),
                downloads: file["downloadCount"].as_u64().unwrap_or(0),
                size: file["fileLength"].as_u64().unwrap_or(0),
            })
        })
        .filter(|version| !version.file_name.is_empty())
        .collect();
    versions.sort_by(|a, b| b.published.cmp(&a.published));
    versions.truncate(40);
    versions
}

fn mr_compatible(version: &Value, query: &SearchQuery) -> bool {    version["game_versions"].as_array().is_some_and(|v| {
        v.iter()
            .any(|v| v.as_str() == Some(query.game_version.as_str()))
    }) && version["loaders"]
        .as_array()
        .is_some_and(|v| v.iter().any(|v| v.as_str() == Some(query.loader.as_str())))
}

fn cf_compatible(file: &Value, query: &SearchQuery) -> bool {
    let Some(versions) = file["gameVersions"].as_array() else {
        return false;
    };
    file["isAvailable"].as_bool() != Some(false)
        && file["isServerPack"].as_bool() != Some(true)
        && versions
            .iter()
            .any(|v| v.as_str() == Some(query.game_version.as_str()))
        && versions
            .iter()
            .filter_map(Value::as_str)
            .any(|v| v.eq_ignore_ascii_case(&query.loader))
}

fn safe_filename(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 180
        && !name.starts_with('.')
        && name.ends_with(".jar")
        && !name.contains(['/', '\\', ':', '<', '>', '|', '?', '*', '"'])
        && !name.chars().any(char::is_control)
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

fn make_plan(
    provider: Provider,
    project: &str,
    version: &str,
    version_name: &str,
    name: &str,
    icon_url: &str,
    file: &Value,
) -> Result<FilePlan, String> {
    let (filename, url, hash, size) = if provider == Provider::Modrinth {
        (
            text(file, "filename"),
            text(file, "url"),
            text(&file["hashes"], "sha1"),
            file["size"].as_u64(),
        )
    } else {
        let hash = file["hashes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|hash| hash["algo"].as_u64() == Some(1))
            .map(|hash| text(hash, "value"))
            .unwrap_or_default();
        (
            text(file, "fileName"),
            text(file, "downloadUrl"),
            hash,
            file["fileLength"].as_u64(),
        )
    };
    let size = size.ok_or("The mod file has no declared size.")?;
    if !safe_filename(&filename)
        || size == 0
        || size > MAX_JAR
        || hash.len() != 40
        || !hash.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(format!(
            "{name} does not provide a safe, size-bounded, SHA-1 verified Java mod file."
        ));
    }
    if url.is_empty() {
        return Err(format!(
            "{name} does not allow direct downloads through the API. Open its project page to install manually."
        ));
    }
    validate_download_url(provider, &url)?;
    Ok(FilePlan {
        receipt: Receipt {
            provider,
            project: project.into(),
            version: version.into(),
            version_name: version_name.into(),
            name: name.into(),
            filename,
            sha1: hash.to_ascii_lowercase(),
            icon_url: icon_url.into(),
        },
        url,
        size,
    })
}

struct Planner<'a> {
    http: Client,
    query: &'a SearchQuery,
    selected: HashMap<String, String>,
    visiting: HashSet<String>,
    files: Vec<FilePlan>,
}

impl Planner<'_> {
    fn visit(&mut self, project: &str, pinned: Option<&str>, depth: usize) -> Result<(), String> {
        identifier(project)?;
        if depth > 12 || self.selected.len() >= 96 {
            return Err("This mod's required dependency tree is too large.".into());
        }
        if let Some(version) = self.selected.get(project) {
            if pinned.is_some_and(|p| p != version) {
                return Err(format!("Conflicting required versions for mod {project}."));
            }
            return Ok(());
        }
        if !self.visiting.insert(project.into()) {
            return Err(format!("Dependency cycle detected at mod {project}."));
        }
        match self.query.provider {
            Provider::Modrinth => self.visit_mr(project, pinned, depth)?,
            Provider::CurseForge => self.visit_cf(project, pinned, depth)?,
        }
        self.visiting.remove(project);
        Ok(())
    }

    fn visit_mr(
        &mut self,
        project: &str,
        pinned: Option<&str>,
        depth: usize,
    ) -> Result<(), String> {
        let details = api(
            &self.http,
            Provider::Modrinth,
            &format!("/project/{project}"),
            &[],
        )?;
        if details["project_type"].as_str() != Some("mod")
            || details["client_side"].as_str() == Some("unsupported")
        {
            return Err(format!("{project} is not a client-compatible Java mod."));
        }
        let version = if let Some(id) = pinned {
            identifier(id)?;
            api(
                &self.http,
                Provider::Modrinth,
                &format!("/version/{id}"),
                &[],
            )?
        } else {
            let versions = api(
                &self.http,
                Provider::Modrinth,
                &format!("/project/{project}/version"),
                &[
                    ("loaders".into(), json!([self.query.loader]).to_string()),
                    (
                        "game_versions".into(),
                        json!([self.query.game_version]).to_string(),
                    ),
                ],
            )?;
            versions
                .as_array()
                .into_iter()
                .flatten()
                .find(|version| mr_compatible(version, self.query))
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "No {} build of {project} supports Minecraft {}.",
                        self.query.loader, self.query.game_version
                    )
                })?
        };
        if !mr_compatible(&version, self.query) || version["project_id"].as_str() != Some(project) {
            return Err(format!(
                "A required version of {project} does not match this profile."
            ));
        }
        let id = text(&version, "id");
        let candidates: Vec<_> = version["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|f| safe_filename(&text(f, "filename")))
            .collect();
        let file = candidates
            .iter()
            .find(|f| f["primary"].as_bool() == Some(true))
            .copied()
            .or_else(|| candidates.first().copied())
            .ok_or_else(|| format!("{project} has no Java mod file."))?;
        let plan = make_plan(
            Provider::Modrinth,
            project,
            &id,
            &text(&version, "version_number"),
            &text(&details, "title"),
            &text(&details, "icon_url"),
            file,
        )?;
        for dependency in version["dependencies"].as_array().into_iter().flatten() {
            if dependency["dependency_type"].as_str() != Some("required") {
                continue;
            }
            let mut dep_project = text(dependency, "project_id");
            let dep_version = text(dependency, "version_id");
            if dep_project.is_empty() && !dep_version.is_empty() {
                identifier(&dep_version)?;
                dep_project = text(
                    &api(
                        &self.http,
                        Provider::Modrinth,
                        &format!("/version/{dep_version}"),
                        &[],
                    )?,
                    "project_id",
                );
            }
            if dep_project.is_empty() {
                return Err(format!(
                    "{project} requires an unnamed dependency; install it manually."
                ));
            }
            self.visit(
                &dep_project,
                (!dep_version.is_empty()).then_some(dep_version.as_str()),
                depth + 1,
            )?;
        }
        self.selected.insert(project.into(), id);
        self.files.push(plan);
        Ok(())
    }

    fn visit_cf(
        &mut self,
        project: &str,
        pinned: Option<&str>,
        depth: usize,
    ) -> Result<(), String> {
        let details = api(
            &self.http,
            Provider::CurseForge,
            &format!("/mods/{project}"),
            &[],
        )?;
        let details = &details["data"];
        if details["classId"].as_u64() != Some(6) || details["isAvailable"].as_bool() == Some(false)
        {
            return Err(format!("{project} is not an available Java mod."));
        }
        let file = if let Some(id) = pinned {
            identifier(id)?;
            api(
                &self.http,
                Provider::CurseForge,
                &format!("/mods/{project}/files/{id}"),
                &[],
            )?["data"]
                .clone()
        } else {
            let files = api(
                &self.http,
                Provider::CurseForge,
                &format!("/mods/{project}/files"),
                &[
                    ("gameVersion".into(), self.query.game_version.clone()),
                    (
                        "modLoaderType".into(),
                        cf_loader(&self.query.loader)?.to_string(),
                    ),
                    ("pageSize".into(), "50".into()),
                ],
            )?;
            files["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|file| cf_compatible(file, self.query))
                .max_by_key(|file| file["id"].as_u64())
                .cloned()
                .ok_or_else(|| format!("No compatible file for mod {project}."))?
        };
        if !cf_compatible(&file, self.query) {
            return Err(format!(
                "A required file for {project} is incompatible with this profile."
            ));
        }
        if let Some(mod_id) = file["modId"].as_u64()
            && mod_id.to_string() != project
        {
            return Err(format!(
                "The chosen file does not belong to CurseForge mod {project}."
            ));
        }
        let id = file["id"]
            .as_u64()
            .ok_or("Missing CurseForge file identifier.")?
            .to_string();
        let plan = make_plan(
            Provider::CurseForge,
            project,
            &id,
            &text(&file, "displayName"),
            &text(details, "name"),
            &text(&details["logo"], "url"),
            &file,
        )?;
        for dependency in file["dependencies"].as_array().into_iter().flatten() {
            if dependency["relationType"].as_u64() == Some(3) {
                let project = dependency["modId"]
                    .as_u64()
                    .ok_or("Missing required dependency identifier.")?
                    .to_string();
                self.visit(&project, None, depth + 1)?;
            }
        }
        self.selected.insert(project.into(), id);
        self.files.push(plan);
        Ok(())
    }
}

fn validate_download_url(provider: Provider, value: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(value).map_err(|_| "Invalid mod download URL.")?;
    let host = url.host_str().unwrap_or_default();
    let allowed = match provider {
        Provider::Modrinth => host == "cdn.modrinth.com",
        Provider::CurseForge => host.ends_with(".forgecdn.net") || host == "forgecdn.net",
    };
    if url.scheme() != "https"
        || !allowed
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|p| p != 443)
    {
        return Err("Refused a mod download outside the provider's HTTPS file hosts.".into());
    }
    Ok(url)
}

fn receipt_path(mods: &Path, name: &str) -> PathBuf {
    mods.join(".saturn").join(format!("{name}.json"))
}
fn read_receipt(mods: &Path, name: &str) -> Option<Receipt> {
    let path = receipt_path(mods, name);
    crate::instances::reject_links(&path).ok()?;
    if path.metadata().ok()?.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn local_mods(profile: &Path) -> Vec<InstalledMod> {
    let mods = profile.join("mods");
    if crate::instances::reject_links(&mods).is_err() {
        return Vec::new();
    }
    let mut entries: Vec<_> = std::fs::read_dir(&mods)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .take(4096)
        .filter_map(|entry| {
            let filename = entry.file_name().to_string_lossy().to_string();
            let canonical = filename.strip_suffix(".disabled").unwrap_or(&filename);
            if !safe_filename(canonical)
                || crate::instances::reject_links(&entry.path()).is_err()
                || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            let receipt = read_receipt(&mods, canonical);
            let (name, provider, project, version, version_name, icon_url) = match receipt {
                Some(receipt) => (
                    receipt.name,
                    Some(receipt.provider),
                    Some(receipt.project),
                    Some(receipt.version),
                    (!receipt.version_name.is_empty()).then_some(receipt.version_name),
                    (!receipt.icon_url.is_empty()).then_some(receipt.icon_url),
                ),
                None => (
                    canonical.trim_end_matches(".jar").into(),
                    None,
                    None,
                    None,
                    None,
                    None,
                ),
            };
            Some(InstalledMod {
                name,
                enabled: !filename.ends_with(".disabled"),
                filename,
                path: entry.path(),
                provider,
                project,
                version,
                version_name,
                icon_url,
            })
        })
        .collect();
    entries.sort_by_key(|entry| entry.name.to_ascii_lowercase());
    entries
}

pub fn set_enabled(profile: &Path, filename: &str, enabled: bool) -> Result<(), String> {
    let base = filename.strip_suffix(".disabled").unwrap_or(filename);
    if !safe_filename(base) || (filename != base && filename != format!("{base}.disabled")) {
        return Err("Invalid mod filename.".into());
    }
    let mods = profile.join("mods");
    let from = mods.join(filename);
    let to = mods.join(if enabled {
        base.to_owned()
    } else {
        format!("{base}.disabled")
    });
    crate::instances::reject_links(&from)?;
    crate::instances::reject_links(&to)?;
    if !from.is_file() {
        return Err("This mod file is missing.".into());
    }
    if from == to {
        return Ok(());
    }
    // hard_link refuses an existing destination on every supported platform.
    std::fs::hard_link(&from, &to)
        .map_err(|e| format!("Could not change mod state without overwriting another file: {e}"))?;
    std::fs::remove_file(&from).map_err(|e| {
        format!("The new mod link exists, but the previous name could not be removed: {e}")
    })
}

pub fn install_project(
    query: &SearchQuery,
    project: &Project,
    profile: &Path,
    on: &mut dyn FnMut(ModProgress),
) -> Result<Vec<InstalledMod>, String> {
    install_project_version(query, project, None, profile, on)
}

/// Install a chosen build (or the newest compatible one for `None`), with
/// its required dependency closure.
pub fn install_project_version(
    query: &SearchQuery,
    project: &Project,
    version: Option<&str>,
    profile: &Path,
    on: &mut dyn FnMut(ModProgress),
) -> Result<Vec<InstalledMod>, String> {
    validate_query(query)?;
    crate::instances::reject_links(profile)?;
    on(ModProgress {
        label: "Checking compatible files and dependencies".into(),
        done: 0,
        total: 0,
    });
    let mut planner = Planner {
        http: client()?,
        query,
        selected: HashMap::new(),
        visiting: HashSet::new(),
        files: Vec::new(),
    };
    planner.visit(&project.id, version, 0)?;
    let mods = profile.join("mods");
    crate::instances::reject_links(&mods)?;
    let existing = local_mods(profile);
    let mut names = HashSet::new();
    let mut owed = Vec::new();
    let mut replace_paths = HashSet::new();
    let mut obsolete = Vec::new();
    for plan in planner.files {
        if !names.insert(plan.receipt.filename.to_ascii_lowercase()) {
            return Err("Two required mods use the same filename.".into());
        }
        let target = mods.join(&plan.receipt.filename);
        crate::instances::reject_links(&target)?;
        let replacing_root = plan.receipt.project == project.id;
        // A chosen version replaces the root mod's previous build; a required
        // dependency still cannot silently change an installed version.
        let same_project: Vec<&InstalledMod> = existing
            .iter()
            .filter(|entry| {
                entry.provider == Some(plan.receipt.provider)
                    && entry.project.as_deref() == Some(plan.receipt.project.as_str())
            })
            .collect();
        if !same_project.is_empty() && !replacing_root {
            let unchanged = same_project.iter().all(|entry| {
                entry.enabled && entry.version.as_deref() == Some(plan.receipt.version.as_str())
            });
            if !unchanged {
                return Err(format!(
                    "{} already has a different or disabled version in this profile. Resolve it before installing.",
                    plan.receipt.name
                ));
            }
        }
        for entry in same_project {
            if entry.enabled && entry.version.as_deref() == Some(plan.receipt.version.as_str()) {
                continue;
            }
            if entry.filename == plan.receipt.filename {
                replace_paths.insert(entry.path.clone());
            } else {
                obsolete.push(entry.path.clone());
            }
        }
        let disabled = mods.join(format!("{}.disabled", plan.receipt.filename));
        if disabled.exists()
            && !(replacing_root
                && (replace_paths.contains(&disabled) || obsolete.contains(&disabled)))
        {
            return Err(format!(
                "{} is disabled. Enable it explicitly before installing a mod that requires it.",
                plan.receipt.name
            ));
        }
        if target.exists() {
            if crate::install::sha1_hex(&target).as_deref() == Some(plan.receipt.sha1.as_str()) {
                continue;
            }
            if !replace_paths.contains(&target) {
                return Err(format!(
                    "{} already exists with different contents; it was not replaced.",
                    plan.receipt.filename
                ));
            }
        }
        owed.push(plan);
    }
    if owed.is_empty() {
        return Ok(local_mods(profile));
    }
    std::fs::create_dir_all(&mods).map_err(|e| e.to_string())?;
    let stage = loop {
        let n = INSTALL_ID.fetch_add(1, Ordering::Relaxed);
        let path = mods.join(format!(".saturn-install-{}-{n}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    };
    let total: u64 = owed.iter().map(|plan| plan.size).sum();
    let mut done = 0;
    for plan in &owed {
        let destination = stage.join(&plan.receipt.filename);
        download(plan, &destination, &mut |n| {
            done += n;
            on(ModProgress {
                label: plan.receipt.name.clone(),
                done,
                total,
            });
        })
        .map_err(|e| {
            format!(
                "{e}. Existing mods are unchanged; staged files remain at {}",
                stage.display()
            )
        })?;
        validate_client_jar(&destination)?;
    }
    // Stage the whole dependency closure before publishing anything playable.
    let mut backups: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut published: Vec<PathBuf> = Vec::new();
    for plan in &owed {
        let target = mods.join(&plan.receipt.filename);
        crate::instances::reject_links(&target)?;
        if replace_paths.contains(&target) && target.exists() {
            let backup = stage.join(format!("replaced-{}", plan.receipt.filename));
            if let Err(error) = std::fs::rename(&target, &backup) {
                restore_replaced(&mods, &published, &backups);
                return Err(format!(
                    "Could not replace {}: {error}. Existing mods are unchanged.",
                    plan.receipt.name
                ));
            }
            backups.push((target.clone(), backup));
        }
        let source = stage.join(&plan.receipt.filename);
        if let Err(error) = std::fs::hard_link(&source, &target) {
            restore_replaced(&mods, &published, &backups);
            return Err(format!(
                "Could not install {} without replacing a file: {error}. Staged files: {}",
                plan.receipt.name,
                stage.display()
            ));
        }
        published.push(target.clone());
        crate::config::write_json_atomic(
            &receipt_path(&mods, &plan.receipt.filename),
            &serde_json::to_value(&plan.receipt).map_err(|e| e.to_string())?,
        )
        .map_err(|e| {
            format!(
                "{} is installed but its receipt could not be saved: {e}",
                plan.receipt.name
            )
        })?;
        std::fs::remove_file(source)
            .map_err(|e| format!("Mod installed; staging link remains: {e}"))?;
    }
    // The old build's file and receipt only go once the new closure is live.
    for old in obsolete {
        if published.iter().any(|target| target == &old) {
            continue;
        }
        let Some(name) = old.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let canonical = name.strip_suffix(".disabled").unwrap_or(name);
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::remove_file(receipt_path(&mods, canonical));
    }
    for (_, backup) in backups {
        let _ = std::fs::remove_file(backup);
    }
    let _ = std::fs::remove_dir(stage);
    on(ModProgress {
        label: "Mods installed".into(),
        done: total,
        total,
    });
    Ok(local_mods(profile))
}

fn restore_replaced(mods: &Path, published: &[PathBuf], backups: &[(PathBuf, PathBuf)]) {
    for target in published {
        let _ = std::fs::remove_file(target);
        if let Some(name) = target.file_name().and_then(|name| name.to_str()) {
            let canonical = name.strip_suffix(".disabled").unwrap_or(name);
            let _ = std::fs::remove_file(receipt_path(mods, canonical));
        }
    }
    for (target, backup) in backups.iter().rev() {
        let _ = std::fs::rename(backup, target);
    }
}

fn download(plan: &FilePlan, path: &Path, on: &mut dyn FnMut(u64)) -> Result<(), String> {
    let provider = plan.receipt.provider;
    let http = Client::builder()
        .user_agent("SaturnLauncher/0.1")
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5
                || validate_download_url(provider, attempt.url().as_str()).is_err()
            {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let url = validate_download_url(provider, &plan.url)?;
    let mut response = http
        .get(url)
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err("Mod download redirected to an unsupported host.".into());
    }
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    let mut hash = Sha1::new();
    let mut bytes = 0;
    let mut pending = 0;
    let mut clock = Instant::now();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = response.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > plan.size || bytes > MAX_JAR {
            return Err("Mod download exceeded its declared size.".into());
        }
        hash.update(&buffer[..n]);
        out.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        pending += n as u64;
        if clock.elapsed() >= Duration::from_millis(100) {
            on(pending);
            pending = 0;
            clock = Instant::now();
        }
    }
    if pending > 0 {
        on(pending);
    }
    out.sync_all().map_err(|e| e.to_string())?;
    if bytes != plan.size || format!("{:x}", hash.finalize()) != plan.receipt.sha1 {
        return Err(format!("{} failed file verification.", plan.receipt.name));
    }
    Ok(())
}

fn validate_client_jar(path: &Path) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut jar = zip::ZipArchive::new(file)
        .map_err(|_| "The downloaded file is not a readable Java archive.")?;
    for name in ["fabric.mod.json", "quilt.mod.json"] {
        let Ok(entry) = jar.by_name(name) else {
            continue;
        };
        if entry.size() > 1024 * 1024 {
            return Err("Mod metadata is unexpectedly large.".into());
        }
        let value: Value =
            serde_json::from_reader(entry.take(1024 * 1024)).map_err(|e| e.to_string())?;
        if value["environment"].as_str() == Some("server")
            || value["minecraft"]["environment"].as_str() == Some("dedicated_server")
        {
            return Err("This mod declares a server-only environment.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_facets_require_version_loader_and_client_support() {
        let q = SearchQuery {
            game_version: "1.21.1".into(),
            loader: "fabric".into(),
            category: "optimization".into(),
            ..Default::default()
        };
        let v: Value = serde_json::from_str(&facets(&q)).unwrap();
        assert_eq!(v[1][0], "versions:1.21.1");
        assert_eq!(v[2][0], "categories:fabric");
        assert_eq!(v[4][0], "categories:optimization");
    }
    #[test]
    fn a_file_must_match_both_loader_and_game() {
        let q = SearchQuery {
            game_version: "1.21.1".into(),
            loader: "fabric".into(),
            ..Default::default()
        };
        assert!(mr_compatible(
            &json!({"game_versions":["1.21.1"],"loaders":["fabric"]}),
            &q
        ));
        assert!(!mr_compatible(
            &json!({"game_versions":["1.21.1"],"loaders":["forge"]}),
            &q
        ));
        assert!(!cf_compatible(
            &json!({"gameVersions":["1.21.1","Fabric"],"isServerPack":true}),
            &q
        ));
    }
    #[test]
    fn filenames_reject_traversal_and_windows_devices() {
        for name in [
            "../x.jar",
            "a\\x.jar",
            "C:x.jar",
            "NUL.jar",
            ".hidden.jar",
            "a.jar.exe",
        ] {
            assert!(!safe_filename(name), "{name}");
        }
        assert!(safe_filename("fabric-api-0.100.0+1.21.jar"));
    }
    #[test]
    fn toggling_keeps_profile_data_and_refuses_clobbering() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("saturn-mod-toggle-{}-{stamp}", std::process::id()));
        let mods = root.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("fixture.jar"), b"verified fixture").unwrap();
        set_enabled(&root, "fixture.jar", false).unwrap();
        assert!(!mods.join("fixture.jar").exists());
        assert_eq!(
            std::fs::read(mods.join("fixture.jar.disabled")).unwrap(),
            b"verified fixture"
        );
        let entries = local_mods(&root);
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].enabled);
        std::fs::write(mods.join("fixture.jar"), b"do not replace").unwrap();
        assert!(set_enabled(&root, "fixture.jar.disabled", true).is_err());
        assert_eq!(
            std::fs::read(mods.join("fixture.jar")).unwrap(),
            b"do not replace"
        );
        assert!(set_enabled(&root, "../fixture.jar", false).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn file_plan_requires_declared_hash_size_and_provider_host() {
        let file = json!({"filename":"fixture.jar","url":"https://cdn.modrinth.com/data/a/fixture.jar","size":5,"hashes":{"sha1":"aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"}});
        assert!(make_plan(Provider::Modrinth, "project", "version", "1.2.3", "Fixture", "", &file).is_ok());
        let mut invalid = file.clone();
        invalid["hashes"] = json!({});
        assert!(
            make_plan(
                Provider::Modrinth,
                "project",
                "version",
                "1.2.3",
                "Fixture",
                "",
                &invalid
            )
            .is_err()
        );
        invalid = file.clone();
        invalid["size"] = json!(MAX_JAR + 1);
        assert!(
            make_plan(
                Provider::Modrinth,
                "project",
                "version",
                "1.2.3",
                "Fixture",
                "",
                &invalid
            )
            .is_err()
        );
    }

    #[test]
    fn version_lists_keep_compatible_builds_and_use_the_primary_file() {
        let query = SearchQuery {
            provider: Provider::Modrinth,
            game_version: "1.21.1".into(),
            loader: "fabric".into(),
            ..Default::default()
        };
        let value = json!([
            {
                "id": "two", "version_number": "2.0", "version_type": "release",
                "date_published": "2025-02-01T00:00:00Z", "downloads": 20,
                "game_versions": ["1.21.1"], "loaders": ["fabric"],
                "files": [
                    {"primary": false, "filename": "sources.jar"},
                    {"primary": true, "filename": "two.jar"}
                ]
            },
            {
                "id": "old", "version_number": "1.0", "version_type": "release",
                "date_published": "2024-02-01T00:00:00Z",
                "game_versions": ["1.20.1"], "loaders": ["fabric"],
                "files": [{"primary": true, "filename": "old.jar"}]
            }
        ]);
        let versions = mr_versions(&value, &query);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].name, "2.0");
        assert_eq!(versions[0].file_name, "two.jar");
    }

    #[test]
    fn curseforge_versions_map_release_channels() {
        let query = SearchQuery {
            provider: Provider::CurseForge,
            game_version: "1.20.1".into(),
            loader: "forge".into(),
            ..Default::default()
        };
        let value = json!([{
            "id": 42, "displayName": "Example 2.1-beta", "fileName": "example-2.1.jar",
            "fileDate": "2025-03-01T00:00:00Z", "releaseType": 2,
            "gameVersions": ["1.20.1", "Forge"], "isAvailable": true
        }]);
        let versions = cf_versions(&value, &query);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].id, "42");
        assert_eq!(versions[0].release_type, "beta");
        assert_eq!(versions[0].file_name, "example-2.1.jar");
    }

    #[test]
    fn old_receipts_still_parse_without_new_metadata() {
        let receipt: Receipt = serde_json::from_value(json!({
            "provider": "modrinth", "project": "project", "version": "version",
            "name": "Fixture", "filename": "fixture.jar",
            "sha1": "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"
        }))
        .unwrap();
        assert!(receipt.version_name.is_empty());
        assert!(receipt.icon_url.is_empty());
    }

    #[test]
    fn provider_download_hosts_are_strict() {
        assert!(
            validate_download_url(Provider::Modrinth, "https://cdn.modrinth.com/data/a/x.jar")
                .is_ok()
        );
        for url in [
            "http://cdn.modrinth.com/x",
            "https://cdn.modrinth.com.evil.test/x",
            "https://x@cdn.modrinth.com/x",
        ] {
            assert!(validate_download_url(Provider::Modrinth, url).is_err());
        }
        assert!(
            validate_download_url(
                Provider::CurseForge,
                "https://mediafilez.forgecdn.net/files/x.jar"
            )
            .is_ok()
        );
    }
}

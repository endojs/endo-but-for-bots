//! `endor run --cas <CASK path> --powers <path> --registry <path>`:
//! the arguments that give a standalone `endor run` the shape of the
//! daemon's `make(rootDirectory, entryPetnamePath, registry, powers)`.
//!
//! Phase 6 of `designs/endor-run-expanded.md`. This module parses the
//! three flags and resolves a CASK path against the local content store.
//! It does not execute anything: `endor run` hands the resolved archive
//! to the same XS install path every other input form uses.
//!
//! A CASK path uses CASK's own vocabulary: `@HASH` names a hash
//! directly, a bare name and colon-separated segments name entries from
//! the store's root tree, and a trailing `:` marks a cell. Standalone
//! `endor` has no CASK root tree and no cells, so only an `@HASH` root
//! resolves here; the other forms parse, and are refused at resolution
//! with a message that says why.

use std::fmt;
use std::io;

use crate::cas::ContentStore;

/// Why an `endor run` argument was refused. Each refusal is a usage
/// error (exit status 2) at the command line.
#[derive(Debug, PartialEq, Eq)]
pub enum RunTargetError {
    /// The `--cas` value is not a CASK path.
    BadCaskPath { path: String, reason: String },
    /// The `--cas` value is a CASK path this `endor` cannot resolve.
    UnresolvableCaskPath { path: String, reason: String },
    /// A pet-name path is malformed.
    BadNamePath {
        flag: &'static str,
        path: String,
        reason: String,
    },
    /// A well-formed name that standalone `endor` cannot grant.
    MissingPower {
        flag: &'static str,
        path: String,
        reason: String,
    },
}

impl fmt::Display for RunTargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunTargetError::BadCaskPath { path, reason } => {
                write!(f, "--cas {path}: not a CASK path: {reason}")
            }
            RunTargetError::UnresolvableCaskPath { path, reason } => {
                write!(f, "--cas {path}: {reason}")
            }
            RunTargetError::BadNamePath { flag, path, reason } => {
                write!(f, "{flag} {path}: malformed name path: {reason}")
            }
            RunTargetError::MissingPower { flag, path, reason } => {
                write!(f, "{flag} {path}: {reason}")
            }
        }
    }
}

impl std::error::Error for RunTargetError {}

/// Where a CASK path starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaskRoot {
    /// `@HASH`: a hash named directly (64 lowercase hexadecimal digits).
    Hash(String),
    /// A bare name: an entry of the store's root tree.
    Name(String),
}

/// A parsed CASK path: a root, then colon-separated segments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaskPath {
    pub root: CaskRoot,
    pub segments: Vec<String>,
    /// A trailing `:`: the path names a cell, not its value.
    pub cell: bool,
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check_segment(path: &str, segment: &str) -> Result<(), RunTargetError> {
    let bad = |reason: &str| RunTargetError::BadCaskPath {
        path: path.to_string(),
        reason: reason.to_string(),
    };
    if segment.is_empty() {
        return Err(bad("empty path segment"));
    }
    if segment == "." || segment == ".." {
        return Err(bad("a path segment may not be . or .."));
    }
    if segment.contains('/') || segment.contains('\0') || segment.contains('@') {
        return Err(bad("a path segment may not contain /, @ or NUL"));
    }
    Ok(())
}

/// Parse a `--cas` value as a CASK path.
///
/// `@HASH`, `@HASH:seg:seg`, `name`, `name:seg`, each with an optional
/// trailing `:` for a cell. A bare 64-digit hash, the form `--cas` took
/// before CASK paths, still reads as `@HASH`.
pub fn parse_cask_path(input: &str) -> Result<CaskPath, RunTargetError> {
    let bad = |reason: &str| RunTargetError::BadCaskPath {
        path: input.to_string(),
        reason: reason.to_string(),
    };
    if input.is_empty() {
        return Err(bad("empty"));
    }
    let (body, cell) = match input.strip_suffix(':') {
        Some(body) => (body, true),
        None => (input, false),
    };
    let mut parts = body.split(':');
    let head = parts.next().unwrap_or("");
    let root = if let Some(hash) = head.strip_prefix('@') {
        if !is_hash(hash) {
            return Err(bad(
                "@ must introduce a hash of 64 lowercase hexadecimal digits",
            ));
        }
        CaskRoot::Hash(hash.to_string())
    } else if is_hash(head) {
        CaskRoot::Hash(head.to_string())
    } else {
        check_segment(input, head)?;
        CaskRoot::Name(head.to_string())
    };
    let mut segments = Vec::new();
    for segment in parts {
        check_segment(input, segment)?;
        segments.push(segment.to_string());
    }
    Ok(CaskPath {
        root,
        segments,
        cell,
    })
}

/// What a CASK path resolves to in the local store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedCask {
    /// A tree: the program's root directory, with `compartment-map.json`.
    Tree(String),
    /// A blob: an archive (ZIP) to ingest, then run.
    Blob(String),
}

/// Resolve a CASK path against the local content store: from an `@HASH`
/// root, walk each segment through the tree manifests.
pub fn resolve_cask_path(
    cas: &ContentStore,
    input: &str,
    path: &CaskPath,
) -> Result<ResolvedCask, RunTargetError> {
    let refuse = |reason: String| RunTargetError::UnresolvableCaskPath {
        path: input.to_string(),
        reason,
    };
    if path.cell {
        return Err(refuse(
            "names a cell; standalone endor has no CASK cells to read".to_string(),
        ));
    }
    let root = match &path.root {
        CaskRoot::Hash(hash) => hash.clone(),
        CaskRoot::Name(name) => {
            return Err(refuse(format!(
                "{name} names an entry of a CASK root tree; standalone endor \
                 resolves only a path from @HASH"
            )));
        }
    };
    if !cas.has(&root) {
        return Err(refuse(format!("@{root} is not in the content store")));
    }
    let mut current = ResolvedCask::Tree(root.clone());
    for (i, segment) in path.segments.iter().enumerate() {
        let tree = match &current {
            ResolvedCask::Tree(hash) => hash.clone(),
            ResolvedCask::Blob(_) => {
                return Err(refuse(format!(
                    "{} is a blob, not a directory",
                    path.segments[..i].join(":")
                )));
            }
        };
        let manifest = cas
            .read_tree(&tree)
            .map_err(|e| refuse(format!("cannot read a tree: {e}")))?;
        let entry = manifest
            .entries
            .get(segment)
            .ok_or_else(|| refuse(format!("no entry {segment}")))?;
        current = match entry.entry_type.as_str() {
            "tree" => ResolvedCask::Tree(entry.hash.clone()),
            "blob" => ResolvedCask::Blob(entry.hash.clone()),
            other => return Err(refuse(format!("{segment} has unknown type {other}"))),
        };
    }
    if let ResolvedCask::Tree(hash) = &current {
        // A root hash may name a blob; a tree manifest that does not
        // parse means the path ends at a blob.
        if path.segments.is_empty() && cas.read_tree(hash).is_err() {
            return Ok(ResolvedCask::Blob(hash.clone()));
        }
    }
    Ok(current)
}

/// Load the program a resolved CASK path names: a tree loads as an
/// archive directly; a blob is ingested as a ZIP archive first, so a
/// ZIP stored as one blob converges on the same tree a directory does.
pub fn load_resolved(
    cas: &ContentStore,
    resolved: &ResolvedCask,
) -> io::Result<(String, xsnap::archive::LoadedArchive)> {
    match resolved {
        ResolvedCask::Tree(hash) => {
            let archive = crate::cas_archive::load_archive_from_cas(cas, hash)?;
            Ok((hash.clone(), archive))
        }
        ResolvedCask::Blob(hash) => {
            let bytes = cas.fetch(hash)?;
            let ingested = crate::cas_archive::ingest_archive(cas, io::Cursor::new(bytes))?;
            Ok((ingested.root_hash, ingested.archive))
        }
    }
}

/// A pet-name path as `endo` spells it at the command line: `/`-separated
/// names, the first optionally a special name after the `@` subject
/// introducer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamePath {
    pub names: Vec<String>,
}

fn is_special_body(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_lowercase())
        && s.len() <= 128
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Parse a pet-name path. A segment that begins with `@` is a special
/// name: `@.name` (the `.` special-name prefix) or the older `@name`.
/// Other segments follow the daemon's pet-name rule: no `/`, `@` or NUL,
/// not `.` or `..`, at most 255 bytes.
pub fn parse_name_path(flag: &'static str, input: &str) -> Result<NamePath, RunTargetError> {
    let bad = |reason: &str| RunTargetError::BadNamePath {
        flag,
        path: input.to_string(),
        reason: reason.to_string(),
    };
    if input.is_empty() {
        return Err(bad("empty"));
    }
    let mut names = Vec::new();
    for (i, segment) in input.split('/').enumerate() {
        if segment.is_empty() {
            return Err(bad("empty segment"));
        }
        if let Some(special) = segment.strip_prefix('@') {
            if i != 0 {
                return Err(bad("a special name may only begin the path"));
            }
            let body = special.strip_prefix('.').unwrap_or(special);
            if !is_special_body(body) {
                return Err(bad(
                    "a special name is @. then a lowercase letter, then lowercase \
                     letters, digits or hyphens",
                ));
            }
        } else if segment == "." || segment == ".." {
            return Err(bad("a name may not be . or .."));
        } else if segment.len() > 255 || segment.contains('\0') {
            return Err(bad("a name is at most 255 bytes, without NUL"));
        }
        names.push(segment.to_string());
    }
    Ok(NamePath { names })
}

/// The powers a standalone run grants its guest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StandalonePowers {
    /// `@.none` (or the older `@none`): the guest gets no powers, as
    /// every standalone `endor run` has so far.
    None,
}

/// Check a `--powers` value for a standalone run. Without a daemon there
/// is no pet store to look a name up in, so only the no-powers special
/// name resolves; any other well-formed name is a missing power.
pub fn standalone_powers(input: &str) -> Result<StandalonePowers, RunTargetError> {
    let path = parse_name_path("--powers", input)?;
    if path.names.len() == 1 && (path.names[0] == "@.none" || path.names[0] == "@none") {
        return Ok(StandalonePowers::None);
    }
    Err(RunTargetError::MissingPower {
        flag: "--powers",
        path: input.to_string(),
        reason: "standalone endor has no pet store to find this power in; \
                 only @.none resolves without the daemon"
            .to_string(),
    })
}

/// The package registry a run uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunRegistry {
    /// `@.registry`, or no flag: endor's own registry cache, configured
    /// by `.npmrc` as before.
    Default,
    /// An npm registry URL, the value `--registry` took before.
    Url(String),
}

/// Read a `--registry` value. A value that begins with `@` is a pet-name
/// path, of which standalone endor resolves only `@.registry`; anything
/// else is an npm registry URL, as before.
pub fn run_registry(input: Option<&str>) -> Result<RunRegistry, RunTargetError> {
    let Some(input) = input else {
        return Ok(RunRegistry::Default);
    };
    if !input.starts_with('@') {
        if input.is_empty() {
            return Err(RunTargetError::BadNamePath {
                flag: "--registry",
                path: String::new(),
                reason: "empty".to_string(),
            });
        }
        return Ok(RunRegistry::Url(input.to_string()));
    }
    let path = parse_name_path("--registry", input)?;
    if path.names.len() == 1 && path.names[0] == "@.registry" {
        return Ok(RunRegistry::Default);
    }
    Err(RunTargetError::MissingPower {
        flag: "--registry",
        path: input.to_string(),
        reason: "standalone endor has no pet store to find this registry in; \
                 only @.registry resolves without the daemon"
            .to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cas::{TreeEntry, TreeManifest};
    use std::collections::BTreeMap;

    const H: &str = "ae4e4b6cc10671cbaf75ce2731e2d1958c9d8567fa0dc09b7be6bbe1993e5013";

    #[test]
    fn cask_path_forms() {
        let p = parse_cask_path(&format!("@{H}")).unwrap();
        assert_eq!(p.root, CaskRoot::Hash(H.to_string()));
        assert!(p.segments.is_empty() && !p.cell);

        let p = parse_cask_path(&format!("@{H}:apps:hello")).unwrap();
        assert_eq!(p.segments, vec!["apps".to_string(), "hello".to_string()]);

        // The bare hash `--cas` took before reads as @HASH.
        assert_eq!(
            parse_cask_path(H).unwrap().root,
            CaskRoot::Hash(H.to_string())
        );

        let p = parse_cask_path("latest:").unwrap();
        assert_eq!(p.root, CaskRoot::Name("latest".to_string()));
        assert!(p.cell);

        let p = parse_cask_path("photos:vacation").unwrap();
        assert_eq!(p.root, CaskRoot::Name("photos".to_string()));
        assert_eq!(p.segments, vec!["vacation".to_string()]);
    }

    #[test]
    fn cask_path_refusals() {
        for bad in [
            "",
            "@",
            "@abc",
            &format!("@{}", H.to_uppercase()),
            &format!("@{H}::x"),
            &format!("@{H}:.."),
            &format!("@{H}:a/b"),
            ":x",
            "a@b",
        ] {
            assert!(
                matches!(
                    parse_cask_path(bad),
                    Err(RunTargetError::BadCaskPath { .. })
                ),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn name_path_forms_and_refusals() {
        assert_eq!(
            parse_name_path("--powers", "@.agent/tools").unwrap().names,
            vec!["@.agent".to_string(), "tools".to_string()]
        );
        assert!(parse_name_path("--powers", "@none").is_ok());
        assert!(parse_name_path("--powers", "friend").is_ok());
        for bad in [
            "", "@", "@.", "@.Agent", "@.1x", "@..x", "a//b", "a/", "a/@.x", "..", "@.a b",
        ] {
            assert!(
                matches!(
                    parse_name_path("--powers", bad),
                    Err(RunTargetError::BadNamePath { .. })
                ),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn standalone_powers_grants_only_none() {
        assert_eq!(standalone_powers("@.none"), Ok(StandalonePowers::None));
        assert_eq!(standalone_powers("@none"), Ok(StandalonePowers::None));
        for missing in ["@.agent", "@agent", "friend", "@.none/x"] {
            assert!(
                matches!(
                    standalone_powers(missing),
                    Err(RunTargetError::MissingPower { .. })
                ),
                "{missing:?} should be a missing power"
            );
        }
        assert!(matches!(
            standalone_powers("@.NONE"),
            Err(RunTargetError::BadNamePath { .. })
        ));
    }

    #[test]
    fn registry_special_name_and_url() {
        assert_eq!(run_registry(None), Ok(RunRegistry::Default));
        assert_eq!(run_registry(Some("@.registry")), Ok(RunRegistry::Default));
        assert_eq!(
            run_registry(Some("https://registry.example/")),
            Ok(RunRegistry::Url("https://registry.example/".to_string()))
        );
        assert!(matches!(
            run_registry(Some("@.reg istry")),
            Err(RunTargetError::BadNamePath { .. })
        ));
        assert!(matches!(
            run_registry(Some("@.")),
            Err(RunTargetError::BadNamePath { .. })
        ));
        assert!(matches!(
            run_registry(Some("@.mirror")),
            Err(RunTargetError::MissingPower { .. })
        ));
        assert!(matches!(
            run_registry(Some("")),
            Err(RunTargetError::BadNamePath { .. })
        ));
    }

    fn make_dir(root: &std::path::Path) {
        std::fs::create_dir_all(root.join("app-v1.0.0")).unwrap();
        std::fs::write(
            root.join("compartment-map.json"),
            r#"{"entry":{"compartment":"app-v1.0.0","module":"./index.js"},
               "compartments":{"app-v1.0.0":{"name":"app","modules":{
               "./index.js":{"parser":"mjs","location":"index.js"}}}}}"#,
        )
        .unwrap();
        std::fs::write(root.join("app-v1.0.0/index.js"), "export const x = 1;\n").unwrap();
    }

    fn sources(a: &xsnap::archive::LoadedArchive) -> String {
        let mut v: Vec<_> = a.sources.iter().collect();
        v.sort();
        format!("{:?} {}", v, serde_json::to_string(&a.map).unwrap())
    }

    #[test]
    fn round_trip_directory_to_cask_path() {
        let tmp = tempfile::tempdir().unwrap();
        let cas = ContentStore::open(&tmp.path().join("cas")).unwrap();
        let dir = tmp.path().join("app");
        make_dir(&dir);
        let ingested = crate::cas_archive::ingest_directory(&cas, &dir).unwrap();

        // The ingested root, addressed as a CASK path.
        let input = format!("@{}", ingested.root_hash);
        let path = parse_cask_path(&input).unwrap();
        let resolved = resolve_cask_path(&cas, &input, &path).unwrap();
        assert_eq!(resolved, ResolvedCask::Tree(ingested.root_hash.clone()));
        let (root, archive) = load_resolved(&cas, &resolved).unwrap();
        assert_eq!(root, ingested.root_hash);
        assert_eq!(sources(&archive), sources(&ingested.archive));

        // The same program, a path inside a larger tree.
        let mut entries = BTreeMap::new();
        entries.insert(
            "hello".to_string(),
            TreeEntry {
                entry_type: "tree".to_string(),
                hash: ingested.root_hash.clone(),
                size: None,
            },
        );
        let apps = cas
            .store_tree(&serde_json::to_vec(&TreeManifest { entries }).unwrap())
            .unwrap();
        let mut entries = BTreeMap::new();
        entries.insert(
            "apps".to_string(),
            TreeEntry {
                entry_type: "tree".to_string(),
                hash: apps,
                size: None,
            },
        );
        let top = cas
            .store_tree(&serde_json::to_vec(&TreeManifest { entries }).unwrap())
            .unwrap();
        let input = format!("@{top}:apps:hello");
        let path = parse_cask_path(&input).unwrap();
        let resolved = resolve_cask_path(&cas, &input, &path).unwrap();
        assert_eq!(resolved, ResolvedCask::Tree(ingested.root_hash.clone()));
        let (_, archive) = load_resolved(&cas, &resolved).unwrap();
        assert_eq!(sources(&archive), sources(&ingested.archive));
    }

    #[test]
    fn round_trip_zip_blob_to_cask_path() {
        let tmp = tempfile::tempdir().unwrap();
        let cas = ContentStore::open(&tmp.path().join("cas")).unwrap();
        let dir = tmp.path().join("app");
        make_dir(&dir);
        let from_dir = crate::cas_archive::ingest_directory(&cas, &dir).unwrap();

        let mut buf = io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for name in ["compartment-map.json", "app-v1.0.0/index.js"] {
                zip.start_file(name, options).unwrap();
                io::Write::write_all(&mut zip, &std::fs::read(dir.join(name)).unwrap()).unwrap();
            }
            zip.finish().unwrap();
        }
        let blob = cas.store(&buf.into_inner(), "blob").unwrap();
        let input = format!("@{blob}");
        let path = parse_cask_path(&input).unwrap();
        let resolved = resolve_cask_path(&cas, &input, &path).unwrap();
        assert_eq!(resolved, ResolvedCask::Blob(blob));
        let (root, archive) = load_resolved(&cas, &resolved).unwrap();
        // A ZIP and its directory converge on one root.
        assert_eq!(root, from_dir.root_hash);
        assert_eq!(sources(&archive), sources(&from_dir.archive));
    }

    #[test]
    fn resolution_refusals() {
        let tmp = tempfile::tempdir().unwrap();
        let cas = ContentStore::open(&tmp.path().join("cas")).unwrap();
        let dir = tmp.path().join("app");
        make_dir(&dir);
        let root = crate::cas_archive::ingest_directory(&cas, &dir)
            .unwrap()
            .root_hash;
        for (input, why) in [
            (format!("@{H}"), "not in the content store"),
            (format!("@{root}:nope"), "no entry nope"),
            (format!("@{root}:compartment-map.json:x"), "is a blob"),
            ("latest".to_string(), "CASK root tree"),
            (format!("@{root}:"), "cell"),
        ] {
            let path = parse_cask_path(&input).unwrap();
            match resolve_cask_path(&cas, &input, &path) {
                Err(e @ RunTargetError::UnresolvableCaskPath { .. }) => {
                    assert!(e.to_string().contains(why), "{input}: {e}")
                }
                other => panic!("{input}: expected a refusal, got {other:?}"),
            }
        }
    }
}

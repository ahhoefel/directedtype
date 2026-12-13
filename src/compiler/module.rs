use crate::ast::{
    ComponentDef, ContentItem, Document, ElementNode, Expr, Ident, Item, LetValue, ModuleRoot,
    UseDeclaration, UseItem, Visibility,
};
use crate::compiler::error::{AmbiguousOverloadDetails, CompileError};
use crate::package::{DtManifest, MANIFEST_FILENAME, STD_PACKAGE_NAME};
use crate::parser::parse_document_with_file;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Identifies which DirectedType package owns a given source file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PackageId {
    /// Embedded standard library package (`std:`).
    Std,
    /// Package rooted at a concrete (canonicalized or virtual) directory containing `dt.toml`.
    Directory(PathBuf),
    /// Standalone manifest-less entry document (may import `std:`, cannot import `/` or external packages).
    Standalone,
}

impl PackageId {
    fn display_name(&self, manifest_cache: &HashMap<PathBuf, DtManifest>) -> String {
        match self {
            PackageId::Std => STD_PACKAGE_NAME.to_string(),
            PackageId::Standalone => "<standalone>".to_string(),
            PackageId::Directory(root) => manifest_cache
                .get(root)
                .and_then(|m| m.package.name.clone())
                .unwrap_or_else(|| root.display().to_string()),
        }
    }
}

/// Trait for resolving and loading source files (supports disk and in-memory virtual filesystems).
pub trait FileResolver {
    fn read(&self, path: &Path) -> Result<String, String>;
    fn canonicalize(&self, path: &Path) -> Result<PathBuf, String> {
        Ok(normalize_path(path))
    }
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| e.to_string())
    }
    /// Discovers the nearest enclosing package root containing `dt.toml` starting from `start_dir`.
    fn find_package_root(&self, start_dir: &Path) -> Option<PathBuf> {
        let mut current = self
            .canonicalize(start_dir)
            .unwrap_or_else(|_| normalize_path(start_dir));
        loop {
            let candidate = normalize_path(&current.join(MANIFEST_FILENAME));
            if self.read(&candidate).is_ok() {
                return Some(current);
            }
            if current == Path::new(".") || current.as_os_str().is_empty() {
                return None;
            }
            match current.parent() {
                Some(parent) if parent != current => {
                    if parent.as_os_str().is_empty() {
                        current = PathBuf::from(".");
                    } else {
                        current = parent.to_path_buf();
                    }
                }
                _ => return None,
            }
        }
    }
    /// Checks if a companion Rust file exists for the given DirectedType file.
    fn find_companion_rs(&self, dt_path: &Path) -> Option<PathBuf> {
        if dt_path.extension().and_then(|e| e.to_str()) == Some("dt") {
            let rs_path = dt_path.with_extension("rs");
            if self.read(&rs_path).is_ok() {
                return Some(rs_path);
            }
        }
        None
    }
    /// Checks if a companion WebAssembly file exists for the given DirectedType file.
    fn find_companion_wasm(&self, dt_path: &Path) -> Option<PathBuf> {
        if dt_path.extension().and_then(|e| e.to_str()) == Some("dt") {
            let wasm_path = dt_path.with_extension("wasm");
            if self.read_bytes(&wasm_path).is_ok() {
                return Some(wasm_path);
            }
        }
        None
    }
}

/// Default filesystem resolver using `std::fs`.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsResolver;

impl FileResolver for FsResolver {
    fn read(&self, path: &Path) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, String> {
        std::fs::canonicalize(path).map_err(|e| e.to_string())
    }

    fn find_package_root(&self, start_dir: &Path) -> Option<PathBuf> {
        crate::package::find_package_root(start_dir)
    }
}

/// In-memory virtual resolver useful for testing multi-file imports without touching the filesystem.
#[derive(Debug, Default, Clone)]
pub struct VirtualResolver {
    files: HashMap<PathBuf, String>,
    binary_files: HashMap<PathBuf, Vec<u8>>,
}

impl VirtualResolver {
    pub fn new() -> Self {
        Self {
            files: HashMap::new(),
            binary_files: HashMap::new(),
        }
    }

    pub fn insert(&mut self, path: impl Into<PathBuf>, content: impl Into<String>) {
        let p = path.into();
        let norm = normalize_path(&p);
        let s = content.into();
        self.files.insert(norm, s.clone());
        self.files.insert(p, s);
    }

    pub fn insert_bytes(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        let p = path.into();
        let norm = normalize_path(&p);
        let b = bytes.into();
        self.binary_files.insert(norm, b.clone());
        self.binary_files.insert(p, b);
    }
}

impl FileResolver for VirtualResolver {
    fn read(&self, path: &Path) -> Result<String, String> {
        let norm = normalize_path(path);
        if let Some(content) = self.files.get(&norm) {
            return Ok(content.clone());
        }
        if let Some(content) = self.files.get(path) {
            return Ok(content.clone());
        }
        Err(format!("File not found in virtual filesystem: {}", path.display()))
    }

    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, String> {
        let norm = normalize_path(path);
        if let Some(bytes) = self.binary_files.get(&norm) {
            return Ok(bytes.clone());
        }
        if let Some(bytes) = self.binary_files.get(path) {
            return Ok(bytes.clone());
        }
        Err(format!("Binary file not found in virtual filesystem: {}", path.display()))
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, String> {
        Ok(normalize_path(path))
    }
}

/// Pure path normalization without requiring filesystem existence (resolves `.` and `..`).
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut prefix = None;
    let mut is_absolute = false;
    let mut components = Vec::new();

    for comp in path.components() {
        match comp {
            std::path::Component::Prefix(p) => {
                prefix = Some(p.as_os_str());
            }
            std::path::Component::RootDir => {
                is_absolute = true;
                components.clear();
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if let Some(last) = components.last() {
                    if last != &std::ffi::OsStr::new("..") {
                        components.pop();
                        continue;
                    }
                }
                if !is_absolute {
                    components.push(std::ffi::OsStr::new(".."));
                }
            }
            std::path::Component::Normal(c) => {
                components.push(c);
            }
        }
    }

    let mut res = PathBuf::new();
    if let Some(p) = prefix {
        res.push(p);
    }
    if is_absolute {
        res.push(std::path::MAIN_SEPARATOR.to_string());
    }
    for c in components {
        res.push(c);
    }

    if res.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        res
    }
}

/// Registers a component overload into the registry, performing strict definition-time ambiguity
/// and duplicate checks.
///
/// If any two overloads could possibly accept the same set of ports for any valid caller invocation,
/// this returns `CompileError::PotentiallyAmbiguousOverloads`.
///
/// An exact duplicate signature returns `CompileError::DuplicateOverloadSignature`.
///
/// If an identical `ComponentDef` is already registered (e.g. via diamond dependency import),
/// this operation is an idempotent no-op and returns `Ok(())`.
pub fn register_component_overload(
    registry: &mut HashMap<String, Vec<ComponentDef>>,
    comp: ComponentDef,
) -> Result<(), CompileError> {
    if comp.kind == crate::ast::ComponentKind::BuiltIn {
        return Err(CompileError::Custom {
            message: format!(
                "Cannot compile \\BuiltIn component '{}'; built-in declarations in components/lang/ are signature-only",
                comp.name.as_str()
            ),
            span: comp.span,
        });
    }

    if comp.name.as_str() == "Window" {
        return Err(CompileError::Custom {
            message: "Cannot define component named 'Window'; 'Window' is reserved for ambient window configuration".to_string(),
            span: comp.name.span,
        });
    }

    let name = comp.name.as_str().to_string();
    let overloads = registry.entry(name.clone()).or_default();

    for existing in overloads.iter() {
        // Idempotent re-import / diamond import: exactly identical component definition
        if existing == &comp
            || (existing.name.as_str() == comp.name.as_str() && existing.span == comp.span)
        {
            return Ok(());
        }

        let req_existing = existing.required_param_names();
        let all_existing = existing.param_names();
        let req_new = comp.required_param_names();
        let all_new = comp.param_names();

        // 1. Exact duplicate signature
        if req_existing == req_new && all_existing == all_new {
            let signature: Vec<String> = comp
                .params
                .iter()
                .map(|p| p.name.as_str().to_string())
                .collect();
            return Err(CompileError::DuplicateOverloadSignature {
                name,
                signature,
                span: existing.span,
                second_span: comp.span,
            });
        }

        // 2. Strict Definition-Time Ambiguity Check:
        // A potential ambiguity exists iff Req(O1) ⊆ All(O2) AND Req(O2) ⊆ All(O1).
        if req_existing.is_subset(&all_new) && req_new.is_subset(&all_existing) {
            let mut witness: Vec<String> = req_existing.union(&req_new).cloned().collect();
            witness.sort();
            let sig_a: Vec<String> = existing
                .params
                .iter()
                .map(|p| p.name.as_str().to_string())
                .collect();
            let sig_b: Vec<String> = comp
                .params
                .iter()
                .map(|p| p.name.as_str().to_string())
                .collect();
            return Err(CompileError::PotentiallyAmbiguousOverloads(Box::new(
                AmbiguousOverloadDetails {
                    name,
                    signature_a: sig_a,
                    signature_b: sig_b,
                    witness_overlap: witness,
                    span: existing.span,
                    second_span: comp.span,
                },
            )));
        }
    }

    overloads.push(comp);
    Ok(())
}

/// Statically verifies that a slice of component overloads sharing the same name are mutually disjoint.
pub fn verify_overload_set(name: &str, overloads: &[ComponentDef]) -> Result<(), CompileError> {
    for i in 0..overloads.len() {
        for j in (i + 1)..overloads.len() {
            let o1 = &overloads[i];
            let o2 = &overloads[j];

            if o1 == o2 || (o1.name.as_str() == o2.name.as_str() && o1.span == o2.span) {
                continue;
            }

            let req1 = o1.required_param_names();
            let all1 = o1.param_names();
            let req2 = o2.required_param_names();
            let all2 = o2.param_names();

            if req1 == req2 && all1 == all2 {
                let signature: Vec<String> = o2
                    .params
                    .iter()
                    .map(|p| p.name.as_str().to_string())
                    .collect();
                return Err(CompileError::DuplicateOverloadSignature {
                    name: name.to_string(),
                    signature,
                    span: o1.span,
                    second_span: o2.span,
                });
            }

            if req1.is_subset(&all2) && req2.is_subset(&all1) {
                let mut witness: Vec<String> = req1.union(&req2).cloned().collect();
                witness.sort();
                let sig_a: Vec<String> = o1
                    .params
                    .iter()
                    .map(|p| p.name.as_str().to_string())
                    .collect();
                let sig_b: Vec<String> = o2
                    .params
                    .iter()
                    .map(|p| p.name.as_str().to_string())
                    .collect();
                return Err(CompileError::PotentiallyAmbiguousOverloads(Box::new(
                    AmbiguousOverloadDetails {
                        name: name.to_string(),
                        signature_a: sig_a,
                        signature_b: sig_b,
                        witness_overlap: witness,
                        span: o1.span,
                        second_span: o2.span,
                    },
                )));
            }
        }
    }
    Ok(())
}

/// Validates that all overloads of the same component name declared within a single file share
/// the exact same visibility tier (`\export`, package-internal, or `\private`).
fn validate_file_overload_visibility(doc: &Document) -> Result<(), CompileError> {
    let mut seen: HashMap<&str, (Visibility, crate::span::Span)> = HashMap::new();
    for item in &doc.items {
        if let Item::Component(comp) = item {
            let name = comp.name.as_str();
            if let Some(&(prev_vis, _prev_span)) = seen.get(name) {
                if prev_vis != comp.visibility {
                    return Err(CompileError::Custom {
                        message: format!(
                            "Inconsistent visibility across overloads of component '{}': found both {} and {}. All overloads of a component in the same file must have identical visibility",
                            name, prev_vis, comp.visibility
                        ),
                        span: comp.span,
                    });
                }
            } else {
                seen.insert(name, (comp.visibility, comp.span));
            }
        }
    }
    Ok(())
}

/// Loads and caches the parsed `dt.toml` manifest for a package root directory.
fn load_manifest_for_root<R: FileResolver>(
    root: &Path,
    resolver: &R,
    manifest_cache: &mut HashMap<PathBuf, DtManifest>,
    import_path_display: &str,
    span: crate::span::Span,
) -> Result<DtManifest, CompileError> {
    if let Some(m) = manifest_cache.get(root) {
        return Ok(m.clone());
    }
    let manifest_path = normalize_path(&root.join(MANIFEST_FILENAME));
    let source = resolver.read(&manifest_path).map_err(|e| CompileError::ImportError {
        path: import_path_display.to_string(),
        message: format!(
            "Failed to read package manifest '{}': {}",
            manifest_path.display(),
            e
        ),
        span,
    })?;
    let manifest =
        DtManifest::parse_str(&source, &manifest_path).map_err(|e| CompileError::ImportError {
            path: import_path_display.to_string(),
            message: e.to_string(),
            span,
        })?;
    manifest_cache.insert(root.to_path_buf(), manifest.clone());
    Ok(manifest)
}

/// Resolves all `\use` declarations in a document and returns the merged component registry and imported items.
pub fn resolve_imports<R: FileResolver>(
    doc: &Document,
    base_dir: &Path,
    resolver: &R,
) -> Result<(HashMap<String, Vec<ComponentDef>>, Vec<crate::ast::Item>), CompileError> {
    let (registry, imported_items, _) = resolve_imports_with_enums(doc, base_dir, resolver)?;
    Ok((registry, imported_items))
}

/// Resolves all `\use` declarations in a document and returns the merged component registry, imported items,
/// and all enums defined across imported modules (for type validation inside imported components).
pub fn resolve_imports_with_enums<R: FileResolver>(
    doc: &Document,
    base_dir: &Path,
    resolver: &R,
) -> Result<
    (
        HashMap<String, Vec<ComponentDef>>,
        Vec<crate::ast::Item>,
        HashMap<String, crate::ast::EnumDef>,
    ),
    CompileError,
> {
    let mut registry: HashMap<String, Vec<ComponentDef>> = HashMap::new();
    let mut imported_items = Vec::new();
    let mut active_stack = HashSet::new();
    let mut cache = HashMap::new();
    let mut module_exports = HashMap::new();
    let mut all_module_enums = HashMap::new();
    let mut manifest_cache: HashMap<PathBuf, DtManifest> = HashMap::new();

    // Determine enclosing package root (if any) via upward dt.toml discovery
    let root_package = match resolver.find_package_root(base_dir) {
        Some(pkg_root) => PackageId::Directory(pkg_root),
        None => PackageId::Standalone,
    };

    // 1. Validate uniform overload visibility and index locally declared components in the root document
    validate_file_overload_visibility(doc)?;
    for item in &doc.items {
        if let Item::Component(comp) = item {
            register_component_overload(&mut registry, comp.clone())?;
        }
    }

    // 2. Resolve \use declarations
    for item in &doc.items {
        if let Item::Use(u) = item {
            resolve_use_decl(
                u,
                &root_package,
                resolver,
                &mut registry,
                &mut imported_items,
                &mut active_stack,
                &mut cache,
                &mut module_exports,
                &mut all_module_enums,
                &mut manifest_cache,
            )?;
        }
    }

    Ok((registry, imported_items, all_module_enums))
}

fn check_symbol_visibility(
    symbol_name: &str,
    visibility: Visibility,
    same_package: bool,
    import_path_display: &str,
    target_pkg: &PackageId,
    manifest_cache: &HashMap<PathBuf, DtManifest>,
    span: crate::span::Span,
) -> Result<(), CompileError> {
    match visibility {
        Visibility::Export => Ok(()),
        Visibility::Internal => {
            if same_package {
                Ok(())
            } else {
                let pkg_label = target_pkg.display_name(manifest_cache);
                Err(CompileError::ImportError {
                    path: import_path_display.to_string(),
                    message: format!(
                        "Cannot import '{}' from '{}': symbol is package-internal to '{}' (mark it '\\export' to import across packages)",
                        symbol_name, import_path_display, pkg_label
                    ),
                    span,
                })
            }
        }
        Visibility::Private => Err(CompileError::ImportError {
            path: import_path_display.to_string(),
            message: format!(
                "Cannot import '{}' from '{}': symbol is '\\private' to that file",
                symbol_name, import_path_display
            ),
            span,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_use_decl<R: FileResolver>(
    u: &UseDeclaration,
    current_pkg: &PackageId,
    resolver: &R,
    registry: &mut HashMap<String, Vec<ComponentDef>>,
    imported_items: &mut Vec<crate::ast::Item>,
    active_stack: &mut HashSet<PathBuf>,
    cache: &mut HashMap<PathBuf, Document>,
    module_exports: &mut HashMap<PathBuf, HashMap<String, Vec<ComponentDef>>>,
    all_module_enums: &mut HashMap<String, crate::ast::EnumDef>,
    manifest_cache: &mut HashMap<PathBuf, DtManifest>,
) -> Result<(), CompileError> {
    if u.module_path.is_wasm {
        return Ok(());
    }

    let import_display = u.path_str();
    let rel_file = u.module_path.relative_file_path();
    let rel_str = rel_file.to_string_lossy().replace('\\', "/");

    // Resolve target package, canonical cache key, and source loader
    let (target_pkg, canonical_path, resolved_display_path, embedded_source): (
        PackageId,
        PathBuf,
        PathBuf,
        Option<&'static str>,
    ) = match &u.module_path.root {
        ModuleRoot::Package(pkg_name) if pkg_name == STD_PACKAGE_NAME => {
            if u.module_path.segments.first().map(|s| s.as_str()) == Some("lang") {
                return Err(CompileError::ImportError {
                    path: import_display,
                    message: "Built-in declarations in 'lang' are automatically in scope and cannot be explicitly imported".to_string(),
                    span: u.span,
                });
            }
            let src = crate::package::embedded_std::lookup_std_file(&rel_str).ok_or_else(|| {
                CompileError::ImportError {
                    path: import_display.clone(),
                    message: format!(
                        "Standard library module '{}' not found (no '{}' in embedded std package)",
                        import_display, rel_str
                    ),
                    span: u.span,
                }
            })?;
            let virtual_key = PathBuf::from(format!("std:{}", rel_str));
            (PackageId::Std, virtual_key.clone(), virtual_key, Some(src))
        }
        ModuleRoot::CurrentPackage => match current_pkg {
            PackageId::Std => {
                if u.module_path.segments.first().map(|s| s.as_str()) == Some("lang") {
                    return Err(CompileError::ImportError {
                        path: import_display,
                        message: "Built-in declarations in 'lang' are automatically in scope and cannot be explicitly imported".to_string(),
                        span: u.span,
                    });
                }
                let src =
                    crate::package::embedded_std::lookup_std_file(&rel_str).ok_or_else(|| {
                        CompileError::ImportError {
                            path: import_display.clone(),
                            message: format!(
                                "Standard library module '{}' not found (no '{}' in embedded std package)",
                                import_display, rel_str
                            ),
                            span: u.span,
                        }
                    })?;
                let virtual_key = PathBuf::from(format!("std:{}", rel_str));
                (PackageId::Std, virtual_key.clone(), virtual_key, Some(src))
            }
            PackageId::Standalone => {
                return Err(CompileError::ImportError {
                    path: import_display.clone(),
                    message: format!(
                        "Cannot resolve package-rooted import '{}': no '{}' package manifest found in any enclosing directory (standalone files may only import from 'std:')",
                        import_display, MANIFEST_FILENAME
                    ),
                    span: u.span,
                });
            }
            PackageId::Directory(pkg_root) => {
                if crate::span::is_components_lang_path(&rel_file) {
                    return Err(CompileError::ImportError {
                        path: import_display,
                        message: "Built-in declarations in 'components/lang/' are automatically in scope and cannot be explicitly imported".to_string(),
                        span: u.span,
                    });
                }
                let target_file = normalize_path(&pkg_root.join(&rel_file));
                let canon = resolver
                    .canonicalize(&target_file)
                    .unwrap_or_else(|_| target_file.clone());
                (
                    PackageId::Directory(pkg_root.clone()),
                    canon,
                    target_file,
                    None,
                )
            }
        },
        ModuleRoot::Package(pkg_name) => {
            let pkg_root = match current_pkg {
                PackageId::Directory(r) => r,
                PackageId::Standalone => {
                    return Err(CompileError::ImportError {
                        path: import_display.clone(),
                        message: format!(
                            "Cannot import external package '{}' in '{}': no '{}' package manifest found in any enclosing directory",
                            pkg_name, import_display, MANIFEST_FILENAME
                        ),
                        span: u.span,
                    });
                }
                PackageId::Std => {
                    return Err(CompileError::ImportError {
                        path: import_display.clone(),
                        message: format!(
                            "Standard library cannot import external package '{}'",
                            pkg_name
                        ),
                        span: u.span,
                    });
                }
            };

            let manifest =
                load_manifest_for_root(pkg_root, resolver, manifest_cache, &import_display, u.span)?;
            let Some(dep_spec) = manifest.dependencies.get(pkg_name) else {
                return Err(CompileError::ImportError {
                    path: import_display.clone(),
                    message: format!(
                        "Unknown package '{}' in '{}': add '{}' under [dependencies] in '{}'",
                        pkg_name,
                        import_display,
                        pkg_name,
                        pkg_root.join(MANIFEST_FILENAME).display()
                    ),
                    span: u.span,
                });
            };

            let dep_root = match dep_spec {
                crate::package::DependencySpec::Detailed(d) if d.path.is_some() => {
                    let raw = d.path.as_deref().unwrap();
                    let joined = normalize_path(&pkg_root.join(raw));
                    resolver.canonicalize(&joined).unwrap_or(joined)
                }
                crate::package::DependencySpec::Version(v) => {
                    return Err(CompileError::ImportError {
                        path: import_display,
                        message: format!(
                            "Dependency '{}' specifies registry version '{}', which is not yet supported locally",
                            pkg_name, v
                        ),
                        span: u.span,
                    });
                }
                crate::package::DependencySpec::Detailed(_) => {
                    return Err(CompileError::ImportError {
                        path: import_display,
                        message: format!(
                            "Dependency '{}' uses a remote source that is not yet supported locally",
                            pkg_name
                        ),
                        span: u.span,
                    });
                }
            };

            // Pre-load dependency manifest if present so diagnostics show its package name
            let dep_manifest_path = normalize_path(&dep_root.join(MANIFEST_FILENAME));
            if resolver.read(&dep_manifest_path).is_ok() {
                let _ = load_manifest_for_root(
                    &dep_root,
                    resolver,
                    manifest_cache,
                    &import_display,
                    u.span,
                )?;
            }

            let target_file = normalize_path(&dep_root.join(&rel_file));
            let canon = resolver
                .canonicalize(&target_file)
                .unwrap_or_else(|_| target_file.clone());
            (PackageId::Directory(dep_root), canon, target_file, None)
        }
    };

    if crate::span::is_components_lang_path(&resolved_display_path)
        || crate::span::is_components_lang_path(&canonical_path)
    {
        return Err(CompileError::ImportError {
            path: import_display,
            message: "Built-in declarations in 'components/lang/' are automatically in scope and cannot be explicitly imported".to_string(),
            span: u.span,
        });
    }

    // Cycle detection on the active resolution stack
    if !active_stack.insert(canonical_path.clone()) {
        return Err(CompileError::CyclicImport {
            path: import_display,
            span: u.span,
        });
    }

    // Fetch parsed document from cache or load and parse it
    let imported_doc = if let Some(cached) = cache.get(&canonical_path) {
        cached.clone()
    } else {
        let source = match embedded_source {
            Some(s) => s.to_string(),
            None => resolver.read(&resolved_display_path).map_err(|e| {
                CompileError::ImportError {
                    path: import_display.clone(),
                    message: e,
                    span: u.span,
                }
            })?,
        };

        let normalized_resolved = normalize_path(&resolved_display_path);
        let parsed = parse_document_with_file(&source, &normalized_resolved).map_err(|e| {
            CompileError::ImportError {
                path: import_display.clone(),
                message: format!("Parse error in '{}': {}", import_display, e),
                span: u.span,
            }
        })?;

        validate_file_overload_visibility(&parsed)?;

        cache.insert(canonical_path.clone(), parsed.clone());
        parsed
    };

    // Resolve this module's own \use declarations into a hermetic module-local scope
    let mut nested_registry: HashMap<String, Vec<ComponentDef>> = HashMap::new();
    let mut nested_imported_items = Vec::new();
    for item in &imported_doc.items {
        if let Item::Use(nested_u) = item {
            resolve_use_decl(
                nested_u,
                &target_pkg,
                resolver,
                &mut nested_registry,
                &mut nested_imported_items,
                active_stack,
                cache,
                module_exports,
                all_module_enums,
                manifest_cache,
            )?;
        }
    }

    // Collect all enums defined directly in this imported document
    let mut available_enums: HashMap<String, crate::ast::EnumDef> = HashMap::new();
    for item in &imported_doc.items {
        if let Item::Enum(e) = item {
            available_enums.insert(e.name.as_str().to_string(), e.clone());
            all_module_enums.insert(e.name.as_str().to_string(), e.clone());
        }
    }

    // Collect all enums in scope inside this module (including built-ins and its own imports)
    let mut module_scope_enums = available_enums.clone();
    let mut builtin_dummy_registry = HashMap::new();
    crate::compiler::expand::builtins::register_builtin_enums_and_components(
        &mut module_scope_enums,
        &mut builtin_dummy_registry,
        imported_doc.span,
    );
    for item in &nested_imported_items {
        if let Item::Enum(e) = item {
            module_scope_enums.insert(e.name.as_str().to_string(), e.clone());
        }
    }

    // Collect components defined directly in the imported file
    let imported_components = if let Some(exported) = module_exports.get(&canonical_path) {
        exported.clone()
    } else {
        let mut components: HashMap<String, Vec<ComponentDef>> = HashMap::new();
        for item in &imported_doc.items {
            if let Item::Component(comp) = item {
                let mut resolved_comp = comp.clone();
                resolve_component_enum_literals(&mut resolved_comp, &module_scope_enums);
                register_component_overload(&mut components, resolved_comp)?;
            }
        }
        module_exports.insert(canonical_path.clone(), components.clone());
        components
    };

    // Pool of all components in scope inside `imported_doc` (its own imports + its own definitions)
    let mut available_components = nested_registry;
    for (name, comps) in &imported_components {
        available_components.insert(name.clone(), comps.clone());
    }

    // Pool of all top-level `\let` bindings in scope inside `imported_doc` (its own imports + its own definitions)
    let mut available_lets: HashMap<String, crate::ast::LetBinding> = HashMap::new();
    for item in &nested_imported_items {
        if let Item::Let(l) = item {
            available_lets.insert(l.name.as_str().to_string(), l.clone());
        }
    }
    for item in &imported_doc.items {
        if let Item::Let(l) = item {
            let mut resolved_let = l.clone();
            if let Some(val) = &mut resolved_let.value {
                match val {
                    LetValue::Node(n) => resolve_element_node_enum_literals(n, &module_scope_enums),
                    LetValue::Expr(e) => resolve_expr_enum_literals(e, &module_scope_enums),
                    LetValue::Match(m) => {
                        resolve_structural_match_enum_literals(m, &module_scope_enums)
                    }
                }
            }
            available_lets.insert(resolved_let.name.as_str().to_string(), resolved_let);
        }
    }

    let same_package = current_pkg == &target_pkg;

    // Normalize both Form 1 (`\use path/Stem [as Alias]`) and Form 2 (`\use { a, b as c } from path`)
    // into a single list of explicitly requested symbols.
    let requested_items: Vec<UseItem> = if !u.items.is_empty() {
        u.items.clone()
    } else {
        let stem = u.module_path.stem();
        vec![UseItem {
            name: Ident::new(stem, u.module_path.span),
            alias: u.alias.clone(),
            span: u.span,
        }]
    };
    let is_form1 = u.items.is_empty();

    let mut exported_comp_names: HashSet<String> = HashSet::new();
    let mut exported_top_items: Vec<crate::ast::Item> = Vec::new();

    for use_item in &requested_items {
        let symbol_name = use_item.name.as_str();
        let mut found = false;

        // 1. Component defined directly in this file
        if let Some(overloads) = imported_components.get(symbol_name) {
            found = true;
            let vis = overloads
                .first()
                .map(|c| c.visibility)
                .unwrap_or(Visibility::Internal);
            check_symbol_visibility(
                symbol_name,
                vis,
                same_package,
                &import_display,
                &target_pkg,
                manifest_cache,
                use_item.name.span,
            )?;
            exported_comp_names.insert(symbol_name.to_string());
        }

        // 2. Enum defined directly in this file
        if let Some(e) = available_enums.get(symbol_name) {
            found = true;
            check_symbol_visibility(
                symbol_name,
                e.visibility,
                same_package,
                &import_display,
                &target_pkg,
                manifest_cache,
                use_item.name.span,
            )?;
            let mut target_enum = e.clone();
            if let Some(alias) = &use_item.alias {
                target_enum.name = Ident::new(alias.as_str(), alias.span);
                all_module_enums.insert(alias.as_str().to_string(), target_enum.clone());
            }
            exported_top_items.push(Item::Enum(target_enum));
        }

        // 3. Top-level items (Let, Env, State) defined directly in this file
        for item in &imported_doc.items {
            match item {
                Item::Let(l) if l.name.as_str() == symbol_name => {
                    found = true;
                    check_symbol_visibility(
                        symbol_name,
                        l.visibility,
                        same_package,
                        &import_display,
                        &target_pkg,
                        manifest_cache,
                        use_item.name.span,
                    )?;
                    let mut target_let = l.clone();
                    if let Some(val) = &mut target_let.value {
                        match val {
                            crate::ast::LetValue::Node(n) => {
                                resolve_element_node_enum_literals(n, &module_scope_enums)
                            }
                            crate::ast::LetValue::Expr(e) => {
                                resolve_expr_enum_literals(e, &module_scope_enums)
                            }
                            crate::ast::LetValue::Match(m) => {
                                resolve_structural_match_enum_literals(m, &module_scope_enums)
                            }
                        }
                    }
                    if let Some(alias) = &use_item.alias {
                        target_let.name = Ident::new(alias.as_str(), alias.span);
                    }
                    exported_top_items.push(Item::Let(target_let));
                }
                Item::Env(env) if env.name.as_str() == symbol_name => {
                    found = true;
                    check_symbol_visibility(
                        symbol_name,
                        env.visibility,
                        same_package,
                        &import_display,
                        &target_pkg,
                        manifest_cache,
                        use_item.name.span,
                    )?;
                    let mut target_env = env.clone();
                    if let Some(e) = &mut target_env.value {
                        resolve_expr_enum_literals(e, &module_scope_enums);
                    }
                    if let Some(alias) = &use_item.alias {
                        target_env.name = Ident::new(alias.as_str(), alias.span);
                    }
                    exported_top_items.push(Item::Env(target_env));
                }
                Item::State(s) if s.name.as_str() == symbol_name => {
                    found = true;
                    check_symbol_visibility(
                        symbol_name,
                        s.visibility,
                        same_package,
                        &import_display,
                        &target_pkg,
                        manifest_cache,
                        use_item.name.span,
                    )?;
                    let mut target_state = s.clone();
                    if let Some(e) = &mut target_state.default {
                        resolve_expr_enum_literals(e, &module_scope_enums);
                    }
                    if let Some(alias) = &use_item.alias {
                        target_state.name = Ident::new(alias.as_str(), alias.span);
                    }
                    exported_top_items.push(Item::State(target_state));
                }
                _ => {}
            }
        }

        if !found {
            let msg = if is_form1 {
                format!(
                    "Cannot import '{}' from '{}': no symbol matching file stem '{}' is defined in '{}'. Use '\\use {{ ... }} from {}' to import specific symbols",
                    symbol_name, import_display, symbol_name, import_display, import_display
                )
            } else {
                format!(
                    "Cannot import '{}': symbol not found in '{}'",
                    symbol_name, import_display
                )
            };
            return Err(CompileError::ImportError {
                path: import_display,
                message: msg,
                span: use_item.name.span,
            });
        }
    }

    // Compute reachable components from exported components and exported top-level items
    let mut reachable: HashSet<String> = HashSet::new();
    let mut worklist: Vec<String> = exported_comp_names.iter().cloned().collect();
    for item in &exported_top_items {
        let mut refs = HashSet::new();
        match item {
            Item::Let(l) => {
                if let Some(ty) = &l.type_annotation {
                    refs.insert(ty.name.as_str().to_string());
                }
                if let Some(val) = &l.value {
                    match val {
                        LetValue::Node(n) => collect_from_element_node(n, &mut refs),
                        LetValue::Expr(e) => collect_from_expr(e, &mut refs),
                        LetValue::Match(m) => collect_from_structural_match(m, &mut refs),
                    }
                }
            }
            Item::Env(env) => {
                if let Some(ty) = &env.type_annotation {
                    refs.insert(ty.name.as_str().to_string());
                }
                if let Some(e) = &env.value {
                    collect_from_expr(e, &mut refs);
                }
            }
            Item::State(s) => {
                if let Some(ty) = &s.type_annotation {
                    refs.insert(ty.name.as_str().to_string());
                }
                if let Some(e) = &s.default {
                    collect_from_expr(e, &mut refs);
                }
            }
            _ => {}
        }
        for r in refs {
            if available_components.contains_key(&r) {
                worklist.push(r);
            }
        }
    }

    while let Some(comp_name) = worklist.pop() {
        if reachable.insert(comp_name.clone()) {
            if let Some(overloads) = available_components.get(&comp_name) {
                for o in overloads {
                    let mut refs = HashSet::new();
                    collect_referenced_component_names(o, &mut refs);
                    for r in refs {
                        if available_components.contains_key(&r) && !reachable.contains(&r) {
                            worklist.push(r);
                        }
                    }
                }
            }
        }
    }

    // Generate module unique hash
    let mut hasher = DefaultHasher::new();
    canonical_path.hash(&mut hasher);
    let path_hash = hasher.finish();

    // Compute reachable internal/private top-level `\let` bindings referenced by reachable components
    // or exported top-level items (e.g. `list_text_bounds` or `typography_variant_size`).
    let exported_let_orig_names: HashSet<String> = requested_items
        .iter()
        .filter(|ui| ui.alias.is_none() && available_lets.contains_key(ui.name.as_str()))
        .map(|ui| ui.name.as_str().to_string())
        .collect();

    let mut reachable_lets: HashSet<String> = HashSet::new();
    let mut let_worklist: Vec<String> = Vec::new();
    {
        let mut seed_idents: HashSet<String> = HashSet::new();
        for comp_name in &reachable {
            if let Some(overloads) = available_components.get(comp_name) {
                for o in overloads {
                    collect_ident_refs_in_component(o, &mut seed_idents);
                }
            }
        }
        for item in &exported_top_items {
            collect_ident_refs_in_top_item(item, &mut seed_idents);
        }
        for id in seed_idents {
            if available_lets.contains_key(&id) && !exported_let_orig_names.contains(&id) {
                let_worklist.push(id);
            }
        }
    }
    while let Some(let_name) = let_worklist.pop() {
        if reachable_lets.insert(let_name.clone()) {
            if let Some(l) = available_lets.get(&let_name) {
                let mut refs = HashSet::new();
                collect_ident_refs_in_top_item(&Item::Let(l.clone()), &mut refs);
                for r in refs {
                    if available_lets.contains_key(&r)
                        && !exported_let_orig_names.contains(&r)
                        && !reachable_lets.contains(&r)
                    {
                        let_worklist.push(r);
                    }
                }
                // Also pull in any components constructed by this private `\let`
                let mut comp_refs = HashSet::new();
                if let Some(ty) = &l.type_annotation {
                    comp_refs.insert(ty.name.as_str().to_string());
                }
                if let Some(val) = &l.value {
                    match val {
                        LetValue::Node(n) => collect_from_element_node(n, &mut comp_refs),
                        LetValue::Expr(e) => collect_from_expr(e, &mut comp_refs),
                        LetValue::Match(m) => collect_from_structural_match(m, &mut comp_refs),
                    }
                }
                for cr in comp_refs {
                    if available_components.contains_key(&cr) && !reachable.contains(&cr) {
                        worklist.push(cr);
                    }
                }
                while let Some(comp_name) = worklist.pop() {
                    if reachable.insert(comp_name.clone()) {
                        if let Some(overloads) = available_components.get(&comp_name) {
                            for o in overloads {
                                let mut crefs = HashSet::new();
                                collect_referenced_component_names(o, &mut crefs);
                                for r in crefs {
                                    if available_components.contains_key(&r)
                                        && !reachable.contains(&r)
                                    {
                                        worklist.push(r);
                                    }
                                }
                                let mut irefs = HashSet::new();
                                collect_ident_refs_in_component(o, &mut irefs);
                                for ir in irefs {
                                    if available_lets.contains_key(&ir)
                                        && !exported_let_orig_names.contains(&ir)
                                        && !reachable_lets.contains(&ir)
                                    {
                                        let_worklist.push(ir);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Mangle unexported internal/transitive helper `\let` bindings
    let mut let_renames: HashMap<String, String> = HashMap::new();
    for let_name in &reachable_lets {
        if !let_name.starts_with("__dt_") {
            let mangled = format!("__dt_{:x}_let_{}", path_hash, let_name);
            let_renames.insert(let_name.clone(), mangled);
        }
    }

    // Mangle unexported internal/transitive helper components
    let mut renames: HashMap<String, String> = HashMap::new();
    for comp_name in &reachable {
        if !exported_comp_names.contains(comp_name) && !comp_name.starts_with("__dt_") {
            let mangled = format!("__dt_{:x}_{}", path_hash, comp_name);
            renames.insert(comp_name.clone(), mangled);
        }
    }

    // Emit mangled internal/private `\let` bindings (in topological/declaration order)
    if !reachable_lets.is_empty() {
        let mut emitted_lets: HashSet<String> = HashSet::new();
        let ordered_lets: Vec<&crate::ast::LetBinding> = nested_imported_items
            .iter()
            .filter_map(|it| match it {
                Item::Let(l) => Some(l),
                _ => None,
            })
            .chain(imported_doc.items.iter().filter_map(|it| match it {
                Item::Let(l) => Some(l),
                _ => None,
            }))
            .collect();
        for orig_l in ordered_lets {
            let orig_name = orig_l.name.as_str();
            if reachable_lets.contains(orig_name) && emitted_lets.insert(orig_name.to_string()) {
                if let Some(resolved_l) = available_lets.get(orig_name) {
                    let mut target_let = resolved_l.clone();
                    let target_name = let_renames
                        .get(orig_name)
                        .cloned()
                        .unwrap_or_else(|| orig_name.to_string());
                    target_let.name = Ident::new(&target_name, target_let.name.span);
                    if let Some(ty) = &mut target_let.type_annotation {
                        if let Some(new_name) = renames.get(ty.name.as_str()) {
                            if !new_name.starts_with("__dt_") {
                                ty.name = Ident::new(new_name, ty.name.span);
                            }
                        }
                    }
                    if let Some(val) = &mut target_let.value {
                        match val {
                            LetValue::Node(n) => {
                                rewrite_element_node(n, &renames);
                                rewrite_let_idents_in_node(n, &let_renames, &HashSet::new());
                            }
                            LetValue::Expr(e) => {
                                rewrite_expr(e, &renames);
                                rewrite_let_idents_in_expr(e, &let_renames, &HashSet::new());
                            }
                            LetValue::Match(m) => {
                                rewrite_structural_match(m, &renames);
                                rewrite_let_idents_in_match(m, &let_renames, &HashSet::new());
                            }
                        }
                    }
                    if !imported_items.iter().any(|existing| {
                        matches!(existing, Item::Let(ex_l) if ex_l.name.as_str() == target_let.name.as_str())
                    }) {
                        imported_items.push(Item::Let(target_let));
                    }
                }
            }
        }
    }

    // Register unexported reachable helper components under their mangled names
    for comp_name in &reachable {
        if !exported_comp_names.contains(comp_name) {
            if let Some(overloads) = available_components.get(comp_name) {
                let target_name = renames.get(comp_name).unwrap_or(comp_name);
                for o in overloads {
                    let mut comp = o.clone();
                    rewrite_component_node_names(&mut comp, &renames);
                    if !let_renames.is_empty() {
                        rewrite_let_idents_in_component(&mut comp, &let_renames);
                    }
                    comp.name = Ident::new(target_name.clone(), comp.name.span);
                    register_component_overload(registry, comp)?;
                }
            }
        }
    }

    // Register requested components under their imported/aliased names
    for use_item in &requested_items {
        let symbol_name = use_item.name.as_str();
        let target_name = use_item.bound_name();
        if let Some(overloads) = imported_components.get(symbol_name) {
            for o in overloads {
                let mut comp = o.clone();
                let mut local_renames = renames.clone();
                if symbol_name != target_name {
                    local_renames.insert(symbol_name.to_string(), target_name.to_string());
                }
                rewrite_component_node_names(&mut comp, &local_renames);
                if !let_renames.is_empty() {
                    rewrite_let_idents_in_component(&mut comp, &let_renames);
                }
                comp.name = Ident::new(
                    target_name,
                    use_item
                        .alias
                        .as_ref()
                        .map(|a| a.span)
                        .unwrap_or(use_item.name.span),
                );
                register_component_overload(registry, comp)?;
            }
        }
    }

    // Rewrite and push exported top-level items (deduplicated)
    for mut item in exported_top_items {
        match &mut item {
            Item::Let(target_let) => {
                if let Some(ty) = &mut target_let.type_annotation {
                    if let Some(new_name) = renames.get(ty.name.as_str()) {
                        if !new_name.starts_with("__dt_") {
                            ty.name = Ident::new(new_name, ty.name.span);
                        }
                    }
                }
                if let Some(val) = &mut target_let.value {
                    match val {
                        LetValue::Node(n) => {
                            rewrite_element_node(n, &renames);
                            if !let_renames.is_empty() {
                                rewrite_let_idents_in_node(n, &let_renames, &HashSet::new());
                            }
                        }
                        LetValue::Expr(e) => {
                            rewrite_expr(e, &renames);
                            if !let_renames.is_empty() {
                                rewrite_let_idents_in_expr(e, &let_renames, &HashSet::new());
                            }
                        }
                        LetValue::Match(m) => {
                            rewrite_structural_match(m, &renames);
                            if !let_renames.is_empty() {
                                rewrite_let_idents_in_match(m, &let_renames, &HashSet::new());
                            }
                        }
                    }
                }
                if !imported_items.iter().any(|existing| {
                    matches!(existing, Item::Let(ex_l) if ex_l.name.as_str() == target_let.name.as_str() && ex_l.span == target_let.span)
                }) {
                    imported_items.push(item);
                }
            }
            Item::Env(target_env) => {
                if let Some(ty) = &mut target_env.type_annotation {
                    if let Some(new_name) = renames.get(ty.name.as_str()) {
                        if !new_name.starts_with("__dt_") {
                            ty.name = Ident::new(new_name, ty.name.span);
                        }
                    }
                }
                if let Some(e) = &mut target_env.value {
                    rewrite_expr(e, &renames);
                    if !let_renames.is_empty() {
                        rewrite_let_idents_in_expr(e, &let_renames, &HashSet::new());
                    }
                }
                if !imported_items.iter().any(|existing| {
                    matches!(existing, Item::Env(ex_env) if ex_env.name.as_str() == target_env.name.as_str() && ex_env.span == target_env.span)
                }) {
                    imported_items.push(item);
                }
            }
            Item::State(target_state) => {
                if let Some(ty) = &mut target_state.type_annotation {
                    if let Some(new_name) = renames.get(ty.name.as_str()) {
                        if !new_name.starts_with("__dt_") {
                            ty.name = Ident::new(new_name, ty.name.span);
                        }
                    }
                }
                if let Some(e) = &mut target_state.default {
                    rewrite_expr(e, &renames);
                    if !let_renames.is_empty() {
                        rewrite_let_idents_in_expr(e, &let_renames, &HashSet::new());
                    }
                }
                if !imported_items.iter().any(|existing| {
                    matches!(existing, Item::State(ex_s) if ex_s.name.as_str() == target_state.name.as_str() && ex_s.span == target_state.span)
                }) {
                    imported_items.push(item);
                }
            }
            Item::Enum(target_enum) => {
                if !imported_items.iter().any(|existing| {
                    matches!(existing, Item::Enum(ex_e) if ex_e.name.as_str() == target_enum.name.as_str())
                }) {
                    imported_items.push(item);
                }
            }
            _ => {}
        }
    }

    active_stack.remove(&canonical_path);
    Ok(())
}

fn collect_referenced_component_names(comp: &ComponentDef, out: &mut HashSet<String>) {
    for param in &comp.params {
        if let Some(ty) = &param.type_annotation {
            out.insert(ty.name.as_str().to_string());
        }
        if let Some(default_edge) = &param.default_edge {
            collect_from_expr(default_edge, out);
        }
    }
    for item in &comp.body {
        collect_from_content_item(item, out);
    }
}

fn collect_from_content_item(item: &ContentItem, out: &mut HashSet<String>) {
    match item {
        ContentItem::Node(node) => collect_from_element_node(node, out),
        ContentItem::Let(l) => {
            if let Some(ty) = &l.type_annotation {
                out.insert(ty.name.as_str().to_string());
            }
            if let Some(val) = &l.value {
                match val {
                    LetValue::Node(n) => collect_from_element_node(n, out),
                    LetValue::Expr(e) => collect_from_expr(e, out),
                    LetValue::Match(m) => collect_from_structural_match(m, out),
                }
            }
        }
        ContentItem::Children(c) => {
            for port in &c.ports {
                collect_from_expr(&port.expr, out);
            }
        }
        ContentItem::Alias(a) => {
            if let Some(ty) = &a.type_annotation {
                out.insert(ty.name.as_str().to_string());
            }
            if let Some(val) = &a.value {
                collect_from_expr(val, out);
            }
        }
        ContentItem::Assert(a) => collect_from_expr(&a.condition, out),
        ContentItem::Match(m) => collect_from_structural_match(m, out),
        ContentItem::State(s) => {
            if let Some(ty) = &s.type_annotation {
                out.insert(ty.name.as_str().to_string());
            }
            if let Some(e) = &s.default {
                collect_from_expr(e, out);
            }
        }
        ContentItem::Env(env) => {
            if let Some(ty) = &env.type_annotation {
                out.insert(ty.name.as_str().to_string());
            }
            if let Some(e) = &env.value {
                collect_from_expr(e, out);
            }
        }
        ContentItem::InlineExpr(ie) => collect_from_expr(&ie.expr, out),
        ContentItem::Text(_) | ContentItem::ParagraphBreak(_) => {}
    }
}

fn collect_from_element_node(node: &ElementNode, out: &mut HashSet<String>) {
    out.insert(node.name.as_str().to_string());
    if let Some(key) = &node.key {
        for part in &key.parts {
            collect_from_expr(part, out);
        }
    }
    for port in &node.ports {
        collect_from_expr(&port.expr, out);
    }
    if let Some(slot) = &node.content {
        for item in &slot.items {
            collect_from_content_item(item, out);
        }
    }
}

fn collect_from_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Node(node) => collect_from_element_node(node, out),
        Expr::MemberAccess(m) => collect_from_expr(&m.target, out),
        Expr::Index(idx) => {
            collect_from_expr(&idx.target, out);
            collect_from_expr(&idx.index, out);
        }
        Expr::Ternary(t) => {
            collect_from_expr(&t.condition, out);
            collect_from_expr(&t.then_expr, out);
            collect_from_expr(&t.else_expr, out);
        }
        Expr::Call(c) => {
            for arg in &c.args {
                collect_from_expr(arg, out);
            }
        }
        Expr::MethodCall(m) => {
            collect_from_expr(&m.target, out);
            for arg in &m.args {
                collect_from_expr(arg, out);
            }
        }
        Expr::Binary(b) => {
            collect_from_expr(&b.left, out);
            collect_from_expr(&b.right, out);
        }
        Expr::Unary(u) => collect_from_expr(&u.operand, out),
        Expr::Paren(p, _) => collect_from_expr(p, out),
        Expr::ExprDef(def) => {
            for param in &def.params {
                if let Some(ty) = &param.type_annotation {
                    out.insert(ty.name.as_str().to_string());
                }
                if let Some(d) = &param.default_edge {
                    collect_from_expr(d, out);
                }
            }
            collect_from_expr(&def.body, out);
        }
        Expr::Match(m) => {
            if let Some(s) = &m.scrutinee {
                collect_from_expr(s, out);
            }
            for arm in &m.arms {
                if let crate::ast::MatchPattern::Condition(c) = &arm.pattern {
                    collect_from_expr(c, out);
                }
                collect_from_expr(&arm.body, out);
            }
        }
        Expr::SlotMux(m) => {
            for (_, e) in &m.arms {
                collect_from_expr(e, out);
            }
        }
        Expr::Literal(_) | Expr::Ident(_) | Expr::DomNodeRef(_, _) => {}
    }
}

fn collect_from_structural_match(m: &crate::ast::StructuralMatchNode, out: &mut HashSet<String>) {
    if let Some(s) = &m.scrutinee {
        collect_from_expr(s, out);
    }
    for arm in &m.arms {
        if let crate::ast::MatchPattern::Condition(c) = &arm.pattern {
            collect_from_expr(c, out);
        }
        for item in &arm.body {
            collect_from_content_item(item, out);
        }
    }
}

fn rewrite_component_node_names(comp: &mut ComponentDef, renames: &HashMap<String, String>) {
    comp.schema_cache.invalidate();
    for param in &mut comp.params {
        if let Some(ty) = &mut param.type_annotation {
            if let Some(new_name) = renames.get(ty.name.as_str()) {
                if !new_name.starts_with("__dt_") {
                    ty.name = Ident::new(new_name, ty.name.span);
                }
            }
        }
        if let Some(default_edge) = &mut param.default_edge {
            rewrite_expr(default_edge, renames);
        }
    }
    for item in &mut comp.body {
        rewrite_content_item(item, renames);
    }
}

fn rewrite_content_item(item: &mut ContentItem, renames: &HashMap<String, String>) {
    match item {
        ContentItem::Node(node) => rewrite_element_node(node, renames),
        ContentItem::Let(l) => {
            if let Some(ty) = &mut l.type_annotation {
                if let Some(new_name) = renames.get(ty.name.as_str()) {
                    if !new_name.starts_with("__dt_") {
                        ty.name = Ident::new(new_name, ty.name.span);
                    }
                }
            }
            if let Some(val) = &mut l.value {
                match val {
                    LetValue::Node(n) => rewrite_element_node(n, renames),
                    LetValue::Expr(e) => rewrite_expr(e, renames),
                    LetValue::Match(m) => rewrite_structural_match(m, renames),
                }
            }
        }
        ContentItem::Children(c) => {
            for port in &mut c.ports {
                rewrite_expr(&mut port.expr, renames);
            }
        }
        ContentItem::Alias(a) => {
            if let Some(ty) = &mut a.type_annotation {
                if let Some(new_name) = renames.get(ty.name.as_str()) {
                    if !new_name.starts_with("__dt_") {
                        ty.name = Ident::new(new_name, ty.name.span);
                    }
                }
            }
            if let Some(val) = &mut a.value {
                rewrite_expr(val, renames);
            }
        }
        ContentItem::Assert(a) => rewrite_expr(&mut a.condition, renames),
        ContentItem::Match(m) => rewrite_structural_match(m, renames),
        ContentItem::State(s) => {
            if let Some(ty) = &mut s.type_annotation {
                if let Some(new_name) = renames.get(ty.name.as_str()) {
                    if !new_name.starts_with("__dt_") {
                        ty.name = Ident::new(new_name, ty.name.span);
                    }
                }
            }
            if let Some(e) = &mut s.default {
                rewrite_expr(e, renames);
            }
        }
        ContentItem::Env(env) => {
            if let Some(ty) = &mut env.type_annotation {
                if let Some(new_name) = renames.get(ty.name.as_str()) {
                    if !new_name.starts_with("__dt_") {
                        ty.name = Ident::new(new_name, ty.name.span);
                    }
                }
            }
            if let Some(e) = &mut env.value {
                rewrite_expr(e, renames);
            }
        }
        ContentItem::InlineExpr(ie) => rewrite_expr(&mut ie.expr, renames),
        ContentItem::Text(_) | ContentItem::ParagraphBreak(_) => {}
    }
}

fn rewrite_element_node(node: &mut ElementNode, renames: &HashMap<String, String>) {
    if let Some(new_name) = renames.get(node.name.as_str()) {
        node.name = Ident::new(new_name, node.name.span);
    }
    if let Some(key) = &mut node.key {
        for part in &mut key.parts {
            rewrite_expr(part, renames);
        }
    }
    for port in &mut node.ports {
        rewrite_expr(&mut port.expr, renames);
    }
    if let Some(slot) = &mut node.content {
        for item in &mut slot.items {
            rewrite_content_item(item, renames);
        }
    }
}

fn rewrite_expr(expr: &mut Expr, renames: &HashMap<String, String>) {
    match expr {
        Expr::Node(node) => rewrite_element_node(node, renames),
        Expr::MemberAccess(m) => rewrite_expr(std::sync::Arc::make_mut(&mut m.target), renames),
        Expr::Index(idx) => {
            rewrite_expr(std::sync::Arc::make_mut(&mut idx.target), renames);
            rewrite_expr(std::sync::Arc::make_mut(&mut idx.index), renames);
        }
        Expr::Ternary(t) => {
            rewrite_expr(std::sync::Arc::make_mut(&mut t.condition), renames);
            rewrite_expr(std::sync::Arc::make_mut(&mut t.then_expr), renames);
            rewrite_expr(std::sync::Arc::make_mut(&mut t.else_expr), renames);
        }
        Expr::Call(c) => {
            for arg in &mut c.args {
                rewrite_expr(arg, renames);
            }
        }
        Expr::MethodCall(m) => {
            rewrite_expr(std::sync::Arc::make_mut(&mut m.target), renames);
            for arg in &mut m.args {
                rewrite_expr(arg, renames);
            }
        }
        Expr::Binary(b) => {
            rewrite_expr(std::sync::Arc::make_mut(&mut b.left), renames);
            rewrite_expr(std::sync::Arc::make_mut(&mut b.right), renames);
        }
        Expr::Unary(u) => rewrite_expr(std::sync::Arc::make_mut(&mut u.operand), renames),
        Expr::Paren(p, _) => rewrite_expr(std::sync::Arc::make_mut(p), renames),
        Expr::ExprDef(def) => {
            let def = std::sync::Arc::make_mut(def);
            for param in &mut def.params {
                if let Some(ty) = &mut param.type_annotation {
                    if let Some(new_name) = renames.get(ty.name.as_str()) {
                        if !new_name.starts_with("__dt_") {
                            ty.name = Ident::new(new_name, ty.name.span);
                        }
                    }
                }
                if let Some(d) = &mut param.default_edge {
                    rewrite_expr(d, renames);
                }
            }
            rewrite_expr(std::sync::Arc::make_mut(&mut def.body), renames);
        }
        Expr::Match(m) => {
            let m = std::sync::Arc::make_mut(m);
            if let Some(s) = &mut m.scrutinee {
                rewrite_expr(std::sync::Arc::make_mut(s), renames);
            }
            for arm in &mut m.arms {
                if let crate::ast::MatchPattern::Condition(c) = &mut arm.pattern {
                    rewrite_expr(c, renames);
                }
                rewrite_expr(&mut arm.body, renames);
            }
        }
        Expr::SlotMux(m) => {
            let m = std::sync::Arc::make_mut(m);
            for (_, e) in &mut m.arms {
                rewrite_expr(std::sync::Arc::make_mut(e), renames);
            }
        }
        Expr::Literal(_) | Expr::Ident(_) | Expr::DomNodeRef(_, _) => {}
    }
}

fn rewrite_structural_match(
    m: &mut crate::ast::StructuralMatchNode,
    renames: &HashMap<String, String>,
) {
    if let Some(s) = &mut m.scrutinee {
        rewrite_expr(s, renames);
    }
    for arm in &mut m.arms {
        if let crate::ast::MatchPattern::Condition(c) = &mut arm.pattern {
            rewrite_expr(c, renames);
        }
        for item in &mut arm.body {
            rewrite_content_item(item, renames);
        }
    }
}

fn resolve_component_enum_literals(
    comp: &mut ComponentDef,
    enums: &HashMap<String, crate::ast::EnumDef>,
) {
    comp.schema_cache.invalidate();
    for param in &mut comp.params {
        if let Some(default_edge) = &mut param.default_edge {
            resolve_expr_enum_literals(default_edge, enums);
        }
    }
    for item in &mut comp.body {
        resolve_content_item_enum_literals(item, enums);
    }
}

fn resolve_content_item_enum_literals(
    item: &mut ContentItem,
    enums: &HashMap<String, crate::ast::EnumDef>,
) {
    match item {
        ContentItem::Node(node) => resolve_element_node_enum_literals(node, enums),
        ContentItem::Let(l) => {
            if let Some(val) = &mut l.value {
                match val {
                    LetValue::Node(n) => resolve_element_node_enum_literals(n, enums),
                    LetValue::Expr(e) => resolve_expr_enum_literals(e, enums),
                    LetValue::Match(m) => resolve_structural_match_enum_literals(m, enums),
                }
            }
        }
        ContentItem::Children(c) => {
            for port in &mut c.ports {
                resolve_expr_enum_literals(&mut port.expr, enums);
            }
        }
        ContentItem::Alias(a) => {
            if let Some(val) = &mut a.value {
                resolve_expr_enum_literals(val, enums);
            }
        }
        ContentItem::Assert(a) => resolve_expr_enum_literals(&mut a.condition, enums),
        ContentItem::Match(m) => resolve_structural_match_enum_literals(m, enums),
        ContentItem::State(s) => {
            if let Some(e) = &mut s.default {
                resolve_expr_enum_literals(e, enums);
            }
        }
        ContentItem::Env(env) => {
            if let Some(e) = &mut env.value {
                resolve_expr_enum_literals(e, enums);
            }
        }
        ContentItem::InlineExpr(ie) => resolve_expr_enum_literals(&mut ie.expr, enums),
        ContentItem::Text(_) | ContentItem::ParagraphBreak(_) => {}
    }
}

fn resolve_element_node_enum_literals(
    node: &mut ElementNode,
    enums: &HashMap<String, crate::ast::EnumDef>,
) {
    if let Some(key) = &mut node.key {
        for part in &mut key.parts {
            resolve_expr_enum_literals(part, enums);
        }
    }
    for port in &mut node.ports {
        resolve_expr_enum_literals(&mut port.expr, enums);
    }
    if let Some(slot) = &mut node.content {
        for item in &mut slot.items {
            resolve_content_item_enum_literals(item, enums);
        }
    }
}

fn resolve_expr_enum_literals(
    expr: &mut Expr,
    enums: &HashMap<String, crate::ast::EnumDef>,
) {
    match expr {
        Expr::MemberAccess(m) => {
            if let Expr::Ident(target_id) = m.target.as_ref() {
                if let Some(enum_def) = enums.get(target_id.as_str()) {
                    if enum_def.has_variant(m.member.as_str()) {
                        *expr = Expr::Literal(crate::ast::Literal::Enum(
                            target_id.as_str().to_string(),
                            m.member.as_str().to_string(),
                            m.span,
                        ));
                        return;
                    }
                }
            }
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut m.target), enums);
        }
        Expr::Node(node) => resolve_element_node_enum_literals(node, enums),
        Expr::Ternary(t) => {
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut t.condition), enums);
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut t.then_expr), enums);
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut t.else_expr), enums);
        }
        Expr::Call(c) => {
            for arg in &mut c.args {
                resolve_expr_enum_literals(arg, enums);
            }
        }
        Expr::MethodCall(m) => {
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut m.target), enums);
            for arg in &mut m.args {
                resolve_expr_enum_literals(arg, enums);
            }
        }
        Expr::Binary(b) => {
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut b.left), enums);
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut b.right), enums);
        }
        Expr::Unary(u) => resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut u.operand), enums),
        Expr::Paren(p, _) => resolve_expr_enum_literals(std::sync::Arc::make_mut(p), enums),
        Expr::ExprDef(def) => {
            let def = std::sync::Arc::make_mut(def);
            for param in &mut def.params {
                if let Some(d) = &mut param.default_edge {
                    resolve_expr_enum_literals(d, enums);
                }
            }
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut def.body), enums);
        }
        Expr::Match(m) => {
            let m = std::sync::Arc::make_mut(m);
            if let Some(s) = &mut m.scrutinee {
                resolve_expr_enum_literals(std::sync::Arc::make_mut(s), enums);
            }
            for arm in &mut m.arms {
                if let crate::ast::MatchPattern::Condition(c) = &mut arm.pattern {
                    resolve_expr_enum_literals(c, enums);
                }
                resolve_expr_enum_literals(&mut arm.body, enums);
            }
        }
        Expr::SlotMux(m) => {
            let m = std::sync::Arc::make_mut(m);
            for (_, e) in &mut m.arms {
                resolve_expr_enum_literals(std::sync::Arc::make_mut(e), enums);
            }
        }
        Expr::Literal(_) | Expr::Ident(_) | Expr::DomNodeRef(_, _) => {}
        Expr::Index(idx) => {
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut idx.target), enums);
            resolve_expr_enum_literals(std::sync::Arc::make_mut(&mut idx.index), enums);
        }
    }
}

fn resolve_structural_match_enum_literals(
    m: &mut crate::ast::StructuralMatchNode,
    enums: &HashMap<String, crate::ast::EnumDef>,
) {
    if let Some(s) = &mut m.scrutinee {
        resolve_expr_enum_literals(s, enums);
    }
    for arm in &mut m.arms {
        if let crate::ast::MatchPattern::Condition(c) = &mut arm.pattern {
            resolve_expr_enum_literals(c, enums);
        }
        for item in &mut arm.body {
            resolve_content_item_enum_literals(item, enums);
        }
    }
}

fn collect_ident_refs_in_top_item(item: &Item, out: &mut HashSet<String>) {
    match item {
        Item::Let(l) => {
            if let Some(val) = &l.value {
                match val {
                    LetValue::Node(n) => collect_ident_refs_in_node(n, out),
                    LetValue::Expr(e) => collect_ident_refs_in_expr(e, out),
                    LetValue::Match(m) => collect_ident_refs_in_match(m, out),
                }
            }
        }
        Item::Env(e) => {
            if let Some(v) = &e.value {
                collect_ident_refs_in_expr(v, out);
            }
        }
        Item::State(s) => {
            if let Some(v) = &s.default {
                collect_ident_refs_in_expr(v, out);
            }
        }
        _ => {}
    }
}

fn collect_ident_refs_in_component(comp: &ComponentDef, out: &mut HashSet<String>) {
    for param in &comp.params {
        if let Some(d) = &param.default_edge {
            collect_ident_refs_in_expr(d, out);
        }
    }
    for item in &comp.body {
        collect_ident_refs_in_content_item(item, out);
    }
}

fn collect_ident_refs_in_content_item(item: &ContentItem, out: &mut HashSet<String>) {
    match item {
        ContentItem::Node(n) => collect_ident_refs_in_node(n, out),
        ContentItem::Let(l) => {
            if let Some(val) = &l.value {
                match val {
                    LetValue::Node(n) => collect_ident_refs_in_node(n, out),
                    LetValue::Expr(e) => collect_ident_refs_in_expr(e, out),
                    LetValue::Match(m) => collect_ident_refs_in_match(m, out),
                }
            }
        }
        ContentItem::Children(c) => {
            for p in &c.ports {
                collect_ident_refs_in_expr(&p.expr, out);
            }
        }
        ContentItem::Alias(a) => {
            if let Some(v) = &a.value {
                collect_ident_refs_in_expr(v, out);
            }
        }
        ContentItem::Assert(a) => collect_ident_refs_in_expr(&a.condition, out),
        ContentItem::Match(m) => collect_ident_refs_in_match(m, out),
        ContentItem::State(s) => {
            if let Some(v) = &s.default {
                collect_ident_refs_in_expr(v, out);
            }
        }
        ContentItem::Env(e) => {
            if let Some(v) = &e.value {
                collect_ident_refs_in_expr(v, out);
            }
        }
        ContentItem::InlineExpr(ie) => collect_ident_refs_in_expr(&ie.expr, out),
        ContentItem::Text(_) | ContentItem::ParagraphBreak(_) => {}
    }
}

fn collect_ident_refs_in_node(node: &ElementNode, out: &mut HashSet<String>) {
    if let Some(k) = &node.key {
        for p in &k.parts {
            collect_ident_refs_in_expr(p, out);
        }
    }
    for p in &node.ports {
        collect_ident_refs_in_expr(&p.expr, out);
    }
    if let Some(slot) = &node.content {
        for item in &slot.items {
            collect_ident_refs_in_content_item(item, out);
        }
    }
}

fn collect_ident_refs_in_match(m: &crate::ast::StructuralMatchNode, out: &mut HashSet<String>) {
    if let Some(s) = &m.scrutinee {
        collect_ident_refs_in_expr(s, out);
    }
    for arm in &m.arms {
        if let crate::ast::MatchPattern::Condition(c) = &arm.pattern {
            collect_ident_refs_in_expr(c, out);
        }
        for item in &arm.body {
            collect_ident_refs_in_content_item(item, out);
        }
    }
}

fn collect_ident_refs_in_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Ident(id) => {
            out.insert(id.as_str().to_string());
        }
        Expr::Call(c) => {
            out.insert(c.callee.as_str().to_string());
            for a in &c.args {
                collect_ident_refs_in_expr(a, out);
            }
        }
        Expr::Node(n) => collect_ident_refs_in_node(n, out),
        Expr::MemberAccess(m) => collect_ident_refs_in_expr(&m.target, out),
        Expr::Index(idx) => {
            collect_ident_refs_in_expr(&idx.target, out);
            collect_ident_refs_in_expr(&idx.index, out);
        }
        Expr::Ternary(t) => {
            collect_ident_refs_in_expr(&t.condition, out);
            collect_ident_refs_in_expr(&t.then_expr, out);
            collect_ident_refs_in_expr(&t.else_expr, out);
        }
        Expr::MethodCall(m) => {
            collect_ident_refs_in_expr(&m.target, out);
            for a in &m.args {
                collect_ident_refs_in_expr(a, out);
            }
        }
        Expr::Binary(b) => {
            collect_ident_refs_in_expr(&b.left, out);
            collect_ident_refs_in_expr(&b.right, out);
        }
        Expr::Unary(u) => collect_ident_refs_in_expr(&u.operand, out),
        Expr::Paren(p, _) => collect_ident_refs_in_expr(p, out),
        Expr::ExprDef(def) => {
            for p in &def.params {
                if let Some(d) = &p.default_edge {
                    collect_ident_refs_in_expr(d, out);
                }
            }
            collect_ident_refs_in_expr(&def.body, out);
        }
        Expr::Match(m) => {
            if let Some(s) = &m.scrutinee {
                collect_ident_refs_in_expr(s, out);
            }
            for arm in &m.arms {
                if let crate::ast::MatchPattern::Condition(c) = &arm.pattern {
                    collect_ident_refs_in_expr(c, out);
                }
                collect_ident_refs_in_expr(&arm.body, out);
            }
        }
        Expr::SlotMux(m) => {
            for (_, e) in &m.arms {
                collect_ident_refs_in_expr(e, out);
            }
        }
        Expr::Literal(_) | Expr::DomNodeRef(_, _) => {}
    }
}

fn rewrite_let_idents_in_component(
    comp: &mut ComponentDef,
    let_renames: &HashMap<String, String>,
) {
    let mut shadowed: HashSet<String> = HashSet::new();
    for param in &comp.params {
        shadowed.insert(param.name.as_str().to_string());
    }
    for param in &mut comp.params {
        if let Some(d) = &mut param.default_edge {
            rewrite_let_idents_in_expr(d, let_renames, &shadowed);
        }
    }
    for item in &comp.body {
        match item {
            ContentItem::Let(l) => {
                shadowed.insert(l.name.as_str().to_string());
            }
            ContentItem::State(s) => {
                shadowed.insert(s.name.as_str().to_string());
            }
            ContentItem::Alias(a) => {
                shadowed.insert(a.name.as_str().to_string());
            }
            ContentItem::Env(e) => {
                shadowed.insert(e.name.as_str().to_string());
            }
            _ => {}
        }
    }
    for item in &mut comp.body {
        rewrite_let_idents_in_content_item(item, let_renames, &shadowed);
    }
}

fn rewrite_let_idents_in_content_item(
    item: &mut ContentItem,
    let_renames: &HashMap<String, String>,
    shadowed: &HashSet<String>,
) {
    match item {
        ContentItem::Node(n) => rewrite_let_idents_in_node(n, let_renames, shadowed),
        ContentItem::Let(l) => {
            if let Some(val) = &mut l.value {
                match val {
                    LetValue::Node(n) => rewrite_let_idents_in_node(n, let_renames, shadowed),
                    LetValue::Expr(e) => rewrite_let_idents_in_expr(e, let_renames, shadowed),
                    LetValue::Match(m) => rewrite_let_idents_in_match(m, let_renames, shadowed),
                }
            }
        }
        ContentItem::Children(c) => {
            for p in &mut c.ports {
                rewrite_let_idents_in_expr(&mut p.expr, let_renames, shadowed);
            }
        }
        ContentItem::Alias(a) => {
            if let Some(v) = &mut a.value {
                rewrite_let_idents_in_expr(v, let_renames, shadowed);
            }
        }
        ContentItem::Assert(a) => {
            rewrite_let_idents_in_expr(&mut a.condition, let_renames, shadowed)
        }
        ContentItem::Match(m) => rewrite_let_idents_in_match(m, let_renames, shadowed),
        ContentItem::State(s) => {
            if let Some(v) = &mut s.default {
                rewrite_let_idents_in_expr(v, let_renames, shadowed);
            }
        }
        ContentItem::Env(e) => {
            if let Some(v) = &mut e.value {
                rewrite_let_idents_in_expr(v, let_renames, shadowed);
            }
        }
        ContentItem::InlineExpr(ie) => {
            rewrite_let_idents_in_expr(&mut ie.expr, let_renames, shadowed)
        }
        ContentItem::Text(_) | ContentItem::ParagraphBreak(_) => {}
    }
}

fn rewrite_let_idents_in_node(
    node: &mut ElementNode,
    let_renames: &HashMap<String, String>,
    shadowed: &HashSet<String>,
) {
    if let Some(k) = &mut node.key {
        for p in &mut k.parts {
            rewrite_let_idents_in_expr(p, let_renames, shadowed);
        }
    }
    for p in &mut node.ports {
        rewrite_let_idents_in_expr(&mut p.expr, let_renames, shadowed);
    }
    if let Some(slot) = &mut node.content {
        let mut inner_shadowed = shadowed.clone();
        for item in &slot.items {
            if let ContentItem::Let(l) = item {
                inner_shadowed.insert(l.name.as_str().to_string());
            }
        }
        for item in &mut slot.items {
            rewrite_let_idents_in_content_item(item, let_renames, &inner_shadowed);
        }
    }
}

fn rewrite_let_idents_in_match(
    m: &mut crate::ast::StructuralMatchNode,
    let_renames: &HashMap<String, String>,
    shadowed: &HashSet<String>,
) {
    if let Some(s) = &mut m.scrutinee {
        rewrite_let_idents_in_expr(s, let_renames, shadowed);
    }
    for arm in &mut m.arms {
        if let crate::ast::MatchPattern::Condition(c) = &mut arm.pattern {
            rewrite_let_idents_in_expr(c, let_renames, shadowed);
        }
        let mut inner_shadowed = shadowed.clone();
        for item in &arm.body {
            if let ContentItem::Let(l) = item {
                inner_shadowed.insert(l.name.as_str().to_string());
            }
        }
        for item in &mut arm.body {
            rewrite_let_idents_in_content_item(item, let_renames, &inner_shadowed);
        }
    }
}

fn rewrite_let_idents_in_expr(
    expr: &mut Expr,
    let_renames: &HashMap<String, String>,
    shadowed: &HashSet<String>,
) {
    match expr {
        Expr::Ident(id) => {
            let name = id.as_str();
            if !shadowed.contains(name) {
                if let Some(new_name) = let_renames.get(name) {
                    *id = Ident::new(new_name, id.span);
                }
            }
        }
        Expr::Call(c) => {
            let name = c.callee.as_str();
            if !shadowed.contains(name) {
                if let Some(new_name) = let_renames.get(name) {
                    c.callee = Ident::new(new_name, c.callee.span);
                }
            }
            for a in &mut c.args {
                rewrite_let_idents_in_expr(a, let_renames, shadowed);
            }
        }
        Expr::Node(n) => rewrite_let_idents_in_node(n, let_renames, shadowed),
        Expr::MemberAccess(m) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut m.target), let_renames, shadowed)
        }
        Expr::Index(idx) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut idx.target), let_renames, shadowed);
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut idx.index), let_renames, shadowed);
        }
        Expr::Ternary(t) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut t.condition), let_renames, shadowed);
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut t.then_expr), let_renames, shadowed);
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut t.else_expr), let_renames, shadowed);
        }
        Expr::MethodCall(m) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut m.target), let_renames, shadowed);
            for a in &mut m.args {
                rewrite_let_idents_in_expr(a, let_renames, shadowed);
            }
        }
        Expr::Binary(b) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut b.left), let_renames, shadowed);
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut b.right), let_renames, shadowed);
        }
        Expr::Unary(u) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(&mut u.operand), let_renames, shadowed)
        }
        Expr::Paren(p, _) => {
            rewrite_let_idents_in_expr(std::sync::Arc::make_mut(p), let_renames, shadowed)
        }
        Expr::ExprDef(def) => {
            let def = std::sync::Arc::make_mut(def);
            let mut inner_shadowed = shadowed.clone();
            for p in &def.params {
                inner_shadowed.insert(p.name.as_str().to_string());
            }
            for p in &mut def.params {
                if let Some(d) = &mut p.default_edge {
                    rewrite_let_idents_in_expr(d, let_renames, &inner_shadowed);
                }
            }
            rewrite_let_idents_in_expr(
                std::sync::Arc::make_mut(&mut def.body),
                let_renames,
                &inner_shadowed,
            );
        }
        Expr::Match(m) => {
            let m = std::sync::Arc::make_mut(m);
            if let Some(s) = &mut m.scrutinee {
                rewrite_let_idents_in_expr(std::sync::Arc::make_mut(s), let_renames, shadowed);
            }
            for arm in &mut m.arms {
                if let crate::ast::MatchPattern::Condition(c) = &mut arm.pattern {
                    rewrite_let_idents_in_expr(c, let_renames, shadowed);
                }
                rewrite_let_idents_in_expr(&mut arm.body, let_renames, shadowed);
            }
        }
        Expr::SlotMux(m) => {
            let m = std::sync::Arc::make_mut(m);
            for (_, e) in &mut m.arms {
                rewrite_let_idents_in_expr(std::sync::Arc::make_mut(e), let_renames, shadowed);
            }
        }
        Expr::Literal(_) | Expr::DomNodeRef(_, _) => {}
    }
}


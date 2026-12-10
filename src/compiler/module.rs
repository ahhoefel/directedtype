use crate::ast::{
    ComponentDef, ContentItem, Document, ElementNode, Expr, Ident, Item, LetValue,
    UseDeclaration,
};
use crate::compiler::error::{AmbiguousOverloadDetails, CompileError};
use crate::parser::parse_document_with_file;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Trait for resolving and loading source files (supports disk and in-memory virtual filesystems).
pub trait FileResolver {
    fn read(&self, path: &Path) -> Result<String, String>;
    fn canonicalize(&self, path: &Path) -> Result<PathBuf, String> {
        Ok(normalize_path(path))
    }
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| e.to_string())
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

    // 1. Index locally declared components in the root document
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
                base_dir,
                resolver,
                &mut registry,
                &mut imported_items,
                &mut active_stack,
                &mut cache,
                &mut module_exports,
                &mut all_module_enums,
            )?;
        }
    }

    Ok((registry, imported_items, all_module_enums))
}

#[allow(clippy::too_many_arguments)]
fn resolve_use_decl<R: FileResolver>(
    u: &UseDeclaration,
    base_dir: &Path,
    resolver: &R,
    registry: &mut HashMap<String, Vec<ComponentDef>>,
    imported_items: &mut Vec<crate::ast::Item>,
    active_stack: &mut HashSet<PathBuf>,
    cache: &mut HashMap<PathBuf, Document>,
    module_exports: &mut HashMap<PathBuf, HashMap<String, Vec<ComponentDef>>>,
    all_module_enums: &mut HashMap<String, crate::ast::EnumDef>,
) -> Result<(), CompileError> {
    if u.path.ends_with(".wasm") {
        return Ok(());
    }
    let raw_path = Path::new(&u.path);
    if crate::span::is_components_lang_path(raw_path) {
        return Err(CompileError::ImportError {
            path: u.path.clone(),
            message: "Built-in declarations in 'components/lang/' are automatically in scope and cannot be explicitly imported".to_string(),
            span: u.span,
        });
    }
    let mut resolved_path = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        base_dir.join(raw_path)
    };

    if !raw_path.is_absolute() && resolver.read(&resolved_path).is_err() {
        if resolver.read(raw_path).is_ok() {
            resolved_path = raw_path.to_path_buf();
        } else if let Ok(stripped) = raw_path.strip_prefix("..") {
            if resolver.read(stripped).is_ok() {
                resolved_path = stripped.to_path_buf();
            } else if resolver.read(&base_dir.join(stripped)).is_ok() {
                resolved_path = base_dir.join(stripped);
            }
        }
    }

    let canonical_path = resolver
        .canonicalize(&resolved_path)
        .unwrap_or_else(|_| normalize_path(&resolved_path));

    if crate::span::is_components_lang_path(&resolved_path)
        || crate::span::is_components_lang_path(&canonical_path)
    {
        return Err(CompileError::ImportError {
            path: u.path.clone(),
            message: "Built-in declarations in 'components/lang/' are automatically in scope and cannot be explicitly imported".to_string(),
            span: u.span,
        });
    }

    // Cycle detection on the active resolution stack
    if !active_stack.insert(canonical_path.clone()) {
        return Err(CompileError::CyclicImport {
            path: u.path.clone(),
            span: u.span,
        });
    }

    // Fetch parsed document from cache or load and parse it
    let imported_doc = if let Some(cached) = cache.get(&canonical_path) {
        cached.clone()
    } else {
        let source = resolver.read(&resolved_path).map_err(|e| CompileError::ImportError {
            path: u.path.clone(),
            message: e,
            span: u.span,
        })?;

        let normalized_resolved = normalize_path(&resolved_path);
        let parsed = parse_document_with_file(&source, &normalized_resolved).map_err(|e| {
            CompileError::ImportError {
                path: u.path.clone(),
                message: format!("Parse error in '{}': {}", u.path, e),
                span: u.span,
            }
        })?;

        cache.insert(canonical_path.clone(), parsed.clone());
        parsed
    };

    let imported_base_dir = resolved_path.parent().unwrap_or(Path::new("."));

    // Resolve this module's own \use declarations into a hermetic module-local scope
    let mut nested_registry: HashMap<String, Vec<ComponentDef>> = HashMap::new();
    let mut nested_imported_items = Vec::new();
    for item in &imported_doc.items {
        if let Item::Use(nested_u) = item {
            resolve_use_decl(
                nested_u,
                imported_base_dir,
                resolver,
                &mut nested_registry,
                &mut nested_imported_items,
                active_stack,
                cache,
                module_exports,
                all_module_enums,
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

    let mut exported_comp_names: HashSet<String> = HashSet::new();
    let mut exported_top_items: Vec<crate::ast::Item> = Vec::new();
    let mut aliased_target_comp: Option<(String, String, crate::span::Span, Vec<ComponentDef>)> =
        None;

    if !u.items.is_empty() {
        // Named symbol imports: \use { a, b as c } from "..."
        for use_item in &u.items {
            let symbol_name = use_item.name.as_str();
            let mut found = false;

            // 1. Check if it's a component defined directly in this file
            if imported_components.contains_key(symbol_name) {
                found = true;
                exported_comp_names.insert(symbol_name.to_string());
            }

            // 2. Check if it's an available enum defined directly in this file
            if let Some(e) = available_enums.get(symbol_name) {
                found = true;
                let mut target_enum = e.clone();
                if let Some(alias) = &use_item.alias {
                    target_enum.name = Ident::new(alias.as_str(), alias.span);
                    all_module_enums.insert(alias.as_str().to_string(), target_enum.clone());
                }
                exported_top_items.push(Item::Enum(target_enum));
            }

            // 3. Check top-level items (Let, Env, State) defined directly in this file
            for item in &imported_doc.items {
                match item {
                    Item::Let(l) if l.name.as_str() == symbol_name => {
                        found = true;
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
                return Err(CompileError::ImportError {
                    path: u.path.clone(),
                    message: format!(
                        "Cannot import '{}': symbol not found in '{}'",
                        symbol_name, u.path
                    ),
                    span: use_item.name.span,
                });
            }
        }
    } else if let Some(alias) = &u.alias {
        if imported_components.is_empty() {
            for item in &imported_doc.items {
                if let Item::Enum(e) = item {
                    let mut aliased_enum = e.clone();
                    aliased_enum.name = alias.clone();
                    all_module_enums.insert(alias.as_str().to_string(), aliased_enum.clone());
                    exported_top_items.push(Item::Enum(aliased_enum));
                }
            }
        }

        let alias_name = alias.as_str();
        let file_stem = raw_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");

        if !imported_components.is_empty() {
            let (original_name, target_comps) =
                if let Some(comps) = imported_components.get(file_stem) {
                    (file_stem.to_string(), comps.clone())
                } else if imported_components.len() == 1 {
                    let (name, comps) = imported_components.iter().next().unwrap();
                    (name.clone(), comps.clone())
                } else if let Some(comps) = imported_components.get(alias_name) {
                    (alias_name.to_string(), comps.clone())
                } else {
                    return Err(CompileError::ImportError {
                        path: u.path.clone(),
                        message: format!(
                            "Cannot alias import '{}' as '{}': file defines {} components ({:?}) and none matches file stem '{}'",
                            u.path,
                            alias_name,
                            imported_components.len(),
                            imported_components.keys().collect::<Vec<_>>(),
                            file_stem
                        ),
                        span: alias.span,
                    });
                };

            exported_comp_names.insert(original_name.clone());
            aliased_target_comp = Some((
                original_name,
                alias_name.to_string(),
                alias.span,
                target_comps,
            ));
        }
    } else {
        // Plain \use "...": export only items and components defined directly in `imported_doc`
        for item in &imported_doc.items {
            match item {
                Item::Let(l) => {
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
                    exported_top_items.push(Item::Let(target_let));
                }
                Item::Env(env) => {
                    let mut target_env = env.clone();
                    if let Some(e) = &mut target_env.value {
                        resolve_expr_enum_literals(e, &module_scope_enums);
                    }
                    exported_top_items.push(Item::Env(target_env));
                }
                Item::Enum(e) => {
                    exported_top_items.push(Item::Enum(e.clone()));
                }
                _ => {}
            }
        }
        exported_comp_names.extend(imported_components.keys().cloned());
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

    // Mangle unexported internal/transitive helper components
    let mut renames: HashMap<String, String> = HashMap::new();
    for comp_name in &reachable {
        if !exported_comp_names.contains(comp_name) && !comp_name.starts_with("__dt_") {
            let mangled = format!("__dt_{:x}_{}", path_hash, comp_name);
            renames.insert(comp_name.clone(), mangled);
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
                    comp.name = Ident::new(target_name.clone(), comp.name.span);
                    register_component_overload(registry, comp)?;
                }
            }
        }
    }

    // Register exported components under their imported/aliased names
    if !u.items.is_empty() {
        for use_item in &u.items {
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
    } else if let Some((original_name, alias_name, alias_span, target_comps)) = aliased_target_comp
    {
        for target_comp in target_comps {
            let mut comp = target_comp.clone();
            let mut local_renames = renames.clone();
            if original_name != alias_name {
                local_renames.insert(original_name.clone(), alias_name.clone());
            }
            rewrite_component_node_names(&mut comp, &local_renames);
            comp.name = Ident::new(&alias_name, alias_span);
            register_component_overload(registry, comp)?;
        }
    } else {
        for (_name, comps) in imported_components {
            for mut comp in comps {
                rewrite_component_node_names(&mut comp, &renames);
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
                        LetValue::Node(n) => rewrite_element_node(n, &renames),
                        LetValue::Expr(e) => rewrite_expr(e, &renames),
                        LetValue::Match(m) => rewrite_structural_match(m, &renames),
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


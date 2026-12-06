//! Grammars from the tree-sitter language pack, which downloads prebuilt
//! parsers on first use. Every call into the pack crate is in this file.

use std::path::Path;

use tree_sitter::Language;
use tree_sitter_language_pack as pack;

use crate::types::Visibility;

use super::generic::GenericLanguage;
use super::resolver::ResolverStrategy;

// Check the pack's newly tagged languages against this list at every upgrade.
const TAGGED_BUT_NOT_CODE: [&str; 6] = [
    "beancount",
    "bibtex",
    "chatito",
    "properties",
    "strictdoc",
    "udev",
];

/// Process-wide. The pack adds its own versioned directories below `cache_base`.
pub fn configure(cache_base: &Path) -> Result<(), String> {
    pack::configure(&pack::PackConfig {
        cache_dir: Some(cache_base.to_path_buf()),
        languages: None,
        groups: None,
    })
    .map_err(|e| format!("Cannot configure the language pack: {e}"))
}

/// `extension` has its leading dot. No network access.
pub fn language_for_extension(extension: &str) -> Option<&'static str> {
    let name = pack::detect_language_from_extension(extension.trim_start_matches('.'))?;
    (pack::get_tags_query(name).is_some() && !TAGGED_BUT_NOT_CODE.contains(&name)).then_some(name)
}

/// Downloads the pack's parser bundle when the grammar is not cached yet.
pub fn load(name: &str) -> Result<(Language, GenericLanguage), String> {
    let grammar = pack::get_language(name)
        .map_err(|e| format!("Cannot load the {name} grammar from the language pack: {e}"))?;
    let (imports, resolvers) = imports_of(name);
    let generic = GenericLanguage::new(
        &grammar,
        pack::get_tags_query(name),
        imports,
        resolvers,
        Visibility::Private,
    )
    .map_err(|e| format!("The {name} queries do not compile for the pack's grammar: {e}"))?;
    Ok((grammar, generic))
}

const PYTHON_IMPORTS: &str = r#"
(import_statement
  name: [(dotted_name) @import.specifier
         (aliased_import name: (dotted_name) @import.specifier)])

(import_from_statement
  module_name: [(dotted_name) (relative_import)] @import.specifier)

(import_from_statement
  module_name: [(dotted_name) (relative_import)] @import.specifier
  name: [(dotted_name) @import.symbol
         (aliased_import name: (dotted_name) @import.symbol)])
"#;

// A system include, `<stdio.h>`, is a different node and is left out.
const C_IMPORTS: &str = "(preproc_include path: (string_literal) @import.specifier)";

/// The pack has no import queries, so these are Cartographer's own. A language
/// without an entry is indexed for its symbols only.
fn imports_of(name: &str) -> (Option<&'static str>, Vec<ResolverStrategy>) {
    match name {
        "python" => (
            Some(PYTHON_IMPORTS),
            vec![ResolverStrategy::ModulePath {
                separator: ".".to_string(),
                extensions: vec![".py".to_string()],
                root_marker: None,
                source_dirs: Vec::new(),
                index_names: vec!["__init__".to_string()],
                strip_prefixes: Vec::new(),
            }],
        ),
        "c" | "cpp" => {
            let extensions = [".h", ".hpp", ".hh", ".hxx"].map(str::to_string).to_vec();
            (
                Some(C_IMPORTS),
                vec![
                    ResolverStrategy::RelativePath {
                        extensions: extensions.clone(),
                        index_names: Vec::new(),
                    },
                    // A plain `"dir/util.h"` is searched for from each ancestor
                    // directory, which stands in for the compiler's include paths.
                    ResolverStrategy::ModulePath {
                        separator: "/".to_string(),
                        extensions,
                        root_marker: None,
                        source_dirs: Vec::new(),
                        index_names: Vec::new(),
                        strip_prefixes: Vec::new(),
                    },
                ],
            )
        }
        _ => (None, Vec::new()),
    }
}

#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;

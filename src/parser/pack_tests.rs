use std::fs;
use std::path::Path;

use crate::parser::parse_file;
use crate::parser::registry::{BuiltinLanguage, Extractor, LanguageDef, LanguageRegistry};
use crate::types::SymbolKind;

// One directory for every test: the pack's cache directory is a process-wide setting.
const CACHE_BASE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/pack-cache");

fn registry_with_pack() -> LanguageRegistry {
    let mut registry = LanguageRegistry::builtin();
    registry
        .enable_pack(Path::new(CACHE_BASE))
        .expect("the pack accepts a cache directory");
    registry
}

#[test]
fn a_pack_code_language_is_supported_only_once_the_pack_is_enabled() {
    assert!(!LanguageRegistry::builtin().supports_path("/p/main.py"));
    assert!(registry_with_pack().supports_path("/p/main.py"));
}

#[test]
fn a_pack_language_without_a_tags_query_is_not_supported() {
    assert!(!registry_with_pack().supports_path("/p/data.json"));
}

#[test]
fn a_tagged_pack_language_that_is_not_code_is_not_supported() {
    assert!(!registry_with_pack().supports_path("/p/app.properties"));
}

#[test]
fn a_builtin_language_keeps_its_extension_when_the_pack_is_enabled() {
    let registry = registry_with_pack();

    let def = registry
        .for_path("/p/lib.rs")
        .expect("a builtin needs no loading")
        .expect(".rs is supported");

    assert_eq!(def.name, "rust");
    assert!(matches!(def.extractor, Extractor::Rust));
}

#[test]
fn a_registered_language_takes_an_extension_from_the_pack() {
    let mut registry = registry_with_pack();
    registry.register(LanguageDef {
        name: "my-python".to_string(),
        extensions: vec![".py".to_string()],
        grammar: BuiltinLanguage::Ruby.grammar(),
        extractor: Extractor::Ruby,
    });

    let def = registry
        .for_path("/p/main.py")
        .expect("a registered language needs no loading")
        .expect(".py is supported");

    assert_eq!(def.name, "my-python");
}

// Needs the network on its first run: it downloads the pack's parser bundle.
#[test]
fn a_python_file_is_parsed_with_the_pack_grammar_and_its_tags() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("greeter.py");
    fs::write(
        &file,
        "class Greeter:\n    pass\n\ndef greet():\n    pass\n",
    )
    .expect("write");

    let parsed = parse_file(&registry_with_pack(), file.to_str().expect("utf-8 path"))
        .expect("python parses");

    assert_eq!(parsed.language, "python");
    let symbols: Vec<(&str, &SymbolKind, usize)> = parsed
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), &s.kind, s.line))
        .collect();
    assert_eq!(
        symbols,
        vec![
            ("Greeter", &SymbolKind::Class, 1),
            ("greet", &SymbolKind::Function, 4),
        ]
    );
}

// The tests below need the network on their first run, like the one above.

/// Writes `files` (relative path, content) under a new directory and returns
/// it with the imports of the first file as (target, specifier, symbols).
fn imports_of_first(
    files: &[(&str, &str)],
) -> (tempfile::TempDir, Vec<(String, String, Vec<String>)>) {
    let dir = tempfile::tempdir().expect("tempdir");
    for (path, content) in files {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().expect("a file has a parent")).expect("mkdir");
        fs::write(file, content).expect("write");
    }
    let first = dir.path().join(files[0].0);
    let parsed = parse_file(&registry_with_pack(), first.to_str().expect("utf-8 path"))
        .expect("the file parses");
    let imports = parsed
        .imports
        .into_iter()
        .map(|edge| (edge.target, edge.specifier, edge.symbols))
        .collect();
    (dir, imports)
}

fn path_in(dir: &tempfile::TempDir, relative: &str) -> String {
    dir.path()
        .join(relative)
        .to_str()
        .expect("utf-8 path")
        .to_string()
}

#[test]
fn a_python_import_of_a_project_module_is_an_edge_to_its_file() {
    let (dir, imports) = imports_of_first(&[("app.py", "import helpers\n"), ("helpers.py", "")]);

    assert_eq!(
        imports,
        vec![(path_in(&dir, "helpers.py"), "helpers".to_string(), vec![])]
    );
}

#[test]
fn a_python_from_import_names_the_imported_symbols() {
    let (dir, imports) = imports_of_first(&[
        ("app.py", "from models.user import User, Admin as Boss\n"),
        ("models/user.py", ""),
    ]);

    assert_eq!(
        imports,
        vec![(
            path_in(&dir, "models/user.py"),
            "models.user".to_string(),
            vec!["User".to_string(), "Admin".to_string()]
        )]
    );
}

#[test]
fn a_python_import_of_a_package_is_an_edge_to_its_init_file() {
    let (dir, imports) =
        imports_of_first(&[("app.py", "import models\n"), ("models/__init__.py", "")]);

    assert_eq!(
        imports,
        vec![(
            path_in(&dir, "models/__init__.py"),
            "models".to_string(),
            vec![]
        )]
    );
}

#[test]
fn a_python_relative_import_is_an_edge_to_the_sibling_module() {
    let (dir, imports) = imports_of_first(&[
        ("pkg/app.py", "from .helpers import greet\n"),
        ("pkg/helpers.py", ""),
    ]);

    assert_eq!(
        imports,
        vec![(
            path_in(&dir, "pkg/helpers.py"),
            ".helpers".to_string(),
            vec!["greet".to_string()]
        )]
    );
}

#[test]
fn a_python_import_of_an_installed_module_has_no_edge() {
    let (_dir, imports) = imports_of_first(&[("app.py", "import os\n")]);

    assert_eq!(imports, vec![]);
}

#[test]
fn a_quoted_c_include_is_an_edge_and_a_system_include_is_not() {
    let (dir, imports) = imports_of_first(&[
        ("main.c", "#include <stdio.h>\n#include \"util.h\"\n"),
        ("util.h", ""),
    ]);

    assert_eq!(
        imports,
        vec![(path_in(&dir, "util.h"), "util.h".to_string(), vec![])]
    );
}

#[test]
fn a_cpp_include_that_climbs_a_directory_resolves_to_a_plain_path() {
    let (dir, imports) = imports_of_first(&[
        ("src/main.cpp", "#include \"../inc/shape.hpp\"\n"),
        ("inc/shape.hpp", ""),
    ]);

    assert_eq!(
        imports,
        vec![(
            path_in(&dir, "inc/shape.hpp"),
            "../inc/shape.hpp".to_string(),
            vec![]
        )]
    );
}

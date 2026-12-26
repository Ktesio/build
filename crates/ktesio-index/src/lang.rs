//! Supported languages: grammar, definition query, and export rules.
//!
//! Each query captures a definition node as `@<kind>` and its name as
//! `@name`. Queries are compiled once per process and shared by threads.

use std::sync::OnceLock;

use tree_sitter::{Language, Query};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    CSharp,
    Kotlin,
}

impl Lang {
    pub const ALL: [Lang; 9] = [
        Lang::Rust,
        Lang::TypeScript,
        Lang::Tsx,
        Lang::JavaScript,
        Lang::Python,
        Lang::Go,
        Lang::Java,
        Lang::CSharp,
        Lang::Kotlin,
    ];

    /// Language for a path, by extension. Vue and Svelte files are handled
    /// by extracting their script block as TypeScript.
    pub fn for_path(path: &str) -> Option<Lang> {
        let ext = path.rsplit_once('.')?.1;
        Some(match ext {
            "rs" => Lang::Rust,
            "ts" | "mts" | "cts" | "vue" | "svelte" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
            "py" | "pyi" => Lang::Python,
            "go" => Lang::Go,
            "java" => Lang::Java,
            "cs" => Lang::CSharp,
            "kt" | "kts" => Lang::Kotlin,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::TypeScript => "typescript",
            Lang::Tsx => "tsx",
            Lang::JavaScript => "javascript",
            Lang::Python => "python",
            Lang::Go => "go",
            Lang::Java => "java",
            Lang::CSharp => "csharp",
            Lang::Kotlin => "kotlin",
        }
    }

    pub fn language(self) -> Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::Java => tree_sitter_java::LANGUAGE.into(),
            Lang::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Lang::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
        }
    }

    fn source(self) -> &'static str {
        match self {
            Lang::Rust => RUST,
            Lang::TypeScript | Lang::Tsx => TS,
            Lang::JavaScript => JS,
            Lang::Python => PY,
            Lang::Go => GO,
            Lang::Java => JAVA,
            Lang::CSharp => CSHARP,
            Lang::Kotlin => KOTLIN,
        }
    }

    pub fn query(self) -> &'static Query {
        static Q: [OnceLock<Query>; 9] = [const { OnceLock::new() }; 9];
        let i = Lang::ALL.iter().position(|l| *l == self).expect("listed");
        Q[i].get_or_init(|| {
            Query::new(&self.language(), self.source())
                .unwrap_or_else(|e| panic!("{} query: {e}", self.name()))
        })
    }

    fn import_source(self) -> &'static str {
        match self {
            Lang::Rust => RUST_IMPORTS,
            Lang::TypeScript | Lang::Tsx => TS_IMPORTS,
            Lang::JavaScript => JS_IMPORTS,
            Lang::Python => PY_IMPORTS,
            Lang::Go => GO_IMPORTS,
            Lang::Java => JAVA_IMPORTS,
            Lang::CSharp => CSHARP_IMPORTS,
            Lang::Kotlin => KOTLIN_IMPORTS,
        }
    }

    pub fn import_query(self) -> &'static Query {
        static Q: [OnceLock<Query>; 9] = [const { OnceLock::new() }; 9];
        let i = Lang::ALL.iter().position(|l| *l == self).expect("listed");
        Q[i].get_or_init(|| {
            Query::new(&self.language(), self.import_source())
                .unwrap_or_else(|e| panic!("{} import query: {e}", self.name()))
        })
    }
}

/// Languages handled by lightweight pure-Rust structural scanners (no C
/// tree-sitter grammars, keeping the `ktb` binary strictly under 28 MB).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScanLang {
    C,
    Cpp,
    Swift,
    Ruby,
    Php,
    Dart,
    Sql,
    Shell,
    Hcl,
    Elixir,
    Zig,
    Protobuf,
    Graphql,
    Yaml,
    Toml,
    Markdown,
    Css,
}

impl ScanLang {
    pub fn for_path(path: &str) -> Option<ScanLang> {
        let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
        Some(match ext.as_str() {
            "c" | "h" => ScanLang::C,
            "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" | "ipp" | "tpp" => ScanLang::Cpp,
            "swift" => ScanLang::Swift,
            "rb" | "rake" | "gemspec" => ScanLang::Ruby,
            "php" | "phtml" => ScanLang::Php,
            "dart" => ScanLang::Dart,
            "sql" => ScanLang::Sql,
            "sh" | "bash" | "zsh" => ScanLang::Shell,
            "tf" | "tfvars" | "hcl" => ScanLang::Hcl,
            "ex" | "exs" => ScanLang::Elixir,
            "zig" => ScanLang::Zig,
            "proto" => ScanLang::Protobuf,
            "graphql" | "gql" => ScanLang::Graphql,
            "yaml" | "yml" => ScanLang::Yaml,
            "toml" => ScanLang::Toml,
            "md" | "mdx" => ScanLang::Markdown,
            "css" | "scss" | "less" => ScanLang::Css,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            ScanLang::C => "c",
            ScanLang::Cpp => "cpp",
            ScanLang::Swift => "swift",
            ScanLang::Ruby => "ruby",
            ScanLang::Php => "php",
            ScanLang::Dart => "dart",
            ScanLang::Sql => "sql",
            ScanLang::Shell => "shell",
            ScanLang::Hcl => "hcl",
            ScanLang::Elixir => "elixir",
            ScanLang::Zig => "zig",
            ScanLang::Protobuf => "protobuf",
            ScanLang::Graphql => "graphql",
            ScanLang::Yaml => "yaml",
            ScanLang::Toml => "toml",
            ScanLang::Markdown => "markdown",
            ScanLang::Css => "css",
        }
    }

    pub fn is_doc_or_config(self) -> bool {
        matches!(
            self,
            ScanLang::Css | ScanLang::Yaml | ScanLang::Toml | ScanLang::Markdown
        )
    }
}

/// True when `path` is supported by either a tree-sitter grammar or a
/// pure-Rust structural scanner.
pub fn is_supported(path: &str) -> bool {
    Lang::for_path(path).is_some() || ScanLang::for_path(path).is_some()
}

const RUST: &str = r#"
(function_item name: (identifier) @name) @function
(function_signature_item name: (identifier) @name) @function
(struct_item name: (type_identifier) @name) @struct
(union_item name: (type_identifier) @name) @struct
(enum_item name: (type_identifier) @name) @enum
(trait_item name: (type_identifier) @name) @trait
(type_item name: (type_identifier) @name) @type
(const_item name: (identifier) @name) @const
(static_item name: (identifier) @name) @const
(mod_item name: (identifier) @name) @module
(macro_definition name: (identifier) @name) @macro
"#;

const JS: &str = r#"
(function_declaration name: (identifier) @name) @function
(generator_function_declaration name: (identifier) @name) @function
(class_declaration name: (identifier) @name) @class
(method_definition name: (_) @name) @method
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @function
"#;

const TS: &str = r#"
(function_declaration name: (identifier) @name) @function
(generator_function_declaration name: (identifier) @name) @function
(function_signature name: (identifier) @name) @function
(class_declaration name: (type_identifier) @name) @class
(abstract_class_declaration name: (type_identifier) @name) @class
(method_definition name: (_) @name) @method
(method_signature name: (_) @name) @method
(abstract_method_signature name: (_) @name) @method
(interface_declaration name: (type_identifier) @name) @interface
(type_alias_declaration name: (type_identifier) @name) @type
(enum_declaration name: (identifier) @name) @enum
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @function
"#;

const PY: &str = r#"
(function_definition name: (identifier) @name) @function
(class_definition name: (identifier) @name) @class
"#;

const GO: &str = r#"
(function_declaration name: (identifier) @name) @function
(method_declaration name: (field_identifier) @name) @method
(type_spec name: (type_identifier) @name) @type
(const_spec name: (identifier) @name) @const
"#;

const JAVA: &str = r#"
(class_declaration name: (identifier) @name) @class
(interface_declaration name: (identifier) @name) @interface
(enum_declaration name: (identifier) @name) @enum
(record_declaration name: (identifier) @name) @class
(annotation_type_declaration name: (identifier) @name) @interface
(method_declaration name: (identifier) @name) @method
(constructor_declaration name: (identifier) @name) @method
"#;

const CSHARP: &str = r#"
(class_declaration name: (identifier) @name) @class
(interface_declaration name: (identifier) @name) @interface
(struct_declaration name: (identifier) @name) @struct
(enum_declaration name: (identifier) @name) @enum
(record_declaration name: (identifier) @name) @class
(method_declaration name: (identifier) @name) @method
(constructor_declaration name: (identifier) @name) @method
(property_declaration name: (identifier) @name) @property
"#;

const KOTLIN: &str = r#"
(class_declaration name: (identifier) @name) @class
(object_declaration name: (identifier) @name) @class
(function_declaration name: (identifier) @name) @function
"#;

const RUST_IMPORTS: &str = r#"
(use_declaration) @use
(mod_item name: (identifier) @mod) @mod_item
(scoped_identifier) @scoped
"#;

const JS_IMPORTS: &str = r#"
(import_statement source: (string) @imp)
(export_statement source: (string) @imp)
(call_expression
  function: [(identifier) (import)] @fn
  arguments: (arguments (string) @imp))
"#;

const TS_IMPORTS: &str = r#"
(import_statement source: (string) @imp)
(export_statement source: (string) @imp)
(call_expression
  function: [(identifier) (import)] @fn
  arguments: (arguments (string) @imp))
"#;

const PY_IMPORTS: &str = r#"
(import_statement name: [(dotted_name) @imp (aliased_import name: (dotted_name) @imp)])
(import_from_statement) @from_imp
"#;

const GO_IMPORTS: &str = r#"
(import_spec path: (interpreted_string_literal) @imp)
"#;

const JAVA_IMPORTS: &str = r#"
(import_declaration) @imp
"#;

const CSHARP_IMPORTS: &str = r#"
(using_directive) @imp
"#;

const KOTLIN_IMPORTS: &str = r#"
(import) @imp
"#;

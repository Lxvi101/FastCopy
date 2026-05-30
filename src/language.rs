//! Map file extensions and basenames to language identifiers for fenced code blocks.

use std::path::Path;

/// Return the best-guess language identifier for `filepath`.
pub fn get_language_id(filepath: &Path) -> &'static str {
    let basename = filepath.file_name().and_then(|n| n.to_str()).unwrap_or("");

    // Try exact basename match first (Makefile, Dockerfile, etc.)
    if let Some(lang) = basename_to_lang(basename) {
        return lang;
    }

    let ext = filepath.extension().and_then(|e| e.to_str()).unwrap_or("");

    if ext.is_empty() {
        return "plaintext";
    }

    // Extensions are matched case-insensitively
    let lower = ext.to_ascii_lowercase();
    ext_to_lang(&lower).unwrap_or_else(|| {
        // Unknown extension → return it as-is (leak a small string for the
        // static lifetime — these are bounded by the set of extensions in the
        // project so the leak is negligible).
        Box::leak(lower.into_boxed_str())
    })
}

fn basename_to_lang(name: &str) -> Option<&'static str> {
    Some(match name {
        "Makefile" | "makefile" | "GNUmakefile" => "makefile",
        "CMakeLists.txt" => "cmake",
        "Dockerfile" | "Containerfile" => "dockerfile",
        "Vagrantfile" | "Gemfile" | "Rakefile" => "ruby",
        "Justfile" | "justfile" => "makefile",
        ".gitignore" => "gitignore",
        ".gitattributes" => "gitattributes",
        ".editorconfig" => "editorconfig",
        ".prettierrc" | ".eslintrc" | ".babelrc" => "json",
        _ => return None,
    })
}

fn ext_to_lang(ext: &str) -> Option<&'static str> {
    Some(match ext {
        // Web
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "ts" => "typescript",
        "tsx" => "tsx",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "sass" => "sass",
        "less" => "less",
        "vue" => "vue",
        "svelte" => "svelte",
        "astro" => "astro",
        // Data / config
        "json" => "json",
        "jsonc" => "jsonc",
        "json5" => "json5",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" => "xml",
        "csv" => "csv",
        "ini" | "cfg" => "ini",
        "env" => "dotenv",
        "properties" => "properties",
        // Shell
        "sh" | "bash" => "bash",
        "zsh" => "zsh",
        "fish" => "fish",
        "ps1" => "powershell",
        "bat" | "cmd" => "bat",
        // Systems
        "c" | "h" => "c",
        "cpp" | "cxx" | "cc" | "hpp" | "hxx" => "cpp",
        "cs" => "csharp",
        "go" => "go",
        "rs" => "rust",
        "zig" => "zig",
        "swift" => "swift",
        "m" => "objective-c",
        "mm" => "objective-cpp",
        // JVM
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "scala" => "scala",
        "groovy" | "gradle" => "groovy",
        "clj" | "cljs" => "clojure",
        // Scripting
        "py" | "pyi" | "pyx" => "python",
        "rb" => "ruby",
        "php" => "php",
        "pl" | "pm" => "perl",
        "lua" => "lua",
        "r" => "r",
        "jl" => "julia",
        "ex" | "exs" => "elixir",
        "erl" | "hrl" => "erlang",
        "hs" => "haskell",
        "ml" | "mli" => "ocaml",
        "fs" | "fsx" => "fsharp",
        "nim" => "nim",
        "v" => "v",
        "d" => "d",
        "dart" => "dart",
        // Markup / docs
        "md" => "markdown",
        "mdx" => "mdx",
        "rst" => "restructuredtext",
        "tex" => "latex",
        "adoc" => "asciidoc",
        "org" => "org",
        "txt" => "text",
        // DevOps / infra
        "tf" | "hcl" => "hcl",
        "dockerfile" | "containerfile" => "dockerfile",
        "nginx" => "nginx",
        // Database
        "sql" => "sql",
        "prisma" => "prisma",
        "graphql" | "gql" => "graphql",
        // Build / project
        "cmake" => "cmake",
        "meson" => "meson",
        // Misc
        "diff" | "patch" => "diff",
        "proto" => "protobuf",
        "thrift" => "thrift",
        "wasm" => "wasm",
        "wat" => "wat",
        "asm" | "s" => "asm",
        "nix" => "nix",
        "rkt" => "racket",
        "scm" => "scheme",
        "lisp" | "el" => "lisp",
        _ => return None,
    })
}

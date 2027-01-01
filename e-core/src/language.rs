//! Minimal language detection by file extension.
//!
//! This is the seed for Milepæl 3 (tree-sitter highlighting) and Milepæl 4
//! (LSP). For now it just classifies buffers so we can show the language in
//! the status bar and pick a grammar later.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[derive(Default)]
pub enum Language {
    #[default]
    PlainText,
    Rust,
    Toml,
    Json,
    Markdown,
    JavaScript,
    TypeScript,
    /// TypeScript with JSX (`.tsx`): its own grammar.
    Tsx,
    Python,
    Html,
    Css,
    Shell,
    C,
    Cpp,
    Go,
    Php,
    Blade,
    Vue,
    Svelte,
    Sql,
    Yaml,
    /// `.env` and its variants.
    Env,
    Makefile,
}

impl Language {
    /// Detect a language from a path's extension (and a few special names).
    pub fn from_path(path: &Path) -> Self {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            // Laravel Blade / Livewire templates: `*.blade.php`.
            if lower.ends_with(".blade.php") {
                return Language::Blade;
            }
            // `.env`, `.env.example`, `.env.testing`: what follows is a stage,
            // not a file type. (`.envrc` is a shell script.)
            if lower == ".env" || lower.starts_with(".env.") {
                return Language::Env;
            }
            match name {
                "Cargo.lock" => return Language::Toml,
                "Makefile" | "makefile" | "GNUmakefile" => return Language::Makefile,
                _ => {}
            }
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match ext.as_str() {
            "rs" => Language::Rust,
            "toml" => Language::Toml,
            "json" => Language::Json,
            "md" | "markdown" => Language::Markdown,
            "js" | "mjs" | "cjs" | "jsx" => Language::JavaScript,
            "ts" | "mts" | "cts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "py" | "pyi" => Language::Python,
            "html" | "htm" => Language::Html,
            "css" | "scss" | "sass" | "less" | "pcss" | "postcss" => Language::Css,
            "sh" | "bash" | "zsh" => Language::Shell,
            "c" | "h" => Language::C,
            "cc" | "cpp" | "cxx" | "hpp" => Language::Cpp,
            "go" => Language::Go,
            "php" => Language::Php,
            "vue" => Language::Vue,
            "svelte" => Language::Svelte,
            "sql" => Language::Sql,
            "yml" | "yaml" => Language::Yaml,
            "env" => Language::Env,
            "mk" | "mak" => Language::Makefile,
            _ => Language::PlainText,
        }
    }

    /// The language a Markdown code fence's info string names (```` ```php ````,
    /// ```` ```rust title="x" ````), by its first word: a file extension or
    /// one of the usual aliases. Anything unknown is plain text.
    pub fn from_fence(info: &str) -> Self {
        let word = info
            .split(|c: char| c.is_whitespace() || c == ',' || c == '{')
            .next()
            .unwrap_or("")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        match word.as_str() {
            "" => Language::PlainText,
            "blade" => Language::Blade,
            "rust" => Language::Rust,
            "golang" => Language::Go,
            "javascript" | "node" => Language::JavaScript,
            "typescript" => Language::TypeScript,
            "python" | "python3" => Language::Python,
            "shell" => Language::Shell,
            // What a terminal showed: prompts and output, not a script.
            "console" | "shellsession" => Language::PlainText,
            "c++" => Language::Cpp,
            "markdown" => Language::Markdown,
            "jsonc" | "json5" => Language::Json,
            "xml" | "svg" => Language::Html,
            "make" | "makefile" => Language::Makefile,
            "dotenv" => Language::Env,
            ext => Language::from_path(Path::new(&format!("x.{ext}"))),
        }
    }

    /// The line-comment token for this language, if it has one.
    pub fn line_comment(self) -> Option<&'static str> {
        use Language::*;
        match self {
            Rust | C | Cpp | Go | JavaScript | TypeScript | Tsx | Php | Vue | Svelte => Some("//"),
            Python | Shell | Toml | Yaml | Env | Makefile => Some("#"),
            Sql => Some("--"),
            // Languages without a line comment (block-only or none).
            PlainText | Json | Markdown | Html | Css | Blade => None,
        }
    }

    /// Human-readable name for the status bar.
    pub fn name(self) -> &'static str {
        match self {
            Language::PlainText => "Plain Text",
            Language::Rust => "Rust",
            Language::Toml => "TOML",
            Language::Json => "JSON",
            Language::Markdown => "Markdown",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::Tsx => "TypeScript JSX",
            Language::Python => "Python",
            Language::Html => "HTML",
            Language::Css => "CSS",
            Language::Shell => "Shell",
            Language::C => "C",
            Language::Cpp => "C++",
            Language::Go => "Go",
            Language::Php => "PHP",
            Language::Blade => "Blade",
            Language::Vue => "Vue",
            Language::Svelte => "Svelte",
            Language::Sql => "SQL",
            Language::Yaml => "YAML",
            Language::Env => ".env",
            Language::Makefile => "Makefile",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Language;
    use std::path::Path;

    #[test]
    fn detects_by_extension() {
        assert_eq!(Language::from_path(Path::new("a.rs")), Language::Rust);
        assert_eq!(Language::from_path(Path::new("a.php")), Language::Php);
        assert_eq!(
            Language::from_path(Path::new("view.blade.php")),
            Language::Blade
        );
        assert_eq!(Language::from_path(Path::new("a.vue")), Language::Vue);
        assert_eq!(Language::from_path(Path::new("Cargo.lock")), Language::Toml);
        for make in ["Makefile", "sub/GNUmakefile", "rules.mk"] {
            assert_eq!(Language::from_path(Path::new(make)), Language::Makefile);
        }
        for yaml in ["docker-compose.yml", ".github/workflows/ci.yaml"] {
            assert_eq!(Language::from_path(Path::new(yaml)), Language::Yaml);
        }
        for env in [".env", "app/.env.example", ".env.testing", "prod.env"] {
            assert_eq!(Language::from_path(Path::new(env)), Language::Env, "{env}");
        }
        for other in [".envrc", "environment", "env.php"] {
            assert_ne!(Language::from_path(Path::new(other)), Language::Env);
        }
        assert_eq!(
            Language::from_path(Path::new("weird.xyz")),
            Language::PlainText
        );
    }
}

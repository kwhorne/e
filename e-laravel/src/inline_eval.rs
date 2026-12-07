//! Evaluating a PHP expression where it is written. Put the caret on
//! `Order::whereBelongsTo($user)->withSum('items', 'price')->first()` — or
//! select it — press `⌘⏎`, and the value shows at the end of the line, with
//! the queries it ran: no Tinker session, no `dd()` left behind.
//!
//! The expression runs in the booted app, as the file would see it: in its
//! namespace, with its `use` imports. Writes are rolled back — it runs in a
//! transaction on every connection it reaches — mail, notifications and
//! queued jobs are faked and outgoing HTTP is stopped, so evaluating
//! `$order->ship()` sends nothing. Files written through `Storage` go to a
//! scratch copy the run reads back from and then removes; the real files are
//! read but never changed. (Files written with plain PHP — `file_put_contents`
//! — are beyond its reach, as are MySQL DDL and `TRUNCATE`, which commit as
//! they run, an explicit `DB::commit()`, cache and Redis writes, broadcasts,
//! and HTTP sent with Guzzle, cURL or an SDK rather than Laravel's client.)

use std::ops::Range;
use std::path::{Path, PathBuf};

/// What evaluating an expression gave.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluated {
    /// The value, on one line: `App\Models\Order #14 {id: 14, total: 990}`.
    pub value: String,
    /// The value in full, for the panel: pretty JSON, or the error's trace.
    pub full: String,
    /// `None` when it ran; the exception when it threw.
    pub error: Option<String>,
    /// The queries it ran, with their bindings in place, and their time.
    pub queries: Vec<(String, f64)>,
    /// How long it took.
    pub ms: f64,
    /// What it printed, if anything.
    pub printed: String,
    /// The database's plan for each query, when asked to explain.
    pub explains: Vec<crate::query_advice::Explained>,
}

impl Evaluated {
    /// What the end of the line says.
    pub fn label(&self) -> String {
        let mut out = match &self.error {
            Some(e) => format!("✖ {e}"),
            None => format!("⇒ {}", self.value),
        };
        if out.chars().count() > 160 {
            out = out.chars().take(159).collect::<String>() + "…";
        }
        match self.queries.len() {
            0 => {}
            1 => out.push_str(" · 1 query"),
            n => out.push_str(&format!(" · {n} queries")),
        }
        out.push_str(&format!(" · {}", ms_text(self.ms)));
        out
    }

    /// Everything, for the Tinker panel: the value, then the queries.
    pub fn report(&self, code: &str) -> String {
        let mut out = format!(">>> {}\n", code.trim());
        if !self.printed.is_empty() {
            out.push_str(&self.printed);
            if !self.printed.ends_with('\n') {
                out.push('\n');
            }
        }
        match &self.error {
            Some(e) => out.push_str(&format!("✖ {e}\n{}\n", self.full)),
            None => out.push_str(&format!("{}\n", self.full)),
        }
        if !self.queries.is_empty() {
            out.push_str(&format!("\n{} queries:\n", self.queries.len()));
            for (sql, ms) in &self.queries {
                out.push_str(&format!("  {sql}   ({})\n", ms_text(*ms)));
            }
        }
        out.push_str(&format!(
            "\n{} · database writes rolled back; mail, notifications and queued jobs faked\n",
            ms_text(self.ms)
        ));
        out
    }
}

fn ms_text(ms: f64) -> String {
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else if ms >= 10.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.1} ms")
    }
}

/// The statement around byte `offset` of `text`, a PHP file: from after the
/// `;`, `{` or `}` before it to the `;` that ends it — across lines, past
/// closures in its arguments. `None` outside one.
pub fn statement_at(text: &str, offset: usize) -> Option<Range<usize>> {
    #[derive(Clone, Copy, PartialEq)]
    enum Frame {
        Paren,
        Brace,
    }
    let b = text.as_bytes();
    let mut offset = offset.min(b.len());
    // After a line's `;` (and the spaces after it) is still that line's
    // statement, not the next one.
    let before = text[..offset].trim_end_matches([' ', '\t']);
    if before.ends_with(';') {
        offset = before.len() - 1;
    }
    // Each frame, and where the statement in it began.
    let mut stack: Vec<(Frame, usize)> = vec![(Frame::Brace, 0)];
    let mut i = 0;
    let mut found: Option<(usize, usize)> = None; // (depth, start)
    while i < b.len() {
        if i >= offset && found.is_none() {
            let depth = stack.iter().rposition(|(f, _)| *f == Frame::Brace)?;
            found = Some((depth, stack[depth].1));
        }
        match b[i] {
            q @ (b'\'' | b'"' | b'`') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'#' if b.get(i + 1) != Some(&b'[') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 1;
            }
            b'(' | b'[' => stack.push((Frame::Paren, 0)),
            b')' | b']' => {
                if stack.len() > 1 && stack.last().is_some_and(|(f, _)| *f == Frame::Paren) {
                    stack.pop();
                }
            }
            b'{' => stack.push((Frame::Brace, i + 1)),
            b'}' => {
                if let Some((depth, start)) = found {
                    // The block the statement is in ends: it had no `;`.
                    if stack.len() - 1 == depth {
                        return trimmed(text, start..i);
                    }
                }
                if stack.len() > 1 {
                    stack.pop();
                }
                if let Some(top) = stack.last_mut().filter(|(f, _)| *f == Frame::Brace) {
                    top.1 = i + 1;
                }
            }
            b';' => {
                let top = stack.len() - 1;
                if let Some((depth, start)) = found {
                    if top == depth {
                        return trimmed(text, start..i);
                    }
                }
                if stack[top].0 == Frame::Brace {
                    stack[top].1 = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let (_, start) = found.or_else(|| {
        let depth = stack.iter().rposition(|(f, _)| *f == Frame::Brace)?;
        Some((depth, stack[depth].1))
    })?;
    trimmed(text, start..b.len())
}

/// `range` of `text` without the whitespace and comments around it; `None`
/// when nothing is left.
fn trimmed(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let mut start = range.start;
    let end = range.end;
    loop {
        let rest = &text[start..end];
        let skipped = rest.len() - rest.trim_start().len();
        start += skipped;
        let rest = &text[start..end];
        if rest.starts_with("//") || (rest.starts_with('#') && !rest.starts_with("#[")) {
            start += rest.find('\n').map_or(rest.len(), |n| n + 1);
        } else if rest.starts_with("/*") {
            start += rest.find("*/").map_or(rest.len(), |n| n + 2);
        } else if rest.starts_with("<?php") {
            start += 5;
        } else {
            break;
        }
    }
    let end = start + text[start..end].trim_end().len();
    (start < end).then_some(start..end)
}

/// Why `code` can't be evaluated as it is, or the code to evaluate: a
/// statement's value is its expression's — `return`, `echo` and a trailing
/// `;` are dropped, an assignment is kept and gives what it assigns.
pub fn expression(code: &str) -> Result<String, String> {
    let mut code = code.trim().trim_end_matches(';').trim();
    for keyword in ["return ", "echo ", "yield "] {
        if let Some(rest) = code.strip_prefix(keyword) {
            code = rest.trim();
        }
    }
    let first = code
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        .unwrap_or("");
    const DECLARATIONS: &[&str] = &[
        "namespace",
        "use",
        "class",
        "interface",
        "trait",
        "enum",
        "function",
        "public",
        "protected",
        "private",
        "abstract",
        "final",
        "readonly",
        "if",
        "else",
        "elseif",
        "foreach",
        "for",
        "while",
        "do",
        "switch",
        "match",
        "try",
        "catch",
        "finally",
    ];
    if code.is_empty() {
        return Err("Nothing to evaluate here".to_string());
    }
    // `match (…) {…}` and `function () {…}` are expressions; a bare `if` or
    // a method declaration isn't.
    let callable = code.starts_with("function") && code[8..].trim_start().starts_with('(');
    if DECLARATIONS.contains(&first) && first != "match" && !callable {
        return Err(format!(
            "`{first}` starts a declaration or a block, not a value — select the expression to evaluate"
        ));
    }
    Ok(code.to_string())
}

/// The `namespace` and top-level `use` lines of `file`, the PHP file the
/// code comes from, so its names resolve as they do there.
pub fn context_of(file: &str) -> String {
    let mut out = String::new();
    for line in file.lines() {
        // Imports end where the first declaration starts.
        let declares = [
            "class ",
            "final ",
            "abstract ",
            "readonly ",
            "interface ",
            "trait ",
            "enum ",
            "function ",
        ]
        .iter()
        .any(|k| line.starts_with(k));
        if declares {
            break;
        }
        if line.starts_with("namespace ") || line.starts_with("use ") {
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    // A group `use` over several lines: take it whole.
    if out.lines().any(|l| l.contains('{') && !l.contains('}')) {
        out.clear();
        let mut in_group = false;
        for line in file.lines() {
            let declares = [
                "class ",
                "final ",
                "abstract ",
                "interface ",
                "trait ",
                "enum ",
            ]
            .iter()
            .any(|k| line.starts_with(k));
            if declares {
                break;
            }
            if line.starts_with("namespace ") || line.starts_with("use ") || in_group {
                out.push_str(line.trim_end());
                out.push('\n');
                in_group = (in_group || line.contains('{')) && !line.contains('}');
            }
        }
    }
    out
}

/// The marker the runner's answer line starts with.
const MARK: &str = "__E_EVAL__";

/// The PHP that boots the app at `root` and evaluates `code` in `context`
/// (a file's namespace and imports), answering with one JSON line — with,
/// when `explain`, the database's plan for each query it ran. What it writes
/// through `Storage` goes under `scratch`.
pub fn runner(root: &Path, scratch: &Path, context: &str, code: &str, explain: bool) -> String {
    let quoted = |p: &Path| {
        format!(
            "'{}'",
            p.to_string_lossy()
                .replace('\\', "\\\\")
                .replace('\'', "\\'")
        )
    };
    // The code goes in a nowdoc, so it is never parsed as part of the runner:
    // a typo in it is a ParseError the runner catches.
    let mut tag = String::from("E_EVAL_CODE");
    while code.contains(&tag) || context.contains(&tag) {
        tag.push('_');
    }
    let source = format!("{context}\nreturn ({code});");
    RUNNER
        .replace("{guard}", GUARD_PHP)
        .replace("{autoload}", &quoted(&root.join("vendor/autoload.php")))
        .replace("{bootstrap}", &quoted(&root.join("bootstrap/app.php")))
        .replace("{scratch}", &quoted(scratch))
        .replace("{mark}", MARK)
        .replace("{explain}", if explain { "true" } else { "false" })
        .replace("{source}", &format!("<<<'{tag}'\n{source}\n{tag}"))
}

/// Whether the app's database may be touched: `__e_refuses($app)` and
/// `__e_refuses_connection($name)` say why not, or `null`. Shared with the
/// migration dry run.
pub(crate) const GUARD_PHP: &str = r#"
// Why a database connection must not be touched, from what the app is
// configured with — not what `.env` says: a cached config ignores it. Fails
// closed: a guard that can't tell says no.
function __e_refuses_connection(string $name): ?string {
    try {
        $connection = config('database.connections.' . $name) ?? [];
        // A URL (`DB_URL`) wins over the keys beside it, as Laravel reads it:
        // its driver, host and database, then whatever its query string sets.
        $url = (string) ($connection['url'] ?? '');
        if ($url !== '') {
            $parts = parse_url(preg_replace('#^(sqlite3?):///#', '$1://null/', $url));
            if ($parts === false) {
                return 'its database URL could not be read';
            }
            $scheme = strtolower($parts['scheme'] ?? '');
            if (in_array($scheme, ['sqlite', 'sqlite3'], true)) {
                $connection['driver'] = 'sqlite';
            } else {
                $connection['driver'] = $scheme === '' ? ($connection['driver'] ?? '') : $scheme;
                if (isset($parts['host'])) {
                    $connection['host'] = rawurldecode($parts['host']);
                }
            }
            if (($parts['path'] ?? '/') !== '/') {
                $connection['database'] = rawurldecode(substr($parts['path'], 1));
            }
            $query = [];
            parse_str($parts['query'] ?? '', $query);
            $connection = array_merge($connection, $query);
        }
        $database = (string) ($connection['database'] ?? '');
        $named = preg_match('/(^|[^a-z])(prod|production|live)([^a-z]|$)/i', basename($database));
        if (($connection['driver'] ?? '') === 'sqlite') {
            return $named ? "its database $database looks like production" : null;
        }
        // Every host it may reach: its own, and those of its read and write
        // connections.
        $hosts = [];
        foreach ([$connection, $connection['read'] ?? [], $connection['write'] ?? []] as $part) {
            foreach ((array) (is_array($part) ? ($part['host'] ?? '') : '') as $host) {
                $hosts[] = strtolower(trim((string) $host));
            }
        }
        foreach ($hosts as $host) {
            if (!in_array($host, ['', 'localhost', '127.0.0.1', '::1', '[::1]', '0.0.0.0', 'host.docker.internal'], true)) {
                return "its database is on $host, not this machine";
            }
        }
        return $named ? "its database $database looks like production" : null;
    } catch (\Throwable $e) {
        return 'its environment could not be read (' . $e->getMessage() . ')';
    }
}

function __e_refuses($app): ?string {
    try {
        if ($app->environment('production')) {
            return 'the app runs as production';
        }
        return __e_refuses_connection((string) config('database.default'));
    } catch (\Throwable $e) {
        return 'its environment could not be read (' . $e->getMessage() . ')';
    }
}
"#;

const RUNNER: &str = r#"<?php
require {autoload};
$__eApp = require {bootstrap};

{guard}
// Files: what a disk holds is read as it is, what the expression writes goes
// to a scratch copy beside it (and what it deletes is only marked gone), so
// it reads back its own writes and nothing reaches the real files. The
// scratch copy is in a directory e makes for the run, and removes after it.
if (class_exists(\Illuminate\Filesystem\FilesystemManager::class)) {
    class __EOverlayDisk implements \Illuminate\Contracts\Filesystem\Cloud {
        private $real;
        private $root;
        private $gone = [];
        public function __construct($real, string $root) {
            $this->real = $real;
            $this->root = $root;
        }
        // A path on the disk, as Flysystem takes it: from the disk's root
        // (a leading `/` included), `.` and `..` resolved, and refused when
        // `..` would climb out of the disk — or out of the scratch copy, to
        // write or delete the real files beside it.
        private function n($path): string {
            $parts = [];
            foreach (explode('/', str_replace('\\', '/', (string) $path)) as $part) {
                if ($part === '' || $part === '.') {
                    continue;
                }
                if ($part === '..') {
                    if ($parts === []) {
                        throw new \RuntimeException("Path traversal detected: $path");
                    }
                    array_pop($parts);
                    continue;
                }
                $parts[] = $part;
            }
            return implode('/', $parts);
        }
        private function over($path): string { return $this->root . '/' . $this->n($path); }
        private function mine($path): bool { return is_file($this->over($path)); }
        private function removed($path): bool {
            $p = $this->n($path);
            foreach ($this->gone as $g => $_) {
                if ($p === $g || str_starts_with($p, $g . '/')) {
                    return true;
                }
            }
            return false;
        }
        private function write($path, string $contents): bool {
            $to = $this->over($path);
            @mkdir(dirname($to), 0700, true);
            unset($this->gone[$this->n($path)]);
            return file_put_contents($to, $contents) !== false;
        }
        private function contentsOf($contents): string {
            if (is_resource($contents)) {
                return (string) stream_get_contents($contents);
            }
            if (is_object($contents) && method_exists($contents, 'getRealPath')) {
                return (string) file_get_contents($contents->getRealPath());
            }
            return (string) $contents;
        }
        public function path($path) { return $this->mine($path) ? $this->over($path) : $this->real->path($path); }
        public function exists($path) { return $this->mine($path) || (!$this->removed($path) && $this->real->exists($path)); }
        public function missing($path) { return !$this->exists($path); }
        public function get($path) {
            if ($this->mine($path)) {
                return file_get_contents($this->over($path));
            }
            return $this->removed($path) ? null : $this->real->get($path);
        }
        public function json($path, $flags = 0) {
            $c = $this->get($path);
            return $c === null ? null : json_decode($c, true, 512, $flags);
        }
        public function readStream($path) {
            if ($this->mine($path)) {
                return fopen($this->over($path), 'rb');
            }
            return $this->removed($path) ? null : $this->real->readStream($path);
        }
        public function put($path, $contents, $options = []) {
            if (is_object($contents) && method_exists($contents, 'hashName')) {
                return $this->putFile($path, $contents, $options);
            }
            return $this->write($path, $this->contentsOf($contents));
        }
        public function putFile($path, $file = null, $options = []) {
            if ($file === null || is_array($file)) {
                [$path, $file, $options] = ['', $path, $file ?? []];
            }
            $file = is_string($file) ? new \Illuminate\Http\File($file) : $file;
            return $this->putFileAs($path, $file, $file->hashName(), $options);
        }
        public function putFileAs($path, $file, $name = null, $options = []) {
            if ($name === null || is_array($name)) {
                [$path, $file, $name, $options] = ['', $path, $file, $name ?? []];
            }
            $file = is_string($file) ? new \Illuminate\Http\File($file) : $file;
            $name = $name ?? $file->hashName();
            $target = trim($this->n($path) . '/' . $name, '/');
            return $this->write($target, $this->contentsOf($file)) ? $target : false;
        }
        public function writeStream($path, $resource, array $options = []) { return $this->write($path, $this->contentsOf($resource)); }
        public function getVisibility($path) { return $this->mine($path) ? 'private' : $this->real->getVisibility($path); }
        public function setVisibility($path, $visibility) { return true; }
        public function prepend($path, $data, $separator = PHP_EOL) {
            return $this->write($path, $this->exists($path) ? $data . $separator . $this->get($path) : $data);
        }
        public function append($path, $data, $separator = PHP_EOL) {
            return $this->write($path, $this->exists($path) ? $this->get($path) . $separator . $data : $data);
        }
        public function delete($paths) {
            foreach (is_array($paths) ? $paths : func_get_args() as $path) {
                @unlink($this->over($path));
                $this->gone[$this->n($path)] = true;
            }
            return true;
        }
        public function copy($from, $to) {
            $c = $this->get($from);
            return $c !== null && $this->write($to, $c);
        }
        public function move($from, $to) { return $this->copy($from, $to) && $this->delete($from); }
        public function size($path) { return $this->mine($path) ? filesize($this->over($path)) : $this->real->size($path); }
        public function lastModified($path) { return $this->mine($path) ? filemtime($this->over($path)) : $this->real->lastModified($path); }
        private function scratch($directory, bool $dirs, bool $recursive): array {
            $base = rtrim($this->over($directory ?? ''), '/');
            if (!is_dir($base)) {
                return [];
            }
            $out = [];
            $it = $recursive
                ? new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($base, \FilesystemIterator::SKIP_DOTS), \RecursiveIteratorIterator::SELF_FIRST)
                : new \FilesystemIterator($base, \FilesystemIterator::SKIP_DOTS);
            foreach ($it as $f) {
                if ($f->isDir() === $dirs) {
                    $out[] = substr($f->getPathname(), strlen($this->root) + 1);
                }
            }
            return $out;
        }
        private function listing(array $real, array $mine): array {
            $real = array_filter($real, fn ($p) => !$this->removed($p));
            $all = array_values(array_unique(array_merge($real, $mine)));
            sort($all);
            return $all;
        }
        public function files($directory = null, $recursive = false) {
            return $this->listing($this->removed($directory ?? '') ? [] : $this->real->files($directory, $recursive), $this->scratch($directory, false, $recursive));
        }
        public function allFiles($directory = null) { return $this->files($directory, true); }
        public function directories($directory = null, $recursive = false) {
            return $this->listing($this->removed($directory ?? '') ? [] : $this->real->directories($directory, $recursive), $this->scratch($directory, true, $recursive));
        }
        public function allDirectories($directory = null) { return $this->directories($directory, true); }
        public function makeDirectory($path) { return @mkdir($this->over($path), 0700, true) || is_dir($this->over($path)); }
        public function deleteDirectory($directory) {
            $this->gone[$this->n($directory)] = true;
            return true;
        }
        public function url($path) { return $this->real->url($path); }
        public function __call($method, $args) { return $this->real->$method(...$args); }
    }
    class __EStorage extends \Illuminate\Filesystem\FilesystemManager {
        public static $scratch;
        private $overlays = [];
        public function disk($name = null) {
            $name = $name ?: $this->getDefaultDriver();
            return $this->overlays[$name] ??= new __EOverlayDisk(parent::disk($name), self::$scratch . '/' . md5($name));
        }
        public function drive($name = null) { return $this->disk($name); }
        public function build($config) {
            return new __EOverlayDisk(parent::build($config), self::$scratch . '/' . md5(serialize($config)));
        }
    }
}

function __e_refuse(string $why): void {
    echo "\n{mark}" . json_encode(['value' => '', 'full' => '', 'error' => "Not evaluated: $why", 'printed' => '', 'ms' => 0, 'queries' => []]) . "\n";
    exit(0);
}

// Boot in two steps where the kernel allows it: environment and config
// first, so the guard runs before any service provider can act, then the
// rest.
$__eKernel = $__eApp->make(\Illuminate\Contracts\Console\Kernel::class);
$__eSteps = null;
try {
    $__eSteps = (function () {
        return $this->bootstrappers();
    })->call($__eKernel);
} catch (\Throwable $e) {
}
$__eSplit = is_array($__eSteps)
    ? array_search(\Illuminate\Foundation\Bootstrap\RegisterProviders::class, $__eSteps, true)
    : false;
if ($__eSplit !== false) {
    $__eApp->bootstrapWith(array_slice($__eSteps, 0, $__eSplit));
    if (($__eRefused = __e_refuses($__eApp)) !== null) {
        __e_refuse($__eRefused);
    }
    $__eApp->bootstrapWith(array_slice($__eSteps, $__eSplit));
}
$__eKernel->bootstrap();
error_reporting(E_ALL & ~E_DEPRECATED & ~E_USER_DEPRECATED);
set_error_handler(function ($no, $message, $file, $line) {
    if (!(error_reporting() & $no)) {
        return false;
    }
    throw new \ErrorException($message, 0, $no, $file, $line);
});

// Again once booted: a provider may have changed the config.
if (($__eRefused = __e_refuses($__eApp)) !== null) {
    __e_refuse($__eRefused);
}

function __e_base($v): string {
    $class = is_object($v) ? get_class($v) : (string) $v;
    $at = strrpos($class, '\\');
    return $at === false ? $class : substr($class, $at + 1);
}

function __e_one($v, int $depth = 0): string {
    if ($v === null) {
        return 'null';
    }
    if (is_bool($v) || is_int($v) || is_float($v)) {
        return var_export($v, true);
    }
    if (is_string($v)) {
        return json_encode($v, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
    }
    if (is_array($v)) {
        if ($depth > 0) {
            return '[…' . count($v) . ']';
        }
        $parts = [];
        $list = array_is_list($v);
        foreach (array_slice($v, 0, 6, true) as $k => $item) {
            $parts[] = ($list ? '' : $k . ': ') . __e_one($item, $depth + 1);
        }
        return '[' . implode(', ', $parts) . (count($v) > 6 ? ', …' : '') . ']';
    }
    if ($v instanceof \Illuminate\Database\Eloquent\Model) {
        $key = $v->getKey();
        $head = get_class($v) . ($key !== null ? ' #' . $key : '');
        if ($depth > 0) {
            return $head;
        }
        $parts = [];
        foreach (array_slice($v->attributesToArray(), 0, 6, true) as $k => $item) {
            $parts[] = $k . ': ' . __e_one($item, $depth + 1);
        }
        return $head . ' {' . implode(', ', $parts) . (count($v->getAttributes()) > 6 ? ', …' : '') . '}';
    }
    if ($v instanceof \Illuminate\Support\Collection) {
        $head = __e_base($v) . '(' . $v->count() . ')';
        if ($depth > 0) {
            return $head;
        }
        $items = $v->take(3)->map(fn ($item) => __e_one($item, 1))->all();
        return $head . ' [' . implode(', ', $items) . ($v->count() > 3 ? ', …' : '') . ']';
    }
    if ($v instanceof \Illuminate\Contracts\Pagination\LengthAwarePaginator) {
        return __e_base($v) . '(' . $v->count() . ' of ' . $v->total() . ')';
    }
    if ($v instanceof \Illuminate\Database\Eloquent\Builder || $v instanceof \Illuminate\Database\Query\Builder || $v instanceof \Illuminate\Database\Eloquent\Relations\Relation) {
        return __e_base($v) . ': ' . __e_sql($v);
    }
    if ($v instanceof \Closure) {
        return 'Closure';
    }
    if ($v instanceof \UnitEnum) {
        return get_class($v) . '::' . $v->name;
    }
    if ($v instanceof \DateTimeInterface) {
        return get_class($v) . ' ' . $v->format('Y-m-d H:i:s');
    }
    if ($v instanceof \Stringable) {
        return get_class($v) . ' ' . json_encode((string) $v, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
    }
    return get_class($v);
}

function __e_sql($builder): string {
    $base = $builder;
    if ($base instanceof \Illuminate\Database\Eloquent\Relations\Relation) {
        $base = $base->getQuery();
    }
    if ($base instanceof \Illuminate\Database\Eloquent\Builder) {
        $base = $base->toBase();
    }
    if (method_exists($base, 'toRawSql')) {
        return $base->toRawSql();
    }
    return __e_bind($base->toSql(), $base->getBindings());
}

// `$sql` with its `?` replaced by `$bindings`, for a Laravel before
// `toRawSql()`.
function __e_bind(string $sql, array $bindings): string {
    foreach ($bindings as $binding) {
        if ($binding instanceof \DateTimeInterface) {
            $binding = $binding->format('Y-m-d H:i:s');
        }
        $value = is_int($binding) || is_float($binding) ? (string) $binding
            : ($binding === null ? 'null' : (is_bool($binding) ? (string) (int) $binding
            : "'" . str_replace("'", "''", (string) $binding) . "'"));
        $sql = preg_replace('/\\?/', str_replace(['\\', '$'], ['\\\\', '\\$'], $value), $sql, 1);
    }
    return $sql;
}

// The plan of each select `$value` (a query builder) and `$queries` (what
// ran) amount to, on the connection each is for, with the indexes the tables
// they read already have.
function __e_explain($value, array $queries): array {
    $todo = [];
    $base = $value;
    if ($base instanceof \Illuminate\Database\Eloquent\Relations\Relation) {
        $base = $base->getQuery();
    }
    if ($base instanceof \Illuminate\Database\Eloquent\Builder) {
        $base = $base->toBase();
    }
    if ($base instanceof \Illuminate\Database\Query\Builder) {
        $todo[] = [__e_sql($base), $base->getConnection()->getName()];
    }
    foreach ($queries as $q) {
        if (preg_match('/^\s*select\b/i', $q[0])) {
            $todo[] = [$q[0], $q[2] ?? null];
        }
    }
    $out = [];
    $seen = [];
    foreach ($todo as [$sql, $name]) {
        if (isset($seen[$sql]) || count($out) >= 5) {
            continue;
        }
        $seen[$sql] = true;
        $db = \Illuminate\Support\Facades\DB::connection($name);
        $engine = match ($db->getDriverName()) {
            'sqlite' => 'sqlite',
            'pgsql' => 'postgres',
            'mysql', 'mariadb' => 'mysql',
            default => $db->getDriverName(),
        };
        $entry = ['sql' => $sql, 'engine' => $engine, 'columns' => [], 'rows' => [], 'indexes' => [], 'error' => null];
        try {
            foreach ($db->select(($engine === 'sqlite' ? 'EXPLAIN QUERY PLAN ' : 'EXPLAIN ') . $sql) as $row) {
                $row = (array) $row;
                if (!$entry['columns']) {
                    $entry['columns'] = array_map('strval', array_keys($row));
                }
                $entry['rows'][] = array_map(fn ($v) => $v === null ? null : (string) $v, array_values($row));
            }
        } catch (\Throwable $e) {
            $entry['error'] = $e->getMessage();
        }
        if (preg_match_all('/\b(?:from|join)\s+[`"\[]?([A-Za-z0-9_]+)/i', $sql, $m)) {
            $schema = \Illuminate\Support\Facades\Schema::connection($name);
            foreach (array_unique($m[1]) as $table) {
                try {
                    if (method_exists($schema, 'getIndexes')) {
                        foreach ($schema->getIndexes($table) as $index) {
                            $entry['indexes'][] = [$table, $index['columns']];
                        }
                    }
                } catch (\Throwable $e) {
                }
            }
        }
        $out[] = $entry;
    }
    return $out;
}

function __e_full($v): string {
    if ($v instanceof \Illuminate\Database\Eloquent\Builder || $v instanceof \Illuminate\Database\Query\Builder || $v instanceof \Illuminate\Database\Eloquent\Relations\Relation) {
        return __e_one($v);
    }
    if ($v instanceof \Illuminate\Contracts\Support\Arrayable) {
        $v = $v->toArray();
    } elseif ($v instanceof \JsonSerializable) {
        $v = $v->jsonSerialize();
    } elseif (is_object($v) && !($v instanceof \Closure)) {
        $v = [get_class($v) => get_object_vars($v)];
    }
    $json = json_encode($v, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PARTIAL_OUTPUT_ON_ERROR);
    return $json === false ? __e_one($v) : (strlen($json) > 20000 ? substr($json, 0, 20000) . "\n…" : $json);
}

$__eQueries = [];
// Every connection the expression reaches — the default, a model's own
// `$connection`, `DB::connection('billing')` — runs in a transaction that is
// rolled back, and one that looks like production, or can't be held in a
// transaction, can't be queried at all.
$__eConnections = [];
$__eHold = function ($connection) use (&$__eConnections) {
    $name = (string) $connection->getName();
    if (isset($__eConnections[$name])) {
        return;
    }
    $__eConnections[$name] = $connection;
    $why = __e_refuses_connection($name);
    if ($why === null) {
        try {
            $connection->beginTransaction();
            return;
        } catch (\Throwable $e) {
            $why = 'it could not be held in a transaction (' . $e->getMessage() . ')';
        }
    }
    $blocked = function () use ($name, $why) {
        throw new \RuntimeException("Not run on connection $name: $why");
    };
    $connection->setPdo($blocked);
    $connection->setReadPdo($blocked);
};
try {
    \Illuminate\Support\Facades\Mail::fake();
    \Illuminate\Support\Facades\Notification::fake();
    \Illuminate\Support\Facades\Queue::fake();
} catch (\Throwable $e) {
}
try {
    if (class_exists('__EStorage')) {
        // Made private by e, which removes it after the run however it ended.
        __EStorage::$scratch = {scratch};
        $__eApp->instance('filesystem', new __EStorage($__eApp));
        $__eApp->forgetInstance('filesystem.disk');
        $__eApp->forgetInstance('filesystem.cloud');
        \Illuminate\Support\Facades\Storage::clearResolvedInstance('filesystem');
    }
} catch (\Throwable $e) {
}
try {
    // Outgoing HTTP fails instead of reaching Stripe or a webhook.
    if (method_exists(\Illuminate\Http\Client\Factory::class, 'preventStrayRequests')) {
        \Illuminate\Support\Facades\Http::preventStrayRequests();
    } else {
        \Illuminate\Support\Facades\Http::fake();
    }
} catch (\Throwable $e) {
}
try {
    // Before anything resolves a connection: each one is held as it opens.
    if (class_exists(\Illuminate\Database\Events\ConnectionEstablished::class)) {
        \Illuminate\Support\Facades\Event::listen(
            \Illuminate\Database\Events\ConnectionEstablished::class,
            function ($event) use ($__eHold) {
                $__eHold($event->connection);
            }
        );
    }
    // And those booting the app already opened.
    foreach (\Illuminate\Support\Facades\DB::getConnections() as $connection) {
        $__eHold($connection);
    }
} catch (\Throwable $e) {
}
try {
    \Illuminate\Support\Facades\DB::listen(function ($q) use (&$__eQueries) {
        $sql = $q->sql;
        try {
            $sql = method_exists($q, 'toRawSql') ? $q->toRawSql() : __e_bind($q->sql, $q->bindings);
        } catch (\Throwable $e) {
        }
        $__eQueries[] = [$sql, (float) $q->time, $q->connectionName];
    });
    $__eHold(\Illuminate\Support\Facades\DB::connection());
} catch (\Throwable $e) {
    // No database: the expression may not need one.
}

$__eStart = hrtime(true);
ob_start();
try {
    $__eValue = eval({source}
    );
    $__eOut = ['value' => __e_one($__eValue), 'full' => __e_full($__eValue), 'error' => null];
} catch (\Throwable $__eError) {
    // Where it was thrown, when that's the project's own code.
    $__eFile = $__eError->getFile();
    $__eFrom = $__eFile === __FILE__ || str_contains($__eFile, "eval()'d code") || str_contains($__eFile, '/vendor/')
        ? '' : ' (' . $__eFile . ':' . $__eError->getLine() . ')';
    $__eOut = [
        'value' => '',
        'full' => $__eError->getTraceAsString(),
        'error' => __e_base($__eError) . ': ' . $__eError->getMessage() . $__eFrom,
    ];
}
$__eOut['printed'] = (string) ob_get_clean();
$__eOut['ms'] = (hrtime(true) - $__eStart) / 1e6;
$__eOut['queries'] = $__eQueries;
if ({explain}) {
    // Still in the transaction: the plans are of what it saw.
    try {
        $__eOut['explains'] = __e_explain($__eValue ?? null, $__eQueries);
    } catch (\Throwable $e) {
        $__eOut['explains'] = [];
    }
}
foreach ($__eConnections as $connection) {
    try {
        while ($connection->transactionLevel() > 0) {
            $connection->rollBack();
        }
    } catch (\Throwable $e) {
    }
}
echo "\n{mark}" . json_encode($__eOut, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PARTIAL_OUTPUT_ON_ERROR) . "\n";
"#;

/// The runner's answer in `stdout`, or why there is none — the app didn't
/// boot, PHP died — from what it printed.
pub fn read_answer(stdout: &str, stderr: &str) -> Result<Evaluated, String> {
    let Some(line) = stdout.lines().rev().find_map(|l| l.strip_prefix(MARK)) else {
        let said = format!("{stderr}\n{stdout}");
        let first = said
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("PHP gave no answer");
        return Err(first.chars().take(300).collect());
    };
    let v: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Ok(Evaluated {
        value: s("value"),
        full: s("full"),
        error: v.get("error").and_then(|e| e.as_str()).map(str::to_string),
        queries: v
            .get("queries")
            .and_then(|q| q.as_array())
            .map(|qs| {
                qs.iter()
                    .filter_map(|q| Some((q.get(0)?.as_str()?.to_string(), q.get(1)?.as_f64()?)))
                    .collect()
            })
            .unwrap_or_default(),
        ms: v.get("ms").and_then(|m| m.as_f64()).unwrap_or(0.0),
        printed: s("printed"),
        explains: v
            .get("explains")
            .and_then(|e| e.as_array())
            .map(|es| es.iter().map(explained).collect())
            .unwrap_or_default(),
    })
}

/// One plan from the runner's answer.
fn explained(v: &serde_json::Value) -> crate::query_advice::Explained {
    let strings = |v: Option<&serde_json::Value>| -> Vec<String> {
        v.and_then(|c| c.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    crate::query_advice::Explained {
        sql: v["sql"].as_str().unwrap_or("").to_string(),
        engine: v["engine"].as_str().unwrap_or("").to_string(),
        columns: strings(v.get("columns")),
        rows: v["rows"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|r| {
                        r.as_array()
                            .map(|cells| {
                                cells
                                    .iter()
                                    .map(|c| c.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default(),
        indexes: v["indexes"]
            .as_array()
            .map(|ix| {
                ix.iter()
                    .filter_map(|i| Some((i.get(0)?.as_str()?.to_string(), strings(i.get(1)))))
                    .collect()
            })
            .unwrap_or_default(),
        error: v["error"].as_str().map(str::to_string),
    }
}

/// Evaluate `code` in the app at `root`, as `file` (the text of the file it
/// comes from) would see it. Blocking: off the UI thread.
pub fn run(root: &Path, file: &str, code: &str) -> Result<Evaluated, String> {
    run_as(root, file, code, false)
}

/// [`run`], and the database's plan for each select it ran — or, for a
/// query builder that hasn't run, the one it would.
pub fn explain(root: &Path, file: &str, code: &str) -> Result<Evaluated, String> {
    run_as(root, file, code, true)
}

/// A directory of a run's own, for its script and the scratch copy of what it
/// writes through `Storage`: made afresh (`mkdir` fails on a name that is
/// already there, a link included) and readable only by you, and removed
/// when dropped — however the run ended, PHP killed at the timeout too.
struct RunDir(PathBuf);

impl RunDir {
    fn new() -> std::io::Result<Self> {
        let base = std::env::temp_dir();
        for _ in 0..16 {
            let dir = base.join(format!("e-eval-{}", unguessable()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other(
            "couldn't make a directory of its own to run in",
        ))
    }

    /// Write a new file in it, readable only by you.
    fn create(&self, name: &str, contents: &str) -> std::io::Result<PathBuf> {
        use std::io::Write;
        let path = self.0.join(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&path)?.write_all(contents.as_bytes())?;
        Ok(path)
    }
}

impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A name nobody can guess ahead: 64 random bits, or — without
/// `/dev/urandom` — the process, the time and a count (`mkdir` still refuses
/// one that was taken).
fn unguessable() -> String {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok()
    {
        return buf.iter().map(|b| format!("{b:02x}")).collect();
    }
    static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

fn run_as(root: &Path, file: &str, code: &str, explain: bool) -> Result<Evaluated, String> {
    let dir = RunDir::new().map_err(|e| e.to_string())?;
    let scratch = dir.0.join("files");
    let script = dir
        .create(
            "eval.php",
            &runner(root, &scratch, &context_of(file), code, explain),
        )
        .map_err(|e| e.to_string())?;
    let out = crate::phptools::php(
        root,
        &[&script.to_string_lossy()],
        std::time::Duration::from_secs(30),
    );
    drop(dir);
    let out = out?;
    read_answer(
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at<'a>(text: &'a str, marker: &str) -> &'a str {
        let off = text.find(marker).unwrap();
        &text[statement_at(text, off).unwrap()]
    }

    const CONTROLLER: &str = r#"<?php

namespace App\Http\Controllers;

use App\Models\Order;
use Illuminate\Support\Facades\{DB, Cache};

class OrderController extends Controller
{
    public function index(User $user)
    {
        $orders = Order::query()
            ->whereBelongsTo($user)
            ->withSum('items', 'price') // the total; ; in a comment
            ->each(function ($o) { $o->touch(); });
        if ($orders) {
            return view('orders.index', ['n' => "a;b{c}"]);
        }
        $x = 1
    }
}
"#;

    #[test]
    fn the_statement_spans_its_lines_and_skips_what_is_inside_it() {
        assert_eq!(
            at(CONTROLLER, "whereBelongsTo"),
            "$orders = Order::query()\n            ->whereBelongsTo($user)\n            ->withSum('items', 'price') // the total; ; in a comment\n            ->each(function ($o) { $o->touch(); })"
        );
        assert_eq!(
            at(CONTROLLER, "return view"),
            "return view('orders.index', ['n' => \"a;b{c}\"])"
        );
        // Inside the closure: the statement there.
        assert_eq!(at(CONTROLLER, "touch"), "$o->touch()");
        // No `;` before the block ends.
        assert_eq!(at(CONTROLLER, "$x = 1"), "$x = 1");
        // The caret after a line's `;`: that line's statement.
        let end = CONTROLLER.find("});").unwrap() + 3;
        assert_eq!(
            &CONTROLLER[statement_at(CONTROLLER, end).unwrap()],
            at(CONTROLLER, "whereBelongsTo")
        );
    }

    #[test]
    fn a_statement_is_evaluated_for_its_value() {
        assert_eq!(expression("return view('x');").unwrap(), "view('x')");
        assert_eq!(
            expression("$a = Order::first();").unwrap(),
            "$a = Order::first()"
        );
        assert_eq!(expression("fn () => 1").unwrap(), "fn () => 1");
        assert_eq!(
            expression("match ($a) { 1 => 2 }").unwrap(),
            "match ($a) { 1 => 2 }"
        );
        assert!(expression("if ($orders) {").is_err());
        assert!(expression("public function index()").is_err());
        assert!(expression("  ").is_err());
    }

    #[test]
    fn the_file_s_namespace_and_imports_come_along() {
        assert_eq!(
            context_of(CONTROLLER),
            "namespace App\\Http\\Controllers;\nuse App\\Models\\Order;\nuse Illuminate\\Support\\Facades\\{DB, Cache};\n"
        );
        let grouped = "<?php\nnamespace A;\nuse B\\{\n    C,\n    D,\n};\nuse E;\n\nclass F\n{\n    use G;\n}\n";
        assert_eq!(
            context_of(grouped),
            "namespace A;\nuse B\\{\n    C,\n    D,\n};\nuse E;\n"
        );
    }

    #[test]
    fn the_answer_reads_as_a_label_and_a_report() {
        let out = "noise\n__E_EVAL__{\"value\":\"App\\\\Models\\\\Order #14 {id: 14}\",\"full\":\"{}\",\"error\":null,\"printed\":\"\",\"ms\":3.25,\"queries\":[[\"select * from orders limit 1\",0.8],[\"select 1\",0.1]]}\n";
        let e = read_answer(out, "").unwrap();
        assert_eq!(
            e.label(),
            "⇒ App\\Models\\Order #14 {id: 14} · 2 queries · 3.2 ms"
        );
        assert!(e
            .report("Order::first()")
            .contains("  select * from orders limit 1   (0.8 ms)\n"));
        assert_eq!(
            read_answer(
                "",
                "PHP Fatal error:  Uncaught Error: Class \"X\" not found\n"
            ),
            Err("PHP Fatal error:  Uncaught Error: Class \"X\" not found".to_string())
        );
    }

    /// The runner, end to end, against a stand-in app: PHP must be there.
    #[test]
    fn an_expression_runs_in_its_file_s_namespace() {
        if std::process::Command::new("php")
            .arg("-v")
            .output()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("e-eval-app-{}", std::process::id()));
        std::fs::create_dir_all(root.join("vendor")).unwrap();
        std::fs::create_dir_all(root.join("bootstrap")).unwrap();
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(
            root.join("vendor/autoload.php"),
            "<?php\nnamespace App\\Support { class Money { public static function cents(int $kr): int { return $kr * 100; } } }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("bootstrap/app.php"),
            "<?php\nfunction config($key) { return $key === 'database.default' ? 'sqlite' : ['driver' => 'sqlite', 'url' => getenv('E_STUB_URL') ?: null, 'database' => getenv('E_STUB_DB') ?: '/tmp/app.sqlite']; }\nreturn new class { public function make($c) { return new class { public function bootstrap() {} }; } public function environment($env) { return getenv('E_STUB_ENV') === $env; } };\n",
        )
        .unwrap();
        let file = "<?php\n\nnamespace App\\Http;\n\nuse App\\Support\\Money;\n\nclass X {}\n";
        let e = run(&root, file, "Money::cents(12)").unwrap();
        assert_eq!(e.error, None, "{e:?}");
        assert_eq!(e.value, "1200");
        let e = run(&root, file, "[1, 'a' => null]").unwrap();
        assert_eq!(e.value, "[0: 1, a: null]");
        // A typo and an undefined variable come back as errors, not a crash.
        let e = run(&root, file, "Money::cents(").unwrap();
        assert!(
            e.error.as_deref().unwrap().starts_with("ParseError: "),
            "{e:?}"
        );
        let e = run(&root, file, "$user->id").unwrap();
        assert_eq!(
            e.error.as_deref(),
            Some("ErrorException: Undefined variable $user"),
            "{e:?}"
        );
        // Never against what looks like production.
        std::env::set_var("E_STUB_DB", "/srv/shop_production.sqlite");
        let e = run(&root, file, "Money::cents(1)").unwrap();
        std::env::remove_var("E_STUB_DB");
        assert_eq!(
            e.error.as_deref(),
            Some("Not evaluated: its database /srv/shop_production.sqlite looks like production")
        );
        // Nor on another machine named by a URL (`DB_URL`), which wins over
        // the host beside it — in its query string too.
        for (url, host) in [
            (
                "mysql://forge:secret@db.example.com:3306/shop",
                "db.example.com",
            ),
            (
                "pgsql://127.0.0.1/shop?host=db.example.com",
                "db.example.com",
            ),
        ] {
            std::env::set_var("E_STUB_URL", url);
            let e = run(&root, file, "Money::cents(1)").unwrap();
            std::env::remove_var("E_STUB_URL");
            assert_eq!(
                e.error,
                Some(format!(
                    "Not evaluated: its database is on {host}, not this machine"
                )),
                "{url}"
            );
        }
        std::env::set_var("E_STUB_URL", "mysql://root@127.0.0.1/shop");
        let e = run(&root, file, "Money::cents(1)").unwrap();
        std::env::remove_var("E_STUB_URL");
        assert_eq!(e.error, None, "{e:?}");
        std::fs::remove_dir_all(&root).ok();
    }

    /// The scratch copy `Storage` writes to, against a stand-in filesystem:
    /// `..` can't climb out of it, and it is gone after the run.
    #[test]
    fn storage_writes_stay_in_a_scratch_copy_that_goes_with_the_run() {
        if std::process::Command::new("php")
            .arg("-v")
            .output()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("e-eval-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("vendor")).unwrap();
        std::fs::create_dir_all(root.join("bootstrap")).unwrap();
        std::fs::write(
            root.join("vendor/autoload.php"),
            "<?php
namespace Illuminate\\Contracts\\Filesystem { interface Cloud {} }
namespace Illuminate\\Filesystem {
    class FilesystemManager {
        public function __construct($app) {}
        public function getDefaultDriver() { return 'local'; }
        public function disk($name = null) { return new Disk(); }
        public function build($config) { return new Disk(); }
    }
    class Disk {
        public function exists($path) { return false; }
        public function get($path) { return null; }
    }
}
",
        )
        .unwrap();
        std::fs::write(
            root.join("bootstrap/app.php"),
            "<?php\nfunction config($key) { return $key === 'database.default' ? 'sqlite' : ['driver' => 'sqlite', 'database' => '/tmp/app.sqlite']; }\nreturn new class { public function make($c) { return new class { public function bootstrap() {} }; } public function environment($env) { return false; } };\n",
        )
        .unwrap();
        let victim = root.join("real.txt");
        std::fs::write(&victim, "real").unwrap();
        let file = "<?php\n\nnamespace App;\n";
        let eval = |code: &str| {
            let e = run(&root, file, code).unwrap();
            assert_eq!(e.error, None, "{code}: {e:?}");
            serde_json::from_str::<String>(&e.value).unwrap_or(e.value)
        };

        // `..` that climbs out is refused, as Flysystem refuses it: neither
        // a write nor a delete reaches a real file.
        let up = "../".repeat(40);
        let victim_from_root = victim.to_string_lossy().trim_start_matches('/').to_string();
        for call in [
            format!("$d->delete('{up}{victim_from_root}')"),
            format!("$d->put('{up}{victim_from_root}', 'gone')"),
            "$d->put('../x.txt', 'out')".to_string(),
        ] {
            let said = eval(&format!(
                "(function () {{ $d = (new \\__EStorage(null))->disk(); $d->put('x.txt', 'x'); \
                 try {{ {call}; return 'done'; }} catch (\\Throwable $e) {{ return $e->getMessage(); }} }})()"
            ));
            assert!(
                said.starts_with("Path traversal detected"),
                "{call}: {said}"
            );
        }
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "real");

        // Within the disk, `.`, `..` and a leading `/` resolve as on a disk.
        let said = eval(
            "(function () { $d = (new \\__EStorage(null))->disk(); $d->put('/a/./b/../c.txt', 'made'); \
             return $d->get('a/c.txt') . '|' . \\__EStorage::$scratch; })()",
        );
        let (made, scratch) = said.split_once('|').unwrap();
        assert_eq!(made, "made");
        // The run's directory went with it.
        let scratch = Path::new(scratch);
        assert!(scratch.ends_with("files"), "{said}");
        assert!(!scratch.parent().unwrap().exists(), "{said}");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Against a real Laravel app — `--ignored`, with `E_LARAVEL_VENDOR`
    /// pointing at a Laravel project's `vendor` folder.
    #[test]
    #[ignore]
    fn storage_reads_the_real_files_and_never_writes_them() {
        let Ok(vendor) = std::env::var("E_LARAVEL_VENDOR") else {
            return;
        };
        let root = std::env::temp_dir().join(format!("e-eval-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in [
            "bootstrap/cache",
            "storage/app/private/reports",
            "storage/app/public",
            "storage/framework/cache",
            "storage/framework/views",
            "storage/framework/sessions",
            "storage/logs",
            "database",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::os::unix::fs::symlink(&vendor, root.join("vendor")).unwrap();
        std::fs::write(
            root.join("bootstrap/app.php"),
            "<?php\nreturn Illuminate\\Foundation\\Application::configure(basePath: dirname(__DIR__))\n    ->withMiddleware(function ($m) {})->withExceptions(function ($e) {})->create();\n",
        )
        .unwrap();
        // No package discovery: only the framework's own providers.
        std::fs::write(
            root.join("bootstrap/cache/packages.php"),
            "<?php return [];\n",
        )
        .unwrap();
        std::fs::write(root.join("database/database.sqlite"), "").unwrap();
        std::fs::write(
            root.join(".env"),
            format!(
                "APP_ENV=local\nAPP_KEY=base64:{}\nDB_CONNECTION=sqlite\nDB_DATABASE={}\n",
                "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=",
                root.join("database/database.sqlite").display()
            ),
        )
        .unwrap();
        let real = root.join("storage/app/private/reports/real.txt");
        std::fs::write(&real, "real").unwrap();
        let file = "<?php\n\nnamespace App;\n\nuse Illuminate\\Support\\Facades\\Storage;\n";
        let eval = |code: &str| {
            let e = run(&root, file, code).unwrap();
            assert_eq!(e.error, None, "{code}: {e:?}");
            e.value
        };

        // The real files are read.
        assert!(eval("Storage::get('reports/real.txt')").contains("real"));
        // What it writes, it reads back, and the disk never sees it.
        assert!(eval(
            "(function () { Storage::put('reports/new.txt', 'made'); \
             return Storage::get('reports/new.txt') . '|' . implode(',', Storage::files('reports')); })()"
        )
        .contains("made|reports/new.txt,reports/real.txt"));
        assert!(!root.join("storage/app/private/reports/new.txt").exists());
        // Changing or deleting a real file leaves it as it was.
        let v = eval(
            "(function () { Storage::append('reports/real.txt', 'more'); $a = Storage::get('reports/real.txt'); \
             Storage::delete('reports/real.txt'); return $a . '|' . var_export(Storage::exists('reports/real.txt'), true); })()",
        );
        assert!(v.contains("real") && v.contains("more|false"), "{v}");
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "real");
        // Every disk, not just the default; and the scratch copy is gone.
        let scratch = eval(
            "(function () { Storage::disk('public')->put('avatar.png', 'x'); return \\__EStorage::$scratch; })()",
        );
        assert!(!root.join("storage/app/public/avatar.png").exists());
        let scratch: String = serde_json::from_str(&scratch).unwrap();
        assert!(
            !Path::new(&scratch).exists(),
            "a scratch copy was left behind"
        );
        // `..` out of the disk is refused, as Flysystem refuses it.
        let v = eval(
            "(function () { try { Storage::delete('../../../reports/real.txt'); return 'deleted'; } \
             catch (\\Throwable $e) { return $e->getMessage(); } })()",
        );
        assert!(v.contains("Path traversal detected"), "{v}");
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "real");
        std::fs::remove_dir_all(&root).ok();
    }
}

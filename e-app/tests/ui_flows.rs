//! End-to-end flows through the real app: each test starts `e` on a small
//! project of its own, drives it over its agent socket — keys, commands, the
//! `⌘.` menu — and reads what's on screen back from `ui_state`, the way a
//! person would use it and check it.
//!
//! They open windows and press keys (macOS only, as the socket's `key` method
//! is), so they don't run with the unit tests:
//!
//! ```sh
//! cargo test -p e-app --test ui_flows -- --ignored --test-threads=1
//! ```

#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// How long a flow waits for the screen to show what it expects.
const PATIENCE: Duration = Duration::from_secs(15);

/// A running `e` on a project of its own, and the home it lives in.
struct App {
    child: Child,
    home: PathBuf,
    project: PathBuf,
}

impl App {
    /// Start `e` on a fresh copy of the fixture project, with `config` as its
    /// settings, and wait until its socket answers.
    fn launch(config: Value) -> App {
        Self::launch_env(config, &[])
    }

    /// [`App::launch`], with `env` set for `e`.
    fn launch_env(config: Value, env: &[(&str, &str)]) -> App {
        Self::launch_text(&config.to_string(), env)
    }

    /// [`App::launch_env`], with `config` as the settings file has it.
    fn launch_text(config: &str, env: &[(&str, &str)]) -> App {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        // Short: the socket's path has to fit a Unix socket address.
        let home = PathBuf::from(format!(
            "/tmp/e-ui-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".config/e")).unwrap();
        std::fs::write(home.join(".config/e/config.json"), config).unwrap();
        let project = home.join("shop");
        fixture(&project);
        let project = project.canonicalize().unwrap();
        // The fixture is ours: trusted, so its code runs as a user's would.
        std::fs::write(
            home.join(".config/e/trusted.json"),
            serde_json::json!({ "trusted": [project] }).to_string(),
        )
        .unwrap();
        // A version manager's `node` and `php` shims (Grove's, nvm's) find
        // the real binary through HOME, which is ours here: put the real
        // binaries first.
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        if let Some(node) = real_binary("node", &["-p", "process.execPath"]) {
            let _ = std::os::unix::fs::symlink(node, bin.join("node"));
        }
        if let Some(php) = real_binary("php", &["-r", "echo PHP_BINARY;"]) {
            let _ = std::os::unix::fs::symlink(php, bin.join("php"));
        }
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let log = std::fs::File::create(home.join("e.log")).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_e"))
            .arg(&project)
            .env("HOME", &home)
            .env("E_DETACHED", "1")
            // Keys, clicks and dialogs over the socket are for tests only.
            .env("E_UI_AUTOMATION", "1")
            .env("PATH", &path)
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("start e");
        let app = App {
            child,
            home,
            project,
        };
        let start = Instant::now();
        while app.socket().is_none() {
            assert!(start.elapsed() < PATIENCE, "e never opened its socket");
            std::thread::sleep(Duration::from_millis(100));
        }
        // The socket answers before the window is up; a key needs the window.
        while app.call(json!({"method": "key", "keys": ["escape"]}))["ok"] != true {
            assert!(start.elapsed() < PATIENCE, "e never showed its window");
            std::thread::sleep(Duration::from_millis(100));
        }
        app
    }

    fn socket(&self) -> Option<PathBuf> {
        std::fs::read_dir(self.home.join(".config/e"))
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("agent-"))
                    && p.extension().is_some_and(|x| x == "sock")
            })
    }

    /// One request over the socket, and its answer.
    fn call(&self, request: Value) -> Value {
        let path = self.socket().expect("socket");
        let mut stream = connect(&path);
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        writeln!(stream, "{request}").unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}"))
    }

    fn state(&self) -> Value {
        self.call(json!({"method": "ui_state"}))
    }

    fn keys(&self, keys: &[&str]) {
        let r = self.call(json!({"method": "key", "keys": keys}));
        assert_eq!(r["ok"], true, "keys {keys:?}: {r}");
    }

    fn type_text(&self, text: &str) {
        let r = self.call(json!({"method": "key", "text": text}));
        assert_eq!(r["ok"], true, "typing {text:?}: {r}");
    }

    fn command(&self, id: &str) {
        let r = self.call(json!({"method": "command", "id": id}));
        assert_eq!(r["ok"], true, "command {id}: {r}");
    }

    /// Open `name` with ⌘P.
    fn open(&self, name: &str) {
        self.keys(&["cmd+p"]);
        self.type_text(name);
        self.wait_for("the file in the palette", |_| true);
        std::thread::sleep(Duration::from_millis(300));
        self.keys(&["enter"]);
        let file = name.to_string();
        self.wait_for(&format!("{name} open"), move |s| {
            s["editor"]["path"]
                .as_str()
                .is_some_and(|p| p.ends_with(&file))
        });
    }

    /// Put the caret on `line` (1-based) of the open file, at its start.
    fn caret_to(&self, line: usize) {
        let mut keys = vec!["cmd+up"];
        keys.extend(std::iter::repeat_n("down", line - 1));
        self.keys(&keys);
    }

    /// Poll `ui_state` until `ready` says yes; fail with what was on screen.
    fn wait_for(&self, what: &str, ready: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let state = self.state();
            if ready(&state) {
                return state;
            }
            if start.elapsed() > PATIENCE {
                panic!("waited for {what}; the screen said:\n{state:#}");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn file(&self, rel: &str) -> PathBuf {
        self.project.join(rel)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let alive = matches!(self.child.try_wait(), Ok(None));
        if let (true, Some(dir)) = (
            std::thread::panicking(),
            std::env::var_os("E_UI_EVIDENCE").map(PathBuf::from),
        ) {
            // While the window is still there to be seen.
            let _ = std::fs::create_dir_all(&dir);
            let shot = format!("{}.png", std::thread::current().name().unwrap_or("flow"));
            let _ = Command::new("screencapture")
                .arg("-x")
                .arg(dir.join(shot))
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // A failed flow: what the app said, before it goes with its HOME.
        if std::thread::panicking() {
            let log = std::fs::read_to_string(self.home.join("e.log")).unwrap_or_default();
            // A panic's message, rather than the backtrace after it.
            let said: String = match log.find("panicked at") {
                Some(at) => log[at..].chars().take(1500).collect(),
                None => {
                    let n = log.chars().count();
                    log.chars().skip(n.saturating_sub(1500)).collect()
                }
            };
            eprintln!(
                "e {} — its log:\n{said}",
                if alive { "was running" } else { "had exited" }
            );
            // On a machine nobody sits at, all of it and the screen.
            if let Some(dir) = std::env::var_os("E_UI_EVIDENCE") {
                let dir = PathBuf::from(dir);
                let flow = std::thread::current().name().unwrap_or("flow").to_string();
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join(format!("{flow}.log")), &log);
            }
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// A small Laravel project: a model, a controller, two tests that use them,
/// a stand-in for PHPUnit that logs how it was called and reports one
/// failure, and an empty log. Committed, so the gutter has a base.
const INVOICE_CONTROLLER: &str = "<?php\n\nnamespace App\\Http\\Controllers\\Billing;\n\nclass InvoiceController extends Controller\n{\n    public function show(Invoice $invoice)\n    {\n        $this->authorize('view', $invoice);\n        return view('invoices.show');\n    }\n\n    public function update(Invoice $invoice)\n    {\n        return back();\n    }\n}\n";

/// Enough of Laravel for `⌘⏎` and `⌥⌘⏎` to boot, evaluate and explain in: a
/// query builder over the fixture's sqlite database.
const STUB_APP: &str = r#"<?php
namespace App\Support {
    class Money { public static function cents(int $kr): int { return $kr * 100; } }
}
namespace Illuminate\Database\Query {
    class Builder {
        public array $wheres = [];
        public function __construct(public string $table) {}
        public function where($column, $value) { $this->wheres[] = "\"$column\" = '$value'"; return $this; }
        public function toRawSql() { return "select * from \"{$this->table}\"" . ($this->wheres ? ' where ' . implode(' and ', $this->wheres) : ''); }
        public function getConnection() { return \Illuminate\Support\Facades\DB::connection(); }
    }
}
namespace Illuminate\Support\Facades {
    class DB {
        public static function table($table) { return new \Illuminate\Database\Query\Builder($table); }
        public static function connection($name = null) {
            return new class {
                public function getName() { return 'sqlite'; }
                public function getDriverName() { return 'sqlite'; }
                public function select($sql) {
                    $pdo = new \PDO('sqlite:' . __DIR__ . '/../database/database.sqlite');
                    return $pdo->query($sql)->fetchAll(\PDO::FETCH_OBJ);
                }
            };
        }
    }
    class Schema { public static function connection($name) { return new \stdClass(); } }
}
namespace {
    function config($key) { return $key === 'database.default' ? 'sqlite' : ['driver' => 'sqlite', 'database' => __DIR__ . '/../database/database.sqlite']; }
}
"#;

fn fixture(root: &Path) {
    std::fs::create_dir_all(root.join("database")).unwrap();
    let files: &[(&str, &str)] = &[
        // `php artisan test` is what `e` runs here: hand it to the stand-in.
        // `queue:retry` takes the jobs out of `failed_jobs`, as the real
        // one does once they're back on the queue.
        (
            "artisan",
            "<?php\nif (($argv[1] ?? '') === 'queue:retry') {\n    foreach (array_slice($argv, 2) as $id) {\n        if ($id[0] !== '-') {\n            exec('sqlite3 ' . __DIR__ . '/database/database.sqlite ' . escapeshellarg(\"delete from failed_jobs where uuid = '$id'\"));\n        }\n    }\n    exit(0);\n}\n$args = array_map('escapeshellarg', array_slice($argv, 2));\npassthru(__DIR__ . '/vendor/bin/phpunit ' . implode(' ', $args), $code);\nexit($code);\n",
        ),
        (".env", "APP_NAME=Laravel\nDB_CONNECTION=sqlite\n"),
        (
            "database/migrations/2024_01_01_000000_create_orders_table.php",
            "<?php\n\nreturn new class extends Migration {};\n",
        ),
        (
            "app/Jobs/SyncOrders.php",
            "<?php\n\nnamespace App\\Jobs;\n\nclass SyncOrders implements ShouldQueue\n{\n    public function __construct(public Order $order) {}\n\n    public function handle(): void\n    {\n    }\n}\n",
        ),
        ("composer.json", r#"{"autoload": {"psr-4": {"App\\": "app/"}}}"#),
        ("storage/logs/laravel.log", ""),
        (
            "app/Models/Order.php",
            "<?php\n\nnamespace App\\Models;\n\nclass Order\n{\n    public function total(): int\n    {\n        return 1;\n    }\n}\n",
        ),
        (
            "app/Http/Controllers/OrderController.php",
            "<?php\n\nnamespace App\\Http\\Controllers;\n\nclass OrderController extends Controller\n{\n    public function index()\n    {\n        return view('orders.index', ['orders' => $orders]);\n    }\n}\n",
        ),
        (
            "app/Services/Pay.php",
            "<?php\n\nnamespace App\\Services;\n\nclass Pay\n{\n    public function secret(): string\n    {\n        return env('STRIPE_WEBHOOK_SECRET');\n    }\n}\n",
        ),
        (
            "config/services.php",
            "<?php\n\nreturn [\n\n    'postmark' => [\n        'token' => env('POSTMARK_TOKEN'),\n    ],\n\n];\n",
        ),
        (".env.example", "APP_NAME=Laravel\nPOSTMARK_TOKEN=\n"),
        // Enough of an app for `⌘⏎` to boot and evaluate in.
        ("vendor/autoload.php", STUB_APP),
        (
            "bootstrap/app.php",
            "<?php\nreturn new class { public function make($c) { return new class { public function bootstrap() {} }; } public function environment($env) { return false; } };\n",
        ),
        (
            "app/Services/Retries.php",
            "<?php\n\nnamespace App\\Services;\n\nuse Illuminate\\Support\\Facades\\DB;\n\nclass Retries\n{\n    public function waiting()\n    {\n        return DB::table('failed_jobs')->where('queue', 'default');\n    }\n}\n",
        ),
        (
            "app/Services/Prices.php",
            "<?php\n\nnamespace App\\Services;\n\nuse App\\Support\\Money;\n\nclass Prices\n{\n    public function total(): int\n    {\n        return Money::cents(12)\n            + 1;\n    }\n}\n",
        ),
        (
            ".e/rules.toml",
            r#"[[rule]]
id = "no-raw-sql-in-models"
says = "Models build queries with the query builder, never DB::raw"
files = ["app/Models"]
forbid = 'DB::raw'

[[rule]]
id = "billing-authorizes"
says = "Every Billing controller action checks authorization"
files = ["app/Http/Controllers/Billing"]
require = '\$this->authorize\('
per = "method"
level = "error"

[[rule]]
says = "Money is integer cents, never a float"
"#,
        ),
        (
            "app/Http/Controllers/Billing/InvoiceController.php",
            INVOICE_CONTROLLER,
        ),
        (
            "resources/views/orders/index.blade.php",
            "<ul>\n@foreach ($orders as $order)\n    <li>{{ $order->id }}</li>\n@endforeach\n</ul>\n",
        ),
        (
            "tests/Feature/OrderControllerTest.php",
            "<?php\n\nnamespace Tests\\Feature;\n\nuse App\\Http\\Controllers\\OrderController;\n\nclass OrderControllerTest extends TestCase\n{\n}\n",
        ),
        (
            "tests/Unit/OrderTest.php",
            "<?php\n\nnamespace Tests\\Unit;\n\nclass OrderTest extends TestCase\n{\n    public function test_totals(): void\n    {\n    }\n}\n",
        ),
        (
            "tests/Feature/CheckoutTest.php",
            "<?php\n\nnamespace Tests\\Feature;\n\nuse App\\Models\\Order;\n\nclass CheckoutTest extends TestCase\n{\n    public function test_checks_out(): void\n    {\n    }\n}\n",
        ),
        (
            "vendor/bin/phpunit",
            r#"#!/bin/sh
echo "$@" >> "$(dirname "$0")/../../phpunit.log"
while [ $# -gt 0 ]; do case "$1" in --log-junit) out="$2"; shift;; esac; shift; done
cat > "$out" <<X
<?xml version="1.0" encoding="UTF-8"?>
<testsuites>
<testsuite name="Tests\Unit\OrderTest" file="$PWD/tests/Unit/OrderTest.php">
<testcase name="test_totals" class="Tests\Unit\OrderTest" file="$PWD/tests/Unit/OrderTest.php" line="7" time="0.01"/>
</testsuite>
<testsuite name="Tests\Feature\CheckoutTest" file="$PWD/tests/Feature/CheckoutTest.php">
<testcase name="test_checks_out" class="Tests\Feature\CheckoutTest" file="$PWD/tests/Feature/CheckoutTest.php" line="9" time="0.02"><failure>Failed asserting that 1 is 2.</failure></testcase>
</testsuite>
</testsuites>
X
exit 1
"#,
        ),
    ];
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let made = Command::new("sqlite3")
        .arg(root.join("database/database.sqlite"))
        .arg("create table failed_jobs (id integer primary key autoincrement, uuid varchar unique, connection text, queue text, payload text, exception text, failed_at datetime default current_timestamp); create table migrations (id integer primary key autoincrement, migration varchar, batch integer); insert into migrations (migration, batch) values ('2024_01_01_000000_create_orders_table', 1);")
        .status()
        .is_ok_and(|s| s.success());
    assert!(made, "sqlite3");
    use std::os::unix::fs::PermissionsExt;
    let phpunit = root.join("vendor/bin/phpunit");
    std::fs::set_permissions(&phpunit, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(root.join(".gitignore"), "vendor/\nstorage/\nphpunit.log\n").unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.email=t@example.com",
            "-c",
            "user.name=Test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "init",
        ],
    ] {
        let ok = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "git {args:?}");
    }
}

fn lines_of(state: &Value, key: &str) -> Vec<u64> {
    state["editor"][key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().or_else(|| v[0].as_u64()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn typing_marks_the_file_and_undo_unmarks_it() {
    let app = App::launch(json!({}));
    app.open("Order.php");
    app.caret_to(9);
    app.keys(&["cmd+right"]);
    app.type_text(" // one");
    let s = app.wait_for("the edit", |s| s["editor"]["dirty"] == true);
    assert_eq!(lines_of(&s, "changes"), [9], "the changed line is marked");
    app.keys(&["cmd+z"]);
    app.wait_for("undo back to the saved text", |s| {
        s["editor"]["dirty"] == false
    });
    // The markers are worked out once typing pauses, a moment after the undo.
    app.wait_for("the mark to go", |s| lines_of(s, "changes").is_empty());
}

/// Connect to `e`'s socket. With many windows up at once, macOS sometimes
/// refuses a connection to a listener that is alive and accepting (the
/// request never reached `e`, so trying again is safe); wait and try again
/// rather than fail the test.
fn connect(path: &Path) -> UnixStream {
    let start = Instant::now();
    let mut tries = 0;
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => {
                if tries > 0 {
                    eprintln!("ui_flows: connected after {tries} refused attempt(s)");
                }
                return stream;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::WouldBlock
                ) && start.elapsed() < PATIENCE =>
            {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("connect: {e:?}"),
        }
    }
}

/// The binary behind whatever `program` is on PATH, which prints its own path
/// when run with `args` — asked with the real HOME, so a version manager's
/// shim can find it.
fn real_binary(program: &str, args: &[&str]) -> Option<PathBuf> {
    let out = Command::new(program).args(args).output().ok()?;
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

/// A debug adapter that does just enough of DAP: stops once after
/// `configurationDone`, ends on `continue`, and — like a real one — says
/// `terminated` a while after it is told to disconnect.
/// `E_FAKE_DAP=fail-launch` makes `launch` fail.
const FAKE_DAP: &str = r#"
let buf = Buffer.alloc(0), seq = 1;
const mode = process.env.E_FAKE_DAP || "ok";
const send = (m) => {
  m.seq = seq++;
  const b = Buffer.from(JSON.stringify(m));
  process.stdout.write(`Content-Length: ${b.length}\r\n\r\n`);
  process.stdout.write(b);
};
const respond = (r, body = {}, success = true, message) =>
  send({ type: "response", request_seq: r.seq, command: r.command, success, body, message });
const event = (event, body = {}) => send({ type: "event", event, body });
process.stdin.on("data", (d) => {
  buf = Buffer.concat([buf, d]);
  for (;;) {
    const h = buf.indexOf("\r\n\r\n");
    if (h < 0) return;
    const len = +/Content-Length: (\d+)/.exec(buf.slice(0, h).toString())[1];
    if (buf.length < h + 4 + len) return;
    const r = JSON.parse(buf.slice(h + 4, h + 4 + len).toString());
    buf = buf.slice(h + 4 + len);
    if (r.type === "request") handle(r);
  }
});
function handle(r) {
  switch (r.command) {
    case "initialize": return respond(r, { supportsConfigurationDoneRequest: true });
    case "launch":
      if (mode === "fail-launch") return respond(r, {}, false, "no Xdebug listening");
      respond(r);
      return event("initialized");
    case "setBreakpoints":
      return respond(r, { breakpoints: (r.arguments.breakpoints || []).map((b) => ({ verified: true, line: b.line })) });
    case "configurationDone":
      respond(r);
      return event("stopped", { reason: "breakpoint", threadId: 1 });
    case "threads": return respond(r, { threads: [{ id: 1, name: "main" }] });
    case "stackTrace":
      return respond(r, { stackFrames: [{ id: 1, name: "Order::total", line: 9, column: 1 }], totalFrames: 1 });
    case "scopes": return respond(r, { scopes: [{ name: "Locals", variablesReference: 1 }] });
    case "variables": return respond(r, { variables: [{ name: "$total", value: "42", variablesReference: 0 }] });
    case "continue":
      respond(r, { allThreadsContinued: true });
      return event("terminated");
    case "disconnect":
      return setTimeout(() => { event("terminated"); respond(r); process.exit(0); }, 600);
    default: return respond(r);
  }
}
"#;

fn fake_dap(app_home: &Path) -> String {
    let path = app_home.join("fake-dap.js");
    std::fs::write(&path, FAKE_DAP).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_debug_session_ends_cleanly_and_a_finished_one_leaves_the_next_alone() {
    let dir = std::env::temp_dir().join(format!("e-fake-dap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let adapter = fake_dap(&dir);
    let app = App::launch_env(json!({}), &[("E_PHP_DEBUG_ADAPTER", &adapter)]);
    app.open("Order.php");
    let status = |s: &Value| s["debug"]["status"].as_str().unwrap_or("").to_string();

    // Start, stop at the breakpoint, see the frame and its variables.
    app.command("debug");
    let s = app.wait_for("paused", |s| {
        status(s) == "paused" && s["debug"]["vars"] != json!([])
    });
    assert_eq!(s["debug"]["frames"], json!(["Order::total"]));
    assert_eq!(
        s["debug"]["vars"],
        json!([{"name": "$total", "value": "42"}])
    );
    // Continue runs to the end.
    app.command("debug");
    app.wait_for("terminated", |s| {
        status(s) == "terminated" && s["debug"]["session"] == false
    });

    // A second session, stopped; its adapter says `terminated` 600 ms later.
    app.command("debug");
    app.wait_for("paused again", |s| status(s) == "paused");
    app.command("debug-stop");
    app.wait_for("stopped", |s| status(s) == "stopped");
    // A third session starts at once. The second's late `terminated` must
    // not end it.
    app.command("debug");
    app.wait_for("the third session paused", |s| status(s) == "paused");
    std::thread::sleep(Duration::from_millis(1500));
    let s = app.state();
    assert_eq!(
        status(&s),
        "paused",
        "a finished session ended the next: {}",
        s["debug"]
    );
    assert_eq!(s["debug"]["session"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_launch_that_fails_says_so_and_the_next_start_is_fresh() {
    let dir = std::env::temp_dir().join(format!("e-fake-dap-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let adapter = fake_dap(&dir);
    let app = App::launch_env(
        json!({}),
        &[
            ("E_PHP_DEBUG_ADAPTER", &adapter),
            ("E_FAKE_DAP", "fail-launch"),
        ],
    );
    app.open("Order.php");
    app.command("debug");
    let s = app.wait_for("the failure", |s| {
        s["debug"]["status"]
            .as_str()
            .is_some_and(|t| t.starts_with("launch failed"))
    });
    assert!(
        s["debug"]["status"]
            .as_str()
            .unwrap()
            .contains("no Xdebug listening"),
        "{}",
        s["debug"]
    );
    assert_eq!(s["debug"]["session"], false, "nothing left half-started");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn each_pane_of_a_split_keeps_its_own_caret() {
    let app = App::launch(json!({}));
    app.open("Order.php");
    app.caret_to(9);
    app.wait_for("the caret on line 9", |s| s["editor"]["line"] == 9);
    // The right pane opens on the same file, where the left one is, with a
    // caret of its own.
    app.command("split");
    let s = app.wait_for("two panes", |s| {
        s["panes"].as_array().is_some_and(|p| p.len() == 2)
    });
    assert_eq!(
        s["panes"][0]["line"], 9,
        "splitting keeps the left caret: {}",
        s["panes"]
    );
    assert_eq!(
        s["panes"][1]["line"], 9,
        "the right pane opens there: {}",
        s["panes"]
    );
    app.keys(&["cmd+up", "down", "down"]);
    let s = app.wait_for("the right caret on line 3", |s| s["panes"][1]["line"] == 3);
    assert_eq!(
        s["panes"][0]["line"], 9,
        "the left caret stays: {}",
        s["panes"]
    );
    // Back on the left, e works with the left editor, not the last one built.
    app.command("focus-other-pane");
    let s = app.wait_for("the left pane focused", |s| {
        s["panes"][0]["focused"] == true
    });
    assert_eq!(s["editor"]["line"], 9, "the active editor is the left one");
    app.keys(&["down"]);
    let s = app.wait_for("the left caret on line 10", |s| s["panes"][0]["line"] == 10);
    assert_eq!(
        s["panes"][1]["line"], 3,
        "the right caret stays: {}",
        s["panes"]
    );
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn find_and_replace_works_on_the_focused_panes_file() {
    let app = App::launch(json!({}));
    app.open("Order.php");
    let order_len = app.state()["editor"]["length"].as_u64().unwrap();
    // Order.php on the left, Pay.php (no "total" in it) on the right.
    app.command("split");
    app.wait_for("two panes", |s| {
        s["panes"].as_array().is_some_and(|p| p.len() == 2)
    });
    // The new pane's editor takes the keyboard a moment after it's built.
    std::thread::sleep(Duration::from_millis(500));
    app.open("Pay.php");
    let pay_len = app.state()["editor"]["length"].as_u64().unwrap();
    // Find "total" on the left, to be replaced with "sum".
    app.command("focus-other-pane");
    app.wait_for("the left pane focused", |s| {
        s["panes"][0]["focused"] == true
    });
    app.command("replace");
    app.type_text("total");
    app.keys(&["tab"]);
    app.type_text("sum");
    // Over on the right, Replace has nothing to replace: the matches found
    // on the left are offsets into Order.php, not Pay.php.
    app.command("focus-other-pane");
    app.wait_for("the right pane focused", |s| {
        s["panes"][1]["focused"] == true
    });
    app.command("replace");
    app.keys(&["tab", "enter"]);
    std::thread::sleep(Duration::from_millis(300));
    let s = app.state();
    assert!(
        s["editor"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with("Pay.php")),
        "{}",
        s["editor"]
    );
    assert_eq!(
        s["editor"]["dirty"], false,
        "Pay.php was edited: {}",
        s["editor"]
    );
    assert_eq!(s["editor"]["length"], pay_len);
    // Back on the left, it replaces there.
    app.command("focus-other-pane");
    app.wait_for("the left pane focused", |s| {
        s["panes"][0]["focused"] == true
    });
    app.command("replace");
    app.keys(&["tab", "enter"]);
    let s = app.wait_for("Order.php edited", |s| s["editor"]["dirty"] == true);
    assert_eq!(
        s["editor"]["length"],
        order_len - 2,
        "\"total\" became \"sum\": {}",
        s["editor"]
    );
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn an_agents_command_waits_for_the_users_answer() {
    let app = App::launch(json!({}));
    let run = |command: &str| json!({"method": "run", "command": command});
    let card = |text: &'static str| {
        move |s: &Value| s["dialog"]["kind"] == "run" && s["dialog"]["text"] == text
    };
    std::thread::scope(|scope| {
        // Run once: it runs, and the next command asks again.
        let once = scope.spawn(|| app.call(run("echo once")));
        app.wait_for("the card", card("echo once"));
        app.call(json!({"method": "dialog", "action": "confirm"}));
        let r = once.join().unwrap();
        assert_eq!(r["stdout"].as_str().map(str::trim), Some("once"), "{r}");

        // Deny: nothing runs, and the agent is told.
        let denied = scope.spawn(|| app.call(run("echo denied > denied.txt")));
        app.wait_for("the card again", card("echo denied > denied.txt"));
        app.call(json!({"method": "dialog", "action": "cancel"}));
        let r = denied.join().unwrap();
        assert_eq!(r["ok"], false, "{r}");
        assert!(r["error"].as_str().unwrap().contains("denied"), "{r}");
        assert!(!app.file("denied.txt").exists(), "a denied command ran");

        // For the session: this one and later ones run without a card.
        let session = scope.spawn(|| app.call(run("echo first")));
        app.wait_for("the card once more", card("echo first"));
        app.call(json!({"method": "dialog", "action": "session"}));
        assert_eq!(session.join().unwrap()["ok"], true);
    });
    let r = app.call(run("echo later"));
    assert_eq!(r["stdout"].as_str().map(str::trim), Some("later"), "{r}");
    assert_eq!(app.state()["dialog"], Value::Null);
}

/// Two proposals: the second waits its turn, and one for a file that has
/// changed since isn't written over it.
#[test]
#[ignore = "opens a window; run with --ignored"]
fn an_agents_proposals_are_answered_one_at_a_time() {
    let app = App::launch(json!({}));
    for (name, text) in [
        ("one.txt", &b"Bl\xE5b\xE6r\nold\n"[..]),
        ("two.txt", b"old\n"),
    ] {
        std::fs::write(app.file(name), text).unwrap();
    }
    let propose = |name: &str, content: &str| json!({"method": "propose_edit", "path": app.file(name), "content": content});
    let card = |name: &'static str| {
        move |s: &Value| {
            let d = &s["dialog"];
            d["kind"] == "propose_edit" && d["text"].as_str().is_some_and(|t| t.ends_with(name))
        }
    };
    let (one, two) = (
        propose("one.txt", "Blåbær\nnew\n"),
        propose("two.txt", "new\n"),
    );
    std::thread::scope(|scope| {
        let first = scope.spawn(|| app.call(one));
        app.wait_for("the first card", card("one.txt"));
        let second = scope.spawn(|| app.call(two));
        std::thread::sleep(Duration::from_millis(300));
        app.wait_for("still the first card", card("one.txt"));
        app.call(json!({"method": "dialog", "action": "confirm"}));
        assert_eq!(first.join().unwrap()["applied"], 1);
        // The other line as it was, in the encoding it was.
        let bytes = std::fs::read(app.file("one.txt")).unwrap();
        assert_eq!(bytes, b"Bl\xE5b\xE6r\nnew\n");

        app.wait_for("the second card", card("two.txt"));
        std::fs::write(app.file("two.txt"), "mine\n").unwrap();
        app.call(json!({"method": "dialog", "action": "confirm"}));
        let r = second.join().unwrap();
        assert!(r["error"].as_str().unwrap().contains("changed"), "{r}");
        assert_eq!(
            std::fs::read_to_string(app.file("two.txt")).unwrap(),
            "mine\n"
        );
    });
    assert_eq!(app.state()["dialog"], Value::Null);
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn stop_ends_a_test_run_that_hangs() {
    let app = App::launch(json!({}));
    // `php artisan test` that never finishes, and says who it is.
    std::fs::write(
        app.file("artisan"),
        "<?php if (($argv[1] ?? '') === 'test') { \
           file_put_contents(__DIR__.'/test.pid', getmypid()); sleep(120); }\n",
    )
    .unwrap();
    let status = |s: &Value| s["tests"]["status"].as_str().unwrap_or("").to_string();
    app.command("tdd-run");
    app.wait_for("the run", |s| status(s) == "running");
    let pid_file = app.file("test.pid");
    let start = Instant::now();
    while !pid_file.exists() && start.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(50));
    }
    let pid = std::fs::read_to_string(&pid_file).expect("the test run started");
    let alive = |pid: &str| {
        Command::new("kill")
            .args(["-0", pid.trim()])
            .status()
            .is_ok_and(|s| s.success())
    };
    assert!(alive(&pid));
    app.command("stop-tests");
    app.wait_for("stopped", |s| status(s) == "stopped");
    let start = Instant::now();
    while alive(&pid) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!alive(&pid), "the test process outlived Stop");
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn saving_writes_the_file() {
    let app = App::launch(json!({"format_on_save": false}));
    app.open("Order.php");
    app.caret_to(9);
    app.keys(&["cmd+right"]);
    app.type_text(" // saved");
    app.wait_for("the edit", |s| s["editor"]["dirty"] == true);
    app.keys(&["cmd+s"]);
    app.wait_for("the save", |s| s["editor"]["dirty"] == false);
    let text = std::fs::read_to_string(app.file("app/Models/Order.php")).unwrap();
    assert!(text.contains("return 1; // saved"), "{text}");
}

/// `⌘B` twice leaves a word as it was, and Enter continues a list but not a
/// line of code that looks like one.
#[test]
#[ignore = "opens a window; run with --ignored"]
fn writing_markdown_toggles_bold_and_leaves_code_alone() {
    let app = App::launch(json!({}));
    let notes = app.file("NOTES.md");
    std::fs::write(&notes, "word\n\n- a\n\n```yaml\n- b\n```\n").unwrap();
    app.open("NOTES.md");
    let saved = |what: &str, expected: &str| {
        app.keys(&["cmd+s"]);
        let start = Instant::now();
        loop {
            let text = std::fs::read_to_string(&notes).unwrap();
            if text == expected {
                return;
            }
            assert!(start.elapsed() < PATIENCE, "{what}: {text:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    app.caret_to(1);
    app.keys(&["shift+cmd+right", "cmd+b"]);
    saved("bold", "**word**\n\n- a\n\n```yaml\n- b\n```\n");
    app.keys(&["cmd+b"]);
    saved("not bold", "word\n\n- a\n\n```yaml\n- b\n```\n");

    app.caret_to(6);
    app.keys(&["cmd+right", "enter"]);
    app.type_text("c");
    saved("a line of code", "word\n\n- a\n\n```yaml\n- b\nc\n```\n");
    app.caret_to(3);
    app.keys(&["cmd+right", "enter"]);
    app.type_text("d");
    saved(
        "the next item",
        "word\n\n- a\n- d\n\n```yaml\n- b\nc\n```\n",
    );
    // In the middle of an item, and of a line of code. (Saving trims the
    // space after a marker with nothing behind it.)
    app.keys(&["left", "enter"]);
    app.type_text("e");
    saved(
        "the item split",
        "word\n\n- a\n-\n- ed\n\n```yaml\n- b\nc\n```\n",
    );
    app.caret_to(8);
    app.keys(&["cmd+right", "left", "enter"]);
    saved(
        "the code split",
        "word\n\n- a\n-\n- ed\n\n```yaml\n-\nb\nc\n```\n",
    );
}

/// Format Table lines up the table the caret is in, as one step to undo.
#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_markdown_table_is_lined_up_around_the_caret() {
    let app = App::launch(json!({}));
    let notes = app.file("TABLE.md");
    let text = "Prices\n\n|Item|Price|\n|-|-:|\n|Apple|1|\n|Fig|1200|\n";
    std::fs::write(&notes, text).unwrap();
    app.open("TABLE.md");
    let saved = |what: &str, expected: &str| {
        app.keys(&["cmd+s"]);
        let start = Instant::now();
        while std::fs::read_to_string(&notes).unwrap() != expected {
            assert!(start.elapsed() < PATIENCE, "{what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    // Outside the table there is nothing to do.
    app.caret_to(1);
    app.command("md-format-table");
    app.wait_for("the reason", |s| {
        s["toasts"].to_string().contains("caret in a table")
    });
    app.caret_to(6);
    app.keys(&["cmd+right"]);
    app.command("md-format-table");
    saved(
        "lined up",
        "Prices\n\n| Item  | Price |\n| ----- | ----: |\n| Apple |     1 |\n| Fig   |  1200 |\n",
    );
    // Still after the 1200, before its pipe.
    let s = app.state();
    assert_eq!(
        (&s["editor"]["line"], &s["editor"]["col"]),
        (&json!(6), &json!(16))
    );
    app.keys(&["cmd+z"]);
    saved("undone", text);
}

/// Links in the Markdown preview go to headings, here and in another file —
/// into a `<details>` too, which opens with a click.
#[test]
#[ignore = "opens a window; run with --ignored"]
fn markdown_links_go_to_headings_and_details_open() {
    let app = App::launch(json!({}));
    let filler: String = (0..60).map(|n| format!("## Part {n}\n\n")).collect();
    let text = format!(
        "[far](#The-far-end)\n\n[other](OTHER.md#part-40)\n\n[deep](#deep)\n\n<details>\n<summary>More</summary>\n\n- [ ] inside\n\n{filler}### Deep\n\n</details>\n\n{filler}## The far end\n\n{filler}"
    );
    std::fs::write(app.file("LINKS.md"), &text).unwrap();
    std::fs::write(app.file("OTHER.md"), &filler).unwrap();
    let line_of = |what: &str| text.lines().position(|l| l == what).unwrap() as f64 + 1.0;
    app.open("LINKS.md");
    app.keys(&["shift+cmd+m"]);
    let line = |s: &Value| s["preview"]["line"].as_f64().unwrap_or(0.0);
    let inside = |s: &Value| {
        let rect = &s["preview"]["tasks"][0]["rect"];
        rect[3].as_f64() > rect[1].as_f64()
    };
    let s = app.wait_for("the preview", |s| {
        s["preview"]["rect"][3].as_f64() > Some(0.0)
    });
    assert!(!inside(&s), "folded to begin with");
    // The blocks at the top are a line of text each, 10 apart.
    let click = |row: f64| {
        let pane = &s["preview"]["rect"];
        let (x, y) = (pane[0].as_f64().unwrap(), pane[1].as_f64().unwrap());
        let y = y + 28.0 + 10.0 + row * 30.3;
        let r = app.call(json!({"method": "click", "x": x + 28.0 + 8.0, "y": y}));
        assert_eq!(r["ok"], true, "{r}");
    };
    let to_the_top = || {
        app.keys(&["cmd+down", "cmd+up"]);
        app.wait_for("the top", |s| line(s) == 1.0);
    };

    click(3.0);
    app.wait_for("what the details hold", inside);
    click(3.0);
    app.wait_for("them folded again", |s| !inside(s));

    // The preview goes there, and the editor along with it; its caret stays.
    click(0.0);
    let far = line_of("## The far end");
    let s = app.wait_for("the far end", |s| {
        (line(s) - far).abs() < 0.5 && (s["editor"]["top"].as_f64().unwrap() - far).abs() <= 1.0
    });
    assert_eq!(s["editor"]["line"], 1);
    to_the_top();

    // Into the details, which open for it.
    click(2.0);
    app.wait_for("the details open", |s| inside(s) && line(s) > 100.0);
    let s = app.state();
    assert!(line(&s) < line_of("</details>"), "{s:#}");
    to_the_top();

    click(1.0);
    app.wait_for("the heading in the other file", |s| {
        s["editor"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with("OTHER.md"))
            && s["editor"]["line"] == 81
    });
}

/// The Markdown preview keeps to the editor's lines, and its task boxes tick
/// the text: undone with ⌘Z, and without the preview losing its place.
#[test]
#[ignore = "opens a window; run with --ignored"]
fn the_markdown_preview_follows_lines_and_ticks_tasks() {
    let app = App::launch(json!({}));
    let todo = app.file("TODO.md");
    // Drawn far from evenly: a long code block, then headings.
    let code = "code\n".repeat(60);
    let headings: String = (0..40).map(|n| format!("# Heading {n}\n\n")).collect();
    let text = format!("- [ ] first\n\n```\n{code}```\n\n{headings}> - [x] last\n");
    std::fs::write(&todo, &text).unwrap();
    app.open("TODO.md");
    app.keys(&["shift+cmd+m"]);
    let line = |s: &Value| s["preview"]["line"].as_f64().unwrap_or(0.0);
    let checked = |s: &Value, task: usize| s["preview"]["tasks"][task]["checked"].clone();
    let click = |rect: &Value, x: f64, y: f64| {
        let at = |a: usize, b: usize, t: f64| {
            let (a, b) = (rect[a].as_f64().unwrap(), rect[b].as_f64().unwrap());
            a + (b - a) * t
        };
        let r = app.call(json!({"method": "click", "x": at(0, 2, x), "y": at(1, 3, y)}));
        assert_eq!(r["ok"], true, "{r}");
    };
    let saved = |what: &str, expected: &str| {
        app.keys(&["cmd+s"]);
        let start = Instant::now();
        while std::fs::read_to_string(&todo).unwrap() != expected {
            assert!(start.elapsed() < PATIENCE, "{what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    let s = app.wait_for("the preview", |s| {
        s["preview"]["tasks"][1]["rect"][3].as_f64() > Some(0.0)
    });
    assert_eq!(
        (checked(&s, 0), checked(&s, 1)),
        (json!(false), json!(true))
    );
    assert_eq!(line(&s), 1.0);

    click(&s["preview"]["tasks"][0]["rect"], 0.5, 0.5);
    app.wait_for("the first box ticked", |s| checked(s, 0) == true);
    saved("ticked", &text.replace("[ ] first", "[x] first"));
    app.keys(&["cmd+z"]);
    app.wait_for("the first box cleared", |s| checked(s, 0) == false);
    saved("undone", &text);

    // The same line at the top of both.
    for caret in [60, 90, 110] {
        app.caret_to(caret);
        let s = app.wait_for("the preview beside the editor", |s| {
            let top = s["editor"]["top"].as_f64().unwrap();
            top > 1.0 && (line(s) - top).abs() <= 1.0
        });
        assert_eq!(s["editor"]["line"], caret);
    }
    // And the end of both.
    let in_sight = |s: &Value| {
        let (pane, last) = (&s["preview"]["rect"], &s["preview"]["tasks"][1]["rect"]);
        last[1].as_f64() > pane[1].as_f64() && last[3].as_f64() < pane[3].as_f64()
    };
    app.keys(&["cmd+down"]);
    app.wait_for("the last box", in_sight);

    // The preview scrolled, by its scroll bar: the editor goes along, but not
    // its caret, and a tick moves neither.
    app.keys(&["cmd+up"]);
    let s = app.wait_for("the top", |s| line(s) == 1.0);
    let pane = &s["preview"]["rect"];
    let width = pane[2].as_f64().unwrap() - pane[0].as_f64().unwrap();
    click(pane, 1.0 - 4.0 / width, 0.98);
    let before = app.wait_for("the last box, by the scroll bar", in_sight);
    let top = |s: &Value| s["editor"]["top"].as_f64().unwrap();
    let before = match top(&before) > 1.0 {
        true => before,
        false => app.wait_for("the editor along with it", |s| top(s) > 1.0),
    };
    assert!((line(&before) - top(&before)).abs() < 30.0, "{before:#}");
    assert_eq!(before["editor"]["line"], 1);
    // In a small window, a message can be lying over the box.
    app.wait_for("the messages gone", |s| s["toasts"] == json!([]));
    click(&before["preview"]["tasks"][1]["rect"], 0.5, 0.5);
    let after = app.wait_for("the last box cleared", |s| checked(s, 1) == false);
    std::thread::sleep(Duration::from_millis(400));
    let after_all = app.state();
    for s in [&after, &after_all] {
        assert!((line(s) - line(&before)).abs() < 0.5, "{before:#}\n{s:#}");
        assert_eq!(top(s), top(&before), "{before:#}\n{s:#}");
    }
    saved("cleared", &text.replace("[x] last", "[ ] last"));
}

/// Scrolling the Markdown preview scrolls the editor to the same line, through
/// lines that wrap and blocks drawn taller than written, and typing goes back
/// to the caret.
#[test]
#[ignore = "opens a window; run with --ignored"]
fn the_editor_follows_the_markdown_preview() {
    let app = App::launch(json!({}));
    let long = "words that go on and on until the line has wrapped ".repeat(8);
    let text: String = (0..60)
        .map(|n| match n % 3 {
            0 => format!("## Part {n}\n\n"),
            1 => format!("{long}\n\n"),
            _ => "```\na\nb\nc\n```\n\n".to_string(),
        })
        .collect();
    std::fs::write(app.file("LONG.md"), format!("{text}The end\n")).unwrap();
    app.open("LONG.md");
    app.keys(&["shift+cmd+m"]);
    let line = |s: &Value| s["preview"]["line"].as_f64().unwrap_or(0.0);
    let top = |s: &Value| s["editor"]["top"].as_f64().unwrap();
    let s = app.wait_for("the preview", |s| {
        s["preview"]["rect"][3].as_f64() > Some(0.0)
    });
    let pane: Vec<f64> = (0..4)
        .map(|i| s["preview"]["rect"][i].as_f64().unwrap())
        .collect();
    let bar = |down: f64| {
        let (x, y) = (pane[2] - 4.0, pane[1] + (pane[3] - pane[1]) * down);
        let r = app.call(json!({"method": "click", "x": x, "y": y}));
        assert_eq!(r["ok"], true, "{r}");
        // A click outside the editor takes the keyboard from it.
        let r = app.call(json!({"method": "focus", "target": "editor"}));
        assert_eq!(r["ok"], true, "{r}");
    };
    let mut seen = Vec::new();
    for down in [0.3, 0.6, 0.45, 0.75] {
        let was = app.state();
        bar(down);
        app.wait_for("the preview scrolled", |s| {
            (line(s) - line(&was)).abs() > 3.0
        });
        app.wait_for("the editor beside it", |s| (top(s) - line(s)).abs() <= 1.0);
        // And there they stay.
        std::thread::sleep(Duration::from_millis(300));
        let s = app.state();
        assert!((top(&s) - line(&s)).abs() <= 1.0, "{down}: {s:#}");
        assert_eq!(s["editor"]["line"], 1, "the caret stays");
        seen.push(line(&s));
    }
    assert!(
        seen[0] < seen[2] && seen[2] < seen[1] && seen[1] < seen[3],
        "{seen:?}"
    );

    // The end of one is the end of the other. (Not at the very bottom: that
    // near the window's corner, macOS takes the click to resize it.)
    bar(0.98);
    app.wait_for("the end of both", |s| top(s) > seen[3]);
    std::thread::sleep(Duration::from_millis(300));
    let at_end = app.state();
    app.keys(&["cmd+down"]);
    std::thread::sleep(Duration::from_millis(300));
    let end = app.state();
    assert!(end["editor"]["line"].as_u64() > Some(100), "{end:#}");
    assert!(
        (top(&end) - top(&at_end)).abs() <= 1.0,
        "{at_end:#}\n{end:#}"
    );

    // Typing is at the caret, and the preview follows there.
    app.keys(&["cmd+up"]);
    app.wait_for("the top", |s| line(s) == 1.0);
    bar(0.6);
    app.wait_for("further down", |s| top(s) > 20.0);
    app.type_text("x");
    app.wait_for("the caret and the preview by it", |s| {
        top(s) == 1.0 && line(s) < 2.0
    });
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_message_shows_in_the_window_counts_repeats_and_goes() {
    let app = App::launch(json!({}));
    // Ours only: e may have its own to say at launch (a language server
    // that isn't installed on this machine, say).
    let ours = |s: &Value| {
        s["toasts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["text"] == "Tests passed")
            .cloned()
            .collect::<Vec<_>>()
    };
    for _ in 0..2 {
        app.call(json!({"method": "notify", "message": "Tests passed"}));
    }
    let s = app.wait_for("the message", |s| !ours(s).is_empty());
    assert_eq!(ours(&s), [json!({"text": "Tests passed", "count": 2})]);
    app.wait_for("the message to go by itself", |s| ours(s).is_empty());
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_slip_in_the_settings_is_told_and_costs_nothing() {
    // A comma too many. Opening the project saves it as the last one, which
    // must not put a fresh file over the user's.
    let slip = "{\n  \"theme\": \"nord\",\n  \"snippets\": {},\n}\n";
    let app = App::launch_text(slip, &[]);
    app.wait_for("the message", |s| {
        s["toasts"].as_array().into_iter().flatten().any(|t| {
            t["text"]
                .as_str()
                .is_some_and(|t| t.contains("config.json") && t.contains("line 4"))
        })
    });
    app.command("theme");
    std::thread::sleep(Duration::from_millis(300));
    let kept = std::fs::read_to_string(app.home.join(".config/e/config.json")).unwrap();
    assert_eq!(kept, slip);
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_breakpoint_stays_with_its_line() {
    let app = App::launch(json!({}));
    app.open("Order.php");
    app.caret_to(9);
    app.command("debug-toggle-breakpoint");
    app.wait_for("the breakpoint", |s| lines_of(s, "breakpoints") == [9]);
    app.caret_to(2);
    app.type_text("\n\n");
    app.wait_for("the breakpoint two lines down", |s| {
        lines_of(s, "breakpoints") == [11]
    });
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_change_is_peeked_staged_and_left_on_disk() {
    let app = App::launch(json!({"format_on_save": false}));
    app.open("Order.php");
    app.caret_to(9);
    app.keys(&["cmd+right"]);
    app.type_text(" // staged");
    app.keys(&["cmd+s"]);
    app.wait_for("the save", |s| s["editor"]["dirty"] == false);
    app.command("git-peek-change");
    let s = app.wait_for("the peek", |s| !s["hunk_peek"].is_null());
    assert_eq!(s["hunk_peek"]["old_lines"], json!(["        return 1;"]));
    app.command("git-stage-change");
    app.wait_for("the change staged", |s| s["hunk_peek"]["staged"] == true);
    let staged = Command::new("git")
        .arg("-C")
        .arg(&app.project)
        .args(["diff", "--cached", "--name-only"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&staged.stdout).trim(),
        "app/Models/Order.php"
    );

    // Peeked again, it knows; and Unstage takes it back out.
    app.keys(&["escape"]);
    app.wait_for("the peek closed", |s| s["hunk_peek"].is_null());
    app.command("git-peek-change");
    app.wait_for("the peek seeing it staged", |s| {
        s["hunk_peek"]["staged"] == true
    });
    app.command("git-unstage-change");
    app.wait_for("the change unstaged", |s| s["hunk_peek"]["staged"] == false);
    let staged = Command::new("git")
        .arg("-C")
        .arg(&app.project)
        .args(["diff", "--cached", "--name-only"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&staged.stdout).trim(), "");
    assert!(std::fs::read_to_string(app.file("app/Models/Order.php"))
        .unwrap()
        .contains("return 1; // staged"));
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_logged_exception_lands_on_the_line_that_caused_it() {
    let app = App::launch(json!({}));
    app.open("OrderController.php");
    // Read once, so the entry below is new to `e`.
    std::thread::sleep(Duration::from_secs(3));
    let controller = app.file("app/Http/Controllers/OrderController.php");
    let entry = format!(
        "[2026-10-28 20:15:03] local.ERROR: Undefined variable $orders {{\"exception\":\"[object] (ErrorException(code: 0): Undefined variable $orders at {}:9)\n[stacktrace]\n#0 {{main}}\n\"}} \n",
        controller.display()
    );
    std::fs::OpenOptions::new()
        .append(true)
        .open(app.file("storage/logs/laravel.log"))
        .unwrap()
        .write_all(entry.as_bytes())
        .unwrap();
    let s = app.wait_for("the exception on line 9", |s| {
        lines_of(s, "exceptions") == [9]
    });
    assert!(
        s["editor"]["exceptions"][0][1]
            .as_str()
            .unwrap()
            .contains("ErrorException: Undefined variable $orders"),
        "{s:#}"
    );
    app.caret_to(9);
    let actions = app.call(json!({"method": "code_actions"}));
    let titles = actions.to_string();
    assert!(
        titles.contains("Exception: ask the agent to fix"),
        "{titles}"
    );
    app.keys(&["escape"]);
    app.keys(&["cmd+s"]);
    app.wait_for("the exception cleared by the save", |s| {
        lines_of(s, "exceptions").is_empty()
    });
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn saving_a_model_runs_the_tests_that_use_it() {
    let app = App::launch(json!({"test_on_save": true, "format_on_save": false}));
    app.open("Order.php");
    app.caret_to(9);
    app.keys(&["cmd+right"]);
    app.type_text(" // run");
    app.keys(&["cmd+s"]);
    let s = app.wait_for("the tests run on save", |s| {
        s["tests_on_save"]["failed"].is_u64()
    });
    assert_eq!(s["tests_on_save"], json!({"passed": 1, "failed": 1}));
    let calls = std::fs::read_to_string(app.file("phpunit.log")).unwrap();
    assert!(
        calls.contains("--filter=CheckoutTest|OrderTest"),
        "only the tests that use Order: {calls}"
    );
    app.open("CheckoutTest.php");
    app.wait_for("the failed test marked", |s| {
        s["editor"]["tests"] == json!([[9, "failed"]])
    });
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn saving_a_view_runs_the_tests_of_its_controller() {
    let app = App::launch(json!({"test_on_save": true, "format_on_save": false}));
    app.open("index.blade.php");
    app.caret_to(1);
    app.type_text("Orders");
    app.keys(&["cmd+s"]);
    app.wait_for("the tests run on save", |s| {
        s["tests_on_save"]["failed"].is_u64()
    });
    let calls = std::fs::read_to_string(app.file("phpunit.log")).unwrap();
    assert!(
        calls.contains("tests/Feature/OrderControllerTest.php"),
        "the test of the controller that renders it: {calls}"
    );
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn env_outside_config_is_moved_into_it() {
    let app = App::launch(json!({"format_on_save": false}));
    app.open("Pay.php");
    let flagged = |app: &App| {
        app.call(json!({"method": "diagnostics"}))
            .to_string()
            .contains("env('STRIPE_WEBHOOK_SECRET') is null once the config is cached")
    };
    let start = Instant::now();
    while !flagged(&app) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no env() warning: {}",
            app.call(json!({"method": "diagnostics"}))
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    // On the call: before the `;` that ends the line.
    app.caret_to(9);
    app.keys(&["cmd+right", "left"]);
    let actions = app.call(json!({"method": "code_actions"}));
    assert!(
        actions.to_string().contains(
            "Move env('STRIPE_WEBHOOK_SECRET') to config/services.php and read config('services.stripe.webhook_secret')"
        ),
        "{actions}"
    );
    let applied = app
        .call(json!({"method": "apply_code_action", "title": "Move env('STRIPE_WEBHOOK_SECRET')"}));
    assert_eq!(applied["ok"], true, "{applied}");
    app.keys(&["cmd+s"]);
    app.wait_for("the save", |s| s["editor"]["dirty"] == false);

    let read = |rel: &str| std::fs::read_to_string(app.file(rel)).unwrap();
    let start = Instant::now();
    while !read("config/services.php").contains("'stripe'") {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{}",
            read("config/services.php")
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        read("app/Services/Pay.php").contains("return config('services.stripe.webhook_secret');"),
        "{}",
        read("app/Services/Pay.php")
    );
    assert!(
        read("config/services.php").contains(
            "    'stripe' => [\n        'webhook_secret' => env('STRIPE_WEBHOOK_SECRET'),\n    ],"
        ),
        "{}",
        read("config/services.php")
    );
    assert!(
        read(".env.example").ends_with("POSTMARK_TOKEN=\nSTRIPE_WEBHOOK_SECRET=\n"),
        "{:?}",
        read(".env.example")
    );
    let start = Instant::now();
    while flagged(&app) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the warning stays"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_failed_job_shows_on_its_handle_and_is_retried() {
    let app = App::launch(json!({}));
    app.open("SyncOrders.php");
    let payload = r#"{"uuid":"u-1","displayName":"App\\Jobs\\SyncOrders","data":{"commandName":"App\\Jobs\\SyncOrders","command":"O:19:\"App\\Jobs\\SyncOrders\":1:{s:5:\"order\";O:45:\"Illuminate\\Contracts\\Database\\ModelIdentifier\":2:{s:5:\"class\";s:16:\"App\\Models\\Order\";s:2:\"id\";i:14;}}"}}"#;
    let exception = "RuntimeException: The warehouse said no in /var/www/html/app/Jobs/SyncOrders.php:11\nStack trace:\n#0 {main}";
    let sql = format!(
        "insert into failed_jobs (uuid, connection, queue, payload, exception, failed_at) values ('u-1', 'database', 'default', '{}', '{}', '2026-10-29 14:02:11');",
        payload.replace('\'', "''"),
        exception.replace('\'', "''"),
    );
    let ok = Command::new("sqlite3")
        .arg(app.file("database/database.sqlite"))
        .arg(&sql)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "insert");

    let s = app.wait_for("the failed job on handle()", |s| {
        lines_of(s, "exceptions") == [9]
    });
    assert_eq!(
        s["editor"]["exceptions"][0][1],
        "✖ Failed job SyncOrders: RuntimeException: The warehouse said no · 14:02:11"
    );
    app.caret_to(9);
    let actions = app.call(json!({"method": "code_actions"})).to_string();
    assert!(
        actions.contains("Failed job: retry SyncOrders (queue:retry)"),
        "{actions}"
    );
    assert!(
        actions.contains("Failed job: ask the agent to fix"),
        "{actions}"
    );
    let applied = app.call(json!({"method": "apply_code_action", "title": "Failed job: retry"}));
    assert_eq!(applied["ok"], true, "{applied}");
    app.wait_for("the job gone once retried", |s| {
        lines_of(s, "exceptions").is_empty()
    });
}

/// `git` in `dir`, as a test author, failing the test when it fails.
fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.email=t@example.com",
            "-c",
            "user.name=Test",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(ok, "git {args:?}");
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn switching_branches_tells_which_migrations_the_database_lacks() {
    let app = App::launch(json!({}));
    let project = app.project.clone();
    // In step to begin with: no bar.
    std::thread::sleep(Duration::from_secs(3));
    assert!(app.state()["migration_drift"].is_null());

    // A branch with a migration of its own, made by a commit: no bar for
    // that — it's the work at hand.
    git(&project, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(
        project.join("database/migrations/2026_10_01_000000_add_sku_to_orders.php"),
        "<?php\n\nreturn new class extends Migration {};\n",
    )
    .unwrap();
    git(&project, &["add", "-A"]);
    git(&project, &["commit", "-qm", "Add sku"]);
    std::thread::sleep(Duration::from_secs(3));
    assert!(app.state()["migration_drift"].is_null());

    // Back and forth: on `feature` its migration hasn't run.
    git(&project, &["checkout", "-q", "main"]);
    git(&project, &["checkout", "-q", "feature"]);
    let s = app.wait_for("the bar for the pending migration", |s| {
        s["migration_drift"]["pending"] == json!(["2026_10_01_000000_add_sku_to_orders"])
    });
    assert_eq!(
        s["migration_drift"]["summary"],
        "1 migration on this branch hasn't run"
    );

    // Migrated (from a terminal, say): the bar goes.
    let ok = Command::new("sqlite3")
        .arg(app.file("database/database.sqlite"))
        .arg("insert into migrations (migration, batch) values ('2026_10_01_000000_add_sku_to_orders', 2);")
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "insert");
    app.wait_for("the bar gone once migrated", |s| {
        s["migration_drift"].is_null()
    });

    // On `main`, the database has a migration the branch doesn't.
    git(&project, &["checkout", "-q", "main"]);
    let s = app.wait_for("the bar for the foreign migration", |s| {
        s["migration_drift"]["foreign"] == json!(["2026_10_01_000000_add_sku_to_orders"])
    });
    assert_eq!(
        s["migration_drift"]["summary"],
        "The database has 2026_10_01_000000_add_sku_to_orders, which this branch doesn't"
    );
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn the_projects_rules_are_checked_as_you_type_and_at_the_ship_gate() {
    let app = App::launch(json!({"format_on_save": false}));
    // An agent reads them, and where the project breaks them now.
    let rules = app.call(json!({"method": "rules", "check": true}));
    assert_eq!(rules["rules"].as_array().map(Vec::len), Some(3), "{rules}");
    assert_eq!(rules["rules"][2]["checked"], false, "{rules}");
    assert_eq!(
        rules["breaches"],
        json!([{
            "path": "app/Http/Controllers/Billing/InvoiceController.php",
            "line": 13,
            "col": 21,
            "rule": "billing-authorizes",
            "says": "Every Billing controller action checks authorization",
        }]),
        "{rules}"
    );
    let map = app.call(json!({"method": "laravel_map", "include": ["routes"]}));
    assert_eq!(map["rules"][0]["id"], "no-raw-sql-in-models", "{map}");

    // As you type.
    let says = |app: &App, what: &str| {
        app.call(json!({"method": "diagnostics"}))
            .to_string()
            .contains(what)
    };
    app.open("Order.php");
    app.caret_to(6);
    app.keys(&["cmd+right", "enter"]);
    app.type_text("const SQL = DB::raw;");
    app.keys(&["cmd+s"]);
    app.wait_for("the save", |s| s["editor"]["dirty"] == false);
    let start = Instant::now();
    while !says(&app, "never DB::raw") {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no rule warning: {} in {}",
            app.call(json!({"method": "diagnostics"})),
            std::fs::read_to_string(app.file("app/Models/Order.php")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(200));
    }

    // An agent changes update() and leaves it unauthorized: the review
    // flags both, and the error rule blocks the ship gate.
    std::fs::write(
        app.file("app/Http/Controllers/Billing/InvoiceController.php"),
        INVOICE_CONTROLLER.replace(
            "        return back();",
            "        $invoice->touch();\n        return back();",
        ),
    )
    .unwrap();
    app.command("session-review");
    let state = app.wait_for("the rule flags", |s| {
        s["review"]["flags"]
            .as_array()
            .is_some_and(|f| f.iter().filter(|f| f["code"] == "project-rule").count() == 2)
    });
    let flags: Vec<String> = state["review"]["flags"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "project-rule")
        .map(|f| {
            format!(
                "{} {}:{} {}",
                f["severity"], f["path"], f["line"], f["message"]
            )
        })
        .collect();
    assert_eq!(
        flags,
        [
            r#""Danger" "app/Http/Controllers/Billing/InvoiceController.php":13 "Every Billing controller action checks authorization (billing-authorizes)""#,
            r#""Warn" "app/Models/Order.php":7 "Models build queries with the query builder, never DB::raw (no-raw-sql-in-models)""#,
        ],
    );
    assert_eq!(state["review"]["ship"], "Blocked", "{state:#}");
    app.command("session-review");

    // The rules file says where it doesn't read.
    app.command("project-rules");
    app.wait_for("the rules file", |s| {
        s["editor"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with(".e/rules.toml"))
    });
    app.keys(&["cmd+down"]);
    app.type_text("scope = 1");
    let start = Instant::now();
    while !says(&app, "unknown field `scope`") {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no error in the rules file: {}",
            app.call(json!({"method": "diagnostics"}))
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn an_expression_is_evaluated_where_it_is_written() {
    let app = App::launch(json!({"format_on_save": false}));
    app.open("Prices.php");
    // On the statement's first line; it ends on the next.
    app.caret_to(11);
    app.keys(&["cmd+right", "cmd+enter"]);
    let evals = |s: &Value| s["editor"]["evals"].clone();
    let state = app.wait_for("the value", |s| {
        evals(s).as_array().is_some_and(|e| {
            e.iter()
                .any(|e| e[1].as_str().is_some_and(|l| l.starts_with("⇒")))
        })
    });
    let label = evals(&state)[0][1].as_str().unwrap().to_string();
    assert_eq!(evals(&state)[0][0], 12, "{state:#}");
    assert!(label.starts_with("⇒ 1201 · "), "{label}");

    // All of it in the Tinker panel.
    app.caret_to(12);
    let actions = app.call(json!({"method": "code_actions"}));
    assert!(
        actions
            .to_string()
            .contains("Evaluate: show the full result and its queries"),
        "{actions}"
    );
    let applied =
        app.call(json!({"method": "apply_code_action", "title": "Evaluate: show the full result"}));
    assert_eq!(applied["ok"], true, "{applied}");
    app.wait_for("the Tinker panel", |s| {
        s["open"]
            .as_array()
            .is_some_and(|o| o.iter().any(|p| p == "tinker"))
    });
    app.command("tinker");

    // It moves with its line, and goes when the line changes.
    app.caret_to(9);
    app.keys(&["cmd+right", "enter"]);
    app.type_text("// a note");
    app.keys(&["escape"]);
    app.wait_for("the value one line down", |s| evals(s)[0][0] == 13);
    app.keys(&["down", "down", "down", "cmd+right"]);
    app.wait_for("the caret on the value's line", |s| {
        s["editor"]["line"] == 13
    });
    app.type_text(" + 2");
    app.wait_for("the value gone", |s| {
        evals(s).as_array().is_some_and(Vec::is_empty)
    });

    // A declaration isn't a value.
    app.caret_to(9);
    app.keys(&["cmd+enter"]);
    std::thread::sleep(Duration::from_millis(500));
    assert!(evals(&app.state()).as_array().is_some_and(Vec::is_empty));
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn a_query_is_explained_and_its_index_added() {
    let app = App::launch(json!({"format_on_save": false}));
    app.open("Retries.php");
    app.caret_to(11);
    app.keys(&["cmd+right", "cmd+alt+enter"]);
    let evals = |s: &Value| s["editor"]["evals"].clone();
    let state = app.wait_for("the plan", |s| {
        evals(s).as_array().is_some_and(|e| {
            e.iter()
                .any(|e| e[1].as_str().is_some_and(|l| l.starts_with("EXPLAIN")))
        })
    });
    assert_eq!(
        evals(&state)[0],
        json!([11, "EXPLAIN ✖ Full scan: SCAN failed_jobs — an index on failed_jobs (queue) would cover it"]),
        "{state:#}"
    );
    let actions = app.call(json!({"method": "code_actions"}));
    assert!(
        actions
            .to_string()
            .contains("Explain: add an index on failed_jobs (queue) (new migration)"),
        "{actions}"
    );
    let applied = app.call(json!({
        "method": "apply_code_action",
        "title": "Explain: add an index on failed_jobs (queue)",
    }));
    assert_eq!(applied["ok"], true, "{applied}");
    let state = app.wait_for("the migration open", |s| {
        s["editor"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with("_add_queue_index_to_failed_jobs_table.php"))
    });
    let path = state["editor"]["path"].as_str().unwrap();
    let migration = std::fs::read_to_string(path).unwrap();
    assert!(
        migration.contains("Schema::table('failed_jobs', function (Blueprint $table) {\n            $table->index(['queue']);"),
        "{migration}"
    );
}

#[test]
#[ignore = "opens a window; run with --ignored"]
fn e_wait_returns_once_the_tab_is_closed() {
    let app = App::launch(json!({}));
    let file = app.project.join("app/Models/Order.php");
    // As git runs `$GIT_EDITOR <file>` in e's terminal.
    let mut waiting = Command::new(env!("CARGO_BIN_EXE_e"))
        .args(["--wait".as_ref(), file.as_os_str()])
        .env("E_EDITOR_SOCK", app.socket().expect("socket"))
        .env("HOME", &app.home)
        .spawn()
        .expect("e --wait");
    app.wait_for("the file open", |s| {
        s["editor"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with("Order.php"))
    });
    std::thread::sleep(Duration::from_millis(600));
    assert!(
        waiting.try_wait().unwrap().is_none(),
        "returned with the tab still open"
    );
    app.keys(&["cmd+w"]);
    let start = Instant::now();
    let status = loop {
        if let Some(status) = waiting.try_wait().unwrap() {
            break status;
        }
        assert!(
            start.elapsed() < PATIENCE,
            "still waiting after the tab closed"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success(), "{status:?}");

    // Without --wait it opens the file in this window and returns at once.
    let status = Command::new(env!("CARGO_BIN_EXE_e"))
        .arg(&file)
        .env("E_EDITOR_SOCK", app.socket().expect("socket"))
        .status()
        .expect("e <file>");
    assert!(status.success());
    app.wait_for("the file open again", |s| {
        s["editor"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with("Order.php"))
    });
}

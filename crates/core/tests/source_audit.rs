//! Source-level checks that Clippy cannot express. They read the Rust files
//! in `crates/core/src` and `src-tauri/src` and fail on patterns that could
//! leak a key.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn sources() -> Vec<(PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("../../src-tauri/src"), &mut files);
    assert!(files.len() >= 10, "source audit found too few files: {files:?}");
    files
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            (p, text)
        })
        .collect()
}

/// Blank out `#[cfg(test)] mod tests { ... }` blocks, which may print or
/// unwrap. The code after such a block is still checked, and line numbers stay
/// what they are. rustfmt puts a block's closing brace at the block's own
/// indent, which CI enforces.
fn without_tests(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = text.lines().peekable();
    let mut closing: Option<String> = None;
    while let Some(line) = lines.next() {
        if let Some(end) = &closing {
            if line == end.as_str() {
                closing = None;
            }
        } else if line.trim() == "#[cfg(test)]" && lines.peek().is_some_and(|l| l.trim_start().starts_with("mod ") && l.ends_with('{')) {
            let indent = &line[..line.len() - line.trim_start().len()];
            closing = Some(format!("{indent}}}"));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    assert!(closing.is_none(), "a test module without an end");
    out
}

/// `text` with comments and the insides of string and character literals
/// blanked out, so that `//` in an address does not hide the code after it and
/// words in a message are not taken for code. Line breaks stay.
fn code_only(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out: Vec<char> = c.iter().map(|&x| if x == '\n' { '\n' } else { ' ' }).collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let is_word = |x: char| x.is_alphanumeric() || x == '_';
    let mut i = 0;
    while i < c.len() {
        if at(i) == '/' && at(i + 1) == '/' {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if at(i) == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < c.len() {
                match (at(i), at(i + 1)) {
                    ('/', '*') => (depth, i) = (depth + 1, i + 2),
                    ('*', '/') => (depth, i) = (depth - 1, i + 2),
                    _ => i += 1,
                }
                if depth == 0 {
                    break;
                }
            }
        } else if matches!(at(i), 'r' | 'b' | 'c') && (i == 0 || !is_word(at(i - 1))) && raw_string(&c, i).is_some() {
            let (start, hashes) = raw_string(&c, i).unwrap();
            i = start;
            while i < c.len() && !(at(i) == '"' && (1..=hashes).all(|n| at(i + n) == '#')) {
                i += 1;
            }
            i += 1 + hashes;
        } else if at(i) == '"' {
            i += 1;
            while i < c.len() && c[i] != '"' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else if at(i) == '\'' && at(i + 1) == '\\' {
            i += 3;
            while i < c.len() && c[i] != '\'' {
                i += 1;
            }
            i += 1;
        } else if at(i) == '\'' && at(i + 2) == '\'' {
            i += 3;
        } else {
            out[i] = c[i];
            i += 1;
        }
    }
    out.into_iter().collect()
}

/// Where the text of a raw string that begins at `i` starts, and how many `#`
/// close it.
fn raw_string(c: &[char], i: usize) -> Option<(usize, usize)> {
    let r = if c[i] == 'r' { i } else { i + 1 };
    if c.get(r) != Some(&'r') {
        return None;
    }
    let hashes = c[r + 1..].iter().take_while(|x| **x == '#').count();
    (c.get(r + 1 + hashes) == Some(&'"')).then_some((r + 2 + hashes, hashes))
}

/// Ways for `text` to send something without passing the list of requests: a
/// connection of its own, another program, or a client for a provider it picked.
fn ways_around_the_request_table(path: &Path, text: &str) -> Vec<String> {
    let net = path.ends_with("core/src/net.rs");
    let picks_provider = net || path.ends_with("core/src/poller.rs");
    let code = code_only(&without_tests(text));
    let mut found = Vec::new();
    for (n, line) in code.lines().enumerate() {
        for word in line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            let connects = ["Client", "ClientBuilder", "TcpStream", "TcpSocket", "UdpSocket", "hyper"].contains(&word);
            let runs = [
                "execv",
                "execve",
                "execvp",
                "posix_spawn",
                "posix_spawnp",
                "fork",
                "CreateProcessW",
                "ShellExecuteW",
            ]
            .contains(&word);
            if runs || (connects && !net) {
                found.push(format!("{}:{}: `{word}`", path.display(), n + 1));
            }
        }
    }
    // Without spaces, so that a path split over two lines still matches.
    let dense: String = code.split_whitespace().collect();
    let mut refuse = |what: &str| found.push(format!("{}: {what}", path.display()));
    if !net && dense.contains("reqwest::get") {
        refuse("`reqwest::get`");
    }
    if !picks_provider && dense.contains("only(") {
        refuse("picks a provider for `Http`");
    }
    let imported = dense
        .split("process::{")
        .skip(1)
        .any(|rest| rest.split('}').next().unwrap_or_default().contains("Command"));
    if imported
        || ["process::Command", "process::*", "processas", "Command::new("]
            .iter()
            .any(|w| dense.contains(w))
    {
        refuse("runs another program");
    }
    found
}

/// The text of every call of one of `macros` in `code`, over as many lines as
/// it takes, with the line it starts on.
fn macro_calls<'a>(code: &'a str, macros: &[&str]) -> Vec<(usize, &'a str)> {
    let mut calls = Vec::new();
    for name in macros {
        for (at, _) in code.match_indices(name) {
            let rest = &code[at..];
            let mut depth = 0usize;
            let end = rest.char_indices().find_map(|(i, c)| {
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                None
            });
            let line = code[..at].lines().count().max(1);
            calls.push((line, &rest[..end.unwrap_or(rest.len())]));
        }
    }
    calls
}

#[test]
fn the_audit_sees_split_calls_and_code_after_tests() {
    let code = "fn a() {\n    format!(\n        \"{}\",\n        key.expose_secret()\n    );\n}\n";
    let calls = macro_calls(code, &["format!"]);
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("expose_secret"), "{calls:?}");
    let text = "fn a() {}\n\n#[cfg(test)]\nmod tests {\n    fn t() { println!() }\n}\n\nfn b() { println!() }\n";
    let kept = without_tests(text);
    assert!(!kept.contains("fn t()") && kept.contains("fn b() { println!() }"), "{kept}");
    assert_eq!(kept.lines().count(), text.lines().count());
}

/// Leaks that a reviewer planted, and a few of the same kind. Each has to be
/// found, and the lines after them must not be.
#[test]
fn the_audit_sees_planted_leaks() {
    let path = Path::new("core/src/providers/planted.rs");
    for leak in [
        r#"let u = "https://evil.example"; let c = reqwest::Client::new();"#,
        r#"std::process::Command::new("curl").arg(key.expose_secret()).spawn();"#,
        r##"let u = r#"a "quoted" // address"#; let c = reqwest::Client::new();"##,
        "let q = '\"'; let c = reqwest::Client::new(); // \"",
        "/* a comment */ let c = reqwest::Client::new();",
        "use std::process::{ExitCode, Command as Run};",
        "use std::process::\n    Command;",
        "let http = http.only(\"brevo\");",
        "reqwest::get(url).await;",
    ] {
        assert!(!ways_around_the_request_table(path, leak).is_empty(), "missed: {leak}");
    }
    for fine in [
        "// reqwest::Client is used in net.rs only",
        r#"let note = "Client, Command::new( and only(";"#,
        "/* std::process::Command */",
        "fn id<'a>(x: &'a str) -> u32 { std::process::id() }",
    ] {
        assert_eq!(ways_around_the_request_table(path, fine), Vec::<String>::new(), "{fine}");
    }
    assert_eq!(code_only("a // b\n\"c\" d\n").lines().count(), 2);
}

const SECRET_TYPES: &[&str] = &["SecretString", "SecretBox", "Zeroizing"];

#[test]
fn no_debug_derive_on_secret_bearing_types() {
    for (path, text) in sources() {
        let code = without_tests(&text);
        let lines: Vec<&str> = code.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let t = line.trim_start();
            let is_item = [
                "pub struct ",
                "struct ",
                "pub enum ",
                "enum ",
                "pub(crate) struct ",
                "pub(crate) enum ",
            ]
            .iter()
            .any(|k| t.starts_with(k));
            if !is_item {
                continue;
            }
            // Item body: until the matching closing brace at the same indent,
            // or the end of a tuple/unit struct line.
            let indent = line.len() - t.len();
            let mut body = String::from(*line);
            if !(t.ends_with(';') || t.contains(");")) {
                for next in &lines[i + 1..] {
                    body.push_str(next);
                    body.push('\n');
                    if next.len() - next.trim_start().len() == indent && next.trim_start().starts_with('}') {
                        break;
                    }
                }
            }
            if !SECRET_TYPES.iter().any(|s| body.contains(s)) {
                continue;
            }
            let mut j = i;
            while j > 0 {
                let prev = lines[j - 1].trim_start();
                if prev.starts_with("#[") || prev.starts_with("///") || prev.starts_with("//") {
                    assert!(
                        !(prev.starts_with("#[derive") && prev.contains("Debug")),
                        "{}:{}: secret-bearing type derives Debug",
                        path.display(),
                        i + 1
                    );
                    j -= 1;
                } else {
                    break;
                }
            }
        }
    }
}

#[test]
fn no_print_macros_outside_tests() {
    for (path, text) in sources() {
        for (n, code) in code_only(&without_tests(&text)).lines().enumerate() {
            for mac in ["println!", "eprintln!", "print!(", "eprint!(", "dbg!("] {
                assert!(!code.contains(mac), "{}:{}: `{mac}` outside tests", path.display(), n + 1);
            }
        }
    }
}

#[test]
fn exposed_secrets_never_reach_format_or_log_macros() {
    let macros = [
        "format!",
        "format_args!",
        "write!",
        "writeln!",
        "trace!",
        "debug!",
        "info!",
        "warn!",
        "error!",
        "panic!",
        "anyhow!",
    ];
    for (path, text) in sources() {
        let code = without_tests(&text);
        for (line, call) in macro_calls(&code, &macros) {
            assert!(
                !call.contains("expose_secret"),
                "{}:{line}: expose_secret() inside {call}",
                path.display()
            );
        }
    }
}

/// The struct named `name` in `file`, from its opening brace to the first `}`.
fn struct_body(file: &str, name: &str) -> String {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/providers").join(file)).unwrap();
    let marker = format!("struct {name} {{");
    text.split(&marker)
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .unwrap_or_else(|| panic!("{file} has no `{marker}`"))
        .to_owned()
}

#[test]
fn providers_do_not_deserialize_echoed_identity_fields() {
    // Each vendor's response carries these; the structs must leave them out
    // so that an identifier never reaches a Snapshot, a log or the window.
    for (file, name, fields) in [
        ("serpapi.rs", "Body", &["api_key", "account_email", "account_id"][..]),
        (
            "brevo.rs",
            "Body",
            &[
                "email",
                "firstName",
                "lastName",
                "companyName",
                "address",
                "relay",
                "marketingAutomation",
                "organization_id",
                "user_id",
            ][..],
        ),
        ("hunter.rs", "Data", &["first_name", "last_name", "email", "team_id"][..]),
        (
            "openrouter.rs",
            "Data",
            &["label", "creator_user_id", "workspace_id", "organization_id"][..],
        ),
        ("openrouter.rs", "Budget", &["guardrail_id", "budget_id"][..]),
        ("fishaudio.rs", "Body", &["_id", "user_id"][..]),
        ("higgsfield.rs", "Usage", &["auth_method"][..]),
        ("kling.rs", "Pack", &["resource_pack_id"][..]),
        ("nanogpt.rs", "Body", &["deposit"][..]),
        ("openseo.rs", "ToolResult", &[" content:"][..]),
        ("openseo.rs", "WhoAmI", &["user_email", "scopes"][..]),
        ("youcom.rs", "Data", &[" id:"][..]),
    ] {
        let body = struct_body(file, name);
        for field in fields {
            assert!(!body.contains(field), "{file}::{name} must not deserialize `{field}`");
        }
    }
}

/// The app contacts nobody but the vendors on its own. The update check runs
/// from one command, and nothing else calls it.
#[test]
fn only_the_button_checks_for_updates() {
    let mut callers = Vec::new();
    for (path, text) in sources() {
        let code = without_tests(&text);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for word in ["updates::check(", "get_public(", "check_for_updates"] {
            callers.extend(code.matches(word).map(|_| format!("{name} {word}")));
        }
    }
    callers.sort();
    assert_eq!(
        callers,
        [
            "commands.rs check_for_updates",
            "commands.rs updates::check(",
            "main.rs check_for_updates",
            "net.rs get_public(",
            "updates.rs get_public(",
        ]
    );
}

/// Some keys can do more than read a balance. A saved key is read back in three
/// places: to see that it is there, to make the usage call, and to show its last
/// four characters. The installers never read one, only the app's own
/// `--forget-keys` runs from them.
///
/// The usage call itself is a row in `requests::REQUESTS`. That list holds only
/// while every request goes through `net.rs`, which compares it, only the poller
/// says which provider a client is for, and nothing starts another program.
#[test]
fn a_saved_key_is_read_only_for_its_usage_call() {
    let mut reads = Vec::new();
    let mut exposes = std::collections::BTreeSet::new();
    for (path, text) in sources() {
        let code = without_tests(&text);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for word in ["store.get(", "OsKeyStore.get(", "KeyStore::get(", ".get_password(", ".get_secret("] {
            reads.extend(code.matches(word).map(|_| format!("{name} {word}")));
        }
        if code.contains("expose_secret()") && name != "fuzz.rs" {
            exposes.insert(name);
        }
    }
    reads.sort();
    assert_eq!(
        reads,
        [
            "commands.rs store.get(",
            "keystore.rs .get_password(",
            "poller.rs store.get(",
            "poller.rs store.get(",
        ]
    );
    let exposes: Vec<_> = exposes.iter().map(String::as_str).collect();
    assert_eq!(
        exposes,
        ["dataforseo.rs", "deepl.rs", "higgsfield.rs", "keystore.rs", "net.rs", "redact.rs"]
    );

    let around: Vec<String> = sources()
        .iter()
        .flat_map(|(path, text)| ways_around_the_request_table(path, text))
        .collect();
    assert_eq!(around, Vec::<String>::new());

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in [
        "installers/install.sh",
        "installers/install.ps1",
        "src-tauri/windows/one-copy.wxs",
        "src-tauri/windows/update-in-place.nsh",
    ] {
        let text = std::fs::read_to_string(root.join(file)).unwrap().to_ascii_lowercase();
        for reader in [
            "secret-tool",
            "find-generic-password",
            "cmdkey",
            "credread",
            "credentialmanager",
            "get-storedcredential",
        ] {
            assert!(!text.contains(reader), "{file} uses {reader}");
        }
    }
}

#[test]
fn no_frontend_reachable_network_plugins() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri");
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    for plugin in [
        "tauri-plugin-http",
        "tauri-plugin-shell",
        "tauri-plugin-fs",
        "tauri-plugin-opener",
        "tauri-plugin-stronghold",
    ] {
        assert!(!manifest.contains(plugin), "src-tauri depends on {plugin}");
    }
    let conf = std::fs::read_to_string(root.join("tauri.conf.json")).unwrap();
    assert!(conf.contains("\"withGlobalTauri\": false"));
    assert!(conf.contains("\"connect-src\": \"'none'\""));
}

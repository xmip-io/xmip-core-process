//! A Work Process unit generated from a [`Program`]: the Rust crate a
//! design compiles into, built into a library a node loads through the C
//! ABI (ADR-0066 clause 4), and the module entry that names it in the
//! cluster's configuration.
//!
//! The crate carries the program in its binary form and exports it with
//! [`crate::export_work_process!`]; it holds no code of the design's own,
//! so building it is building Xmip's engine with one program inside. Its
//! manifest says the unit works offline (the owner, 2026-10-22: *We can
//! only use standards, code and compiled units that explicitly work
//! offline!*), which is true of everything it is made of.
//!
//! **Every name is written in its file's own quoting** (open problem 251):
//! a value in `Cargo.toml` or the module entry through the TOML codec's
//! basic string (`codec::toml::quote`), a value in the library's Rust
//! through Rust's debug quoting, and a value in a comment of either the
//! same way, so no quote, backslash or line break a developer typed, nor
//! any other character, ends a string or a comment early and says
//! something the design did not. A module name `cargo new` would refuse is
//! refused in words before anything is generated ([`refusal`]); the VS
//! Code extension asks it here and checks nothing of its own.
//!
//! **The crate takes `xmip-core-process` by path** (`PROCESS`), from the
//! estate's working tree this generator was built from, as every estate
//! crate takes another (ADR-0005 and ADR-0066, amendments 2026-11-28 and
//! 2026-12-05): a git URL does not resolve, since the crate's manifest
//! inherits from the estate's root (open problem 248). The crate is a
//! workspace of its own, so it builds in whatever folder the developer
//! keeps it, on a machine holding that working tree.

use core::fmt::NumBuffer;
use std::fmt::Write as _;

use codec::toml::quote;

use crate::form;
use crate::program::Program;

/// Where the generated crate finds `xmip-core-process`: this crate's own
/// folder in the estate's working tree it was built from, so the unit is
/// built against the engine whose program form it carries. Cargo reads the
/// folder's manifest through the estate's root above it, which a git
/// source does not have.
const PROCESS: &str = env!("CARGO_MANIFEST_DIR");

/// Where a unit came from and what it is called.
#[derive(Clone, Copy, Debug)]
pub struct Origin<'a> {
    /// The design's file, as the developer named it.
    pub design: &'a str,
    /// The format it was read as.
    pub format: &'a str,
    /// The module's name: its `[[modules]]` entry and its crate's.
    pub module: &'a str,
    /// The module's version.
    pub version: (u32, u32, u32),
}

/// A generated unit: its crate's two files and its module entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generated {
    /// `Cargo.toml`.
    pub cargo: String,
    /// `src/lib.rs`.
    pub library: String,
    /// The `[[modules]]` entry declaring it, for `cluster.xmip`.
    pub module: String,
}

/// The unit `program` compiles into.
///
/// # Errors
///
/// The module's name makes a crate `cargo new` would refuse, said in words
/// ([`refusal`]); nothing is generated.
pub fn unit(program: &Program, origin: &Origin<'_>) -> Result<Generated, String> {
    if let Some(why) = refusal(origin.module) {
        return Err(why);
    }
    Ok(Generated {
        cargo: cargo(origin),
        library: library(program, origin),
        module: module(program, origin),
    })
}

/// The Rust keywords `cargo new` refuses a package's name for, lowercase:
/// a crate's name here is never anything else ([`crate_name`]). Measured
/// with cargo 1.100 on 2026-12-02: `gen`, `raw`, `safe` and `union` it
/// takes.
const KEYWORDS: [&str; 50] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "if", "impl", "in",
    "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// The names Windows keeps for a device, which `cargo new` refuses there,
/// and with which a built library does not open there.
const DEVICES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Why the crate [`crate_name`] makes of `module` is refused, in words;
/// `None` where it is taken. A unit's crate is a new package, so it is
/// held to what `cargo new` holds one to, on every system, since a unit
/// is built for each a node runs on: a name, beginning with a letter, that
/// is no Rust keyword, not `test`, which Rust's own test library holds,
/// and no name Windows keeps for a device. Cargo itself refuses a
/// manifest's name that is empty or begins with anything but a letter;
/// the rest it refuses as it makes a package. [`crate_name`] keeps ASCII
/// letters and digits, joined by single hyphens and beginning with one of
/// them, so no other rule of cargo's can be broken.
#[must_use]
pub fn refusal(module: &str) -> Option<String> {
    if module.trim().is_empty() {
        return Some("a Work Process unit needs a module name".to_string());
    }
    let name = crate_name(module);
    let why = match name.chars().next() {
        None => "a package's name is made of letters and digits, and it holds none",
        Some(first) if first.is_ascii_digit() => "a package's name cannot begin with a digit",
        _ if name == "test" => "Rust's own test library is called test",
        _ if KEYWORDS.contains(&name.as_str()) => "it is a Rust keyword",
        _ if DEVICES.contains(&name.as_str()) => "Windows keeps that name for a device",
        _ => return None,
    };
    Some(format!(
        "the module name {module:?} makes the crate {name:?}, which cargo refuses: {why}"
    ))
}

/// The crate's name: the module's, as cargo spells a crate. Its ASCII
/// letters and digits, lowercase, each run of any other characters between
/// them one hyphen, and none at either end: `Order "flow"` is `order-flow`,
/// whose library, `order_flow`, is a name in Rust's own style.
#[must_use]
pub fn crate_name(module: &str) -> String {
    let mut name = String::with_capacity(module.len());
    for c in module.chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    if name.ends_with('-') {
        name.pop();
    }
    name
}

/// The name the module entry gives the crate's library: the crate's, as
/// cargo names its library, with no system's prefix or suffix, so one
/// `cluster.xmip` names it on every system and the node names the file as
/// its own system does (`xmip_module.h` section 1).
#[must_use]
pub fn library_name(module: &str) -> String {
    crate_name(module).replace('-', "_")
}

/// The library file cargo builds the crate into, on this machine's system:
/// [`library_name`] as the header names a module's library here.
#[must_use]
pub fn library_file(module: &str) -> String {
    xmip_core_abi::boundaries::library_file_name(&library_name(module))
}

/// `version` as the manifest and the module entry write it.
fn version((major, minor, patch): (u32, u32, u32)) -> String {
    format!("{major}.{minor}.{patch}")
}

/// `value` as a comment of the generated Rust holds it: as Rust's debug
/// quoting writes it inside a string literal, the quotes left off, so no
/// line break, control or direction character is written raw and the
/// comment ends where it was written; and a backtick as `\u{60}`, so the
/// value closes no code span of the comment.
fn commented(value: &str) -> String {
    value.escape_debug().to_string().replace('`', "\\u{60}")
}

fn cargo(origin: &Origin<'_>) -> String {
    format!(
        "# Generated by Xmip from the design {design}, read as {format}. Compile the\n\
         # design again rather than edit this file.\n\
         [workspace]\n\n\
         [package]\n\
         name = {name}\n\
         version = {version}\n\
         edition = \"2024\"\n\
         publish = false\n\n\
         [lib]\n\
         crate-type = [\"cdylib\"]\n\
         path = \"src/lib.rs\"\n\n\
         [dependencies]\n\
         # The engine from the estate's working tree the design was compiled with.\n\
         process = {{ package = \"xmip-core-process\", path = {process} }}\n",
        design = quote(origin.design),
        format = quote(origin.format),
        name = quote(&crate_name(origin.module)),
        version = quote(&version(origin.version)),
        process = quote(PROCESS),
    )
}

fn library(program: &Program, origin: &Origin<'_>) -> String {
    let bytes = form::program(program);
    // The name and the design's file in backticks: a generated crate passes
    // the lints its own build runs, whatever the design was called.
    let mut text = format!(
        "//! The Work Process `{name}`, generated by Xmip from `{design}`, a {format}\n\
         //! design: its compiled program, exported as a Work Process unit\n\
         //! (`xmip_module.h` section 13). Compile the design again rather than\n\
         //! edit this file.\n\n\
         const PROGRAM: &[u8] = &[\n",
        name = commented(&program.name),
        design = commented(origin.design),
        format = commented(origin.format),
    );
    let mut number = NumBuffer::<u8>::new();
    for line in bytes.chunks(16) {
        text.push_str("    ");
        for (at, byte) in line.iter().enumerate() {
            if at > 0 {
                text.push_str(", ");
            }
            text.push_str(byte.format_into(&mut number));
        }
        text.push_str(",\n");
    }
    let (major, minor, patch) = origin.version;
    #[expect(clippy::let_underscore_must_use, reason = "a String takes every write")]
    let _ = write!(
        text,
        "];\n\n\
         process::export_work_process!(\n    \
         PROGRAM,\n    \
         unit = {unit:?},\n    \
         version = ({major}, {minor}, {patch})\n\
         );\n",
        unit = program.name,
    );
    text
}

fn module(program: &Program, origin: &Origin<'_>) -> String {
    format!(
        "[[modules]]\n\
         name = {module}\n\
         start = true\n\n\
         [modules.manifest]\n\
         offline = true\n\n\
         [modules.manifest.identity]\n\
         name = {module}\n\
         version = {version}\n\n\
         [[modules.manifest.capabilities]]\n\
         capability = \"work-process\"\n\
         execution_host = \"native-rust\"\n\
         trusted_required = false\n\n\
         [modules.manifest.entrypoint]\n\
         library_path = {library}\n\
         symbol = \"xmip_create_module_v1\"\n\n\
         [[modules.manifest.units]]\n\
         name = {unit}\n\
         capability = \"work-process\"\n\
         stages = [\"process\"]\n\
         offline = true\n",
        module = quote(origin.module),
        version = quote(&version(origin.version)),
        library = quote(&library_name(origin.module)),
        unit = quote(&program.name),
    )
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    /// What a developer may type as a file's or a module's name, or a
    /// design name as its process: spaces, both quotes, backslashes, every
    /// line break, a tab, a TOML comment's, table's and string's marks,
    /// Markdown's backtick, a direction override, and beyond ASCII.
    const TYPED: [&str; 8] = [
        "Order flow",
        "order \"flow\" 'v2'",
        "C:\\designs\\orders\\",
        "orders\nname = \"injected\"\r\n[workspace]",
        "orders\t# comment ] \"\"\" ''' \u{7f}\u{0}",
        "`orders` ``flow``",
        "Ordrar flöde \u{202e}\u{2028}\u{85} \u{1f980}",
        "orders\\\"\n//! injected\n*/ /*",
    ];

    /// A program named `name` with no steps: of a program the generator
    /// writes its name and its bytes.
    fn named(name: &str) -> Program {
        Program {
            name: name.to_string(),
            nodes: Vec::new(),
            scopes: Vec::new(),
            starts: Vec::new(),
            sets: Vec::new(),
            values: Vec::new(),
        }
    }

    fn origin<'a>(design: &'a str, module: &'a str) -> Origin<'a> {
        Origin {
            design,
            format: "bpmn",
            module,
            version: (1, 2, 3),
        }
    }

    fn parsed(text: &str, typed: &str) -> toml::Table {
        text.parse()
            .unwrap_or_else(|error| panic!("{typed:?}: {error}\n{text}"))
    }

    #[test]
    fn every_name_reads_back_whole_from_the_toml_it_is_written_into() {
        for typed in TYPED {
            let module = format!("orders {typed}");
            let generated =
                unit(&named(typed), &origin(typed, &module)).expect("the unit should be generated");

            let cargo = parsed(&generated.cargo, typed);
            let mut tables: Vec<&str> = cargo.keys().map(String::as_str).collect();
            tables.sort_unstable();
            assert_eq!(tables, ["dependencies", "lib", "package", "workspace"]);
            let package = &cargo["package"];
            assert_eq!(package["name"].as_str(), Some(crate_name(&module).as_str()));
            assert_eq!(package["version"].as_str(), Some("1.2.3"));
            // The design's file, in the comment, read back whole by the codec.
            let first = generated.cargo.lines().next().unwrap_or_default();
            let quoted = first.strip_prefix("# Generated by Xmip from the design ");
            let (design, after) = codec::toml::unquote_prefix(quoted.unwrap_or_default())
                .unwrap_or_else(|error| panic!("{typed:?}: {error}: {first}"));
            assert_eq!(
                (design.as_str(), after),
                (typed, ", read as \"bpmn\". Compile the")
            );

            let entry = parsed(&generated.module, typed);
            let declared = &entry["modules"][0];
            assert_eq!(declared["name"].as_str(), Some(module.as_str()));
            let manifest = &declared["manifest"];
            assert_eq!(manifest["identity"]["name"].as_str(), Some(module.as_str()));
            assert_eq!(manifest["identity"]["version"].as_str(), Some("1.2.3"));
            assert_eq!(manifest["units"][0]["name"].as_str(), Some(typed));
            let library = manifest["entrypoint"]["library_path"].as_str();
            assert_eq!(library, Some(library_name(&module).as_str()));
        }
    }

    /// The library's Rust is compiled from such names by the runtime's
    /// example unit (`approval_unit`), whose design and module are named
    /// so; here, that each stays in the one literal or comment it is
    /// written into.
    #[test]
    fn every_name_stays_in_the_literal_or_the_comment_it_is_written_into() {
        let plain = unit(&named("Orders"), &origin("orders.bpmn", "orders"))
            .expect("the unit should be generated");
        // Its lines but the program's bytes, which are as many as its name's.
        let written = |text: &str| {
            let byte = |line: &str| line.trim_start().starts_with(|c: char| c.is_ascii_digit());
            text.lines().filter(|line| !byte(line)).count()
        };
        for typed in TYPED {
            let library = unit(&named(typed), &origin(typed, "orders"))
                .expect("the unit should be generated")
                .library;
            assert_eq!(
                written(&library),
                written(&plain.library),
                "{typed:?} broke a line:\n{library}"
            );
            let raw = |c: char| c.is_control() || ['\u{202e}', '\u{2028}', '\u{85}'].contains(&c);
            assert!(
                !library.chars().any(|c| c != '\n' && raw(c)),
                "{typed:?} is written raw:\n{library}"
            );
            let first = library.lines().next().unwrap_or_default();
            assert_eq!(
                first.matches('`').count(),
                4,
                "{typed:?} opens a span: {first}"
            );
            assert!(library.lines().take(4).all(|line| line.starts_with("//! ")));
            assert!(
                library.contains(&format!("\n    unit = {typed:?},\n")),
                "{typed:?}:\n{library}"
            );
        }
    }

    #[test]
    fn a_module_name_cargo_refuses_is_refused_in_words_and_nothing_is_generated() {
        for (module, why) in [
            ("", "needs a module name"),
            (" \t\n", "needs a module name"),
            ("1st orders", "cannot begin with a digit"),
            ("2024", "cannot begin with a digit"),
            (" -- 9 lives", "cannot begin with a digit"),
            ("\u{65e5}\u{672c}", "it holds none"),
            ("\"__\"", "it holds none"),
            ("FN", "is a Rust keyword"),
            (" self ", "is a Rust keyword"),
            ("self", "is a Rust keyword"),
            ("Test", "test library"),
            ("con", "for a device"),
            ("LPT9", "for a device"),
        ] {
            let Err(refused) = unit(&named("Orders"), &origin("orders.bpmn", module)) else {
                panic!("{module:?} should be refused");
            };
            assert!(refused.contains(why), "{module:?}: {refused}");
            assert_eq!(refusal(module).as_deref(), Some(refused.as_str()));
        }
        assert!(
            refusal("1st").is_some_and(|said| said.contains("\"1st\" makes the crate \"1st\"")),
            "the refusal names the module and its crate"
        );
        for module in [
            "orders-flow",
            "Order flow",
            "orders\"flow",
            "a\nb",
            "Ordrar fl\u{f6}de",
            " orders",
            "\"orders\"",
            "_orders",
            "gen",
            "union",
            "std",
            "com0",
            "conin",
            "tests",
        ] {
            assert_eq!(refusal(module), None, "{module:?}");
            assert!(unit(&named("Orders"), &origin("orders.bpmn", module)).is_ok());
        }
    }

    #[test]
    fn a_crate_is_named_by_the_modules_letters_and_digits_one_hyphen_between_runs() {
        for (module, crate_named) in [
            ("Order \"flow\"", "order-flow"),
            ("orders-flow", "orders-flow"),
            ("  Orders -- flow__v2  ", "orders-flow-v2"),
            ("ORDERS", "orders"),
            ("Ordrar fl\u{f6}de", "ordrar-fl-de"),
            ("orders\r\n", "orders"),
            ("\"__\"", ""),
            ("2024 orders", "2024-orders"),
        ] {
            assert_eq!(crate_name(module), crate_named, "{module:?}");
            assert_eq!(library_name(module), crate_named.replace('-', "_"));
        }
        // The module entry names the library as the crate is named.
        let generated = unit(&named("Orders"), &origin("orders.bpmn", "Order \"flow\""));
        let generated = generated.expect("the unit should be generated");
        let package = "\nname = \"order-flow\"\n";
        assert!(generated.cargo.contains(package), "{}", generated.cargo);
        let entry = "\nlibrary_path = \"order_flow\"\n";
        assert!(generated.module.contains(entry), "{}", generated.module);
    }

    /// `path` as the file system resolves it, so two spellings of one
    /// folder compare equal.
    fn resolved(path: &Path) -> PathBuf {
        path.canonicalize()
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The estate's root, the nearest folder above this crate whose
    /// `Cargo.toml` declares the workspace, and that manifest, read.
    fn estate_root() -> (PathBuf, toml::Table) {
        Path::new(PROCESS)
            .ancestors()
            .skip(1)
            .find_map(|folder| {
                let text = std::fs::read_to_string(folder.join("Cargo.toml")).ok()?;
                let manifest: toml::Table = text.parse().ok()?;
                manifest
                    .contains_key("workspace")
                    .then(|| (folder.to_path_buf(), manifest))
            })
            .expect("the estate's root should stand above the process capability")
    }

    /// Open problem 248: the crate named `xmip-core-process` by its git URL
    /// on `main`, which does not resolve, since that manifest inherits from
    /// a root its repository alone does not hold. It names the folder the
    /// estate's workspace resolves the package to, by path alone.
    #[test]
    fn the_crate_takes_the_process_capability_by_path_where_the_estate_resolves_it() {
        let made = unit(&named("Orders"), &origin("orders.bpmn", "orders"))
            .expect("the unit should be generated");
        let cargo = parsed(&made.cargo, "orders");
        let process = &cargo["dependencies"]["process"];
        let mut keys: Vec<&str> = process
            .as_table()
            .expect("the dependency should be a table")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["package", "path"], "{}", made.cargo);
        assert_eq!(process["package"].as_str(), Some("xmip-core-process"));
        let path = Path::new(process["path"].as_str().unwrap_or_default());
        let text = std::fs::read_to_string(path.join("Cargo.toml")).unwrap_or_default();
        let manifest = parsed(&text, "the folder's manifest");
        assert_eq!(
            manifest["package"]["name"].as_str(),
            Some("xmip-core-process")
        );

        let (root, workspace) = estate_root();
        let entries = workspace["workspace"]["dependencies"]
            .as_table()
            .expect("the root should hold [workspace.dependencies]");
        let mounted: Vec<PathBuf> = entries
            .iter()
            .filter(|(key, entry)| {
                let package = entry.get("package").and_then(toml::Value::as_str);
                package.unwrap_or(key.as_str()) == "xmip-core-process"
            })
            .filter_map(|(_, entry)| entry.get("path")?.as_str())
            .map(|at| resolved(&root.join(at)))
            .collect();
        assert!(!mounted.is_empty(), "no xmip-core-process in the root");
        assert!(
            mounted.iter().all(|at| *at == resolved(path)),
            "{mounted:?}, generated {}",
            path.display()
        );
    }

    /// Cargo reads the generated crate where a developer keeps it, outside
    /// the estate, and resolves `xmip-core-process` to the estate's working
    /// tree, never to a git source: offline, from what the estate's own
    /// build fetched, building nothing.
    #[test]
    fn cargo_resolves_the_generated_crate_outside_the_estate() {
        let folder = file::temporary::Folder::new("work-process-unit");
        let made = unit(&named("Orders"), &origin("orders.bpmn", "orders"))
            .expect("the unit should be generated");
        let manifest = folder.join("Cargo.toml");
        std::fs::create_dir(folder.join("src")).expect("the crate's src should be made");
        std::fs::write(&manifest, &made.cargo).expect("the crate's Cargo.toml should be written");
        std::fs::write(folder.join("src/lib.rs"), &made.library)
            .expect("the crate's src/lib.rs should be written");

        // The cargo running this test, so the toolchain is the estate's.
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let ran = std::process::Command::new(cargo)
            .args(["metadata", "--offline", "--format-version", "1"])
            .arg("--manifest-path")
            .arg(&manifest)
            .current_dir(&folder)
            .output()
            .expect("cargo should run");
        assert!(
            ran.status.success(),
            "cargo metadata: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let said = String::from_utf8_lossy(&ran.stdout);
        // Every id naming the package, from its opening quote: a path
        // source's, and no package at all from a git source.
        let ids: Vec<&str> = said
            .match_indices("#xmip-core-process@")
            .map(|(at, _)| said[..at].rsplit('"').next().unwrap_or_default())
            .collect();
        assert!(!ids.is_empty(), "{said}");
        assert!(
            ids.iter().all(|id| id.starts_with("path+file://")),
            "{ids:?}"
        );
        // No crate of Xmip's own, each named as this one is; a fork may stand
        // beside them (ADR-0066, amendment 2026-12-29).
        let own = env!("CARGO_PKG_REPOSITORY")
            .strip_suffix("-core-process")
            .expect("the crate's repository should be named as the crate is");
        assert!(
            !said.contains(&format!("\"git+{own}")),
            "a git source: {said}"
        );
    }
}

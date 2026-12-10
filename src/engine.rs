//! CalcpadCE calculation engine: discovery and process boundary.
//!
//! The engine is the official Calcpad command line program. Release builds ship
//! it inside the application (`<program folder>/engine/`), self-contained, so no
//! .NET runtime and no configuration are needed. Worksheets are written to a
//! private temporary directory, converted, and the result handed back.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(60);

/// Where the engine was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `CALCPAD_CLI` environment variable (developer override).
    Environment,
    /// Engine file chosen in Settings (advanced option, must be switched on).
    External,
    /// Shipped with this application.
    Bundled,
    /// Engine built next to the sources (debug builds only).
    Development,
    /// Found on the system (PATH, installed copies, local builds).
    System,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Environment => "$CALCPAD_CLI",
            Source::External => "External",
            Source::Bundled => "Bundled",
            Source::Development => "Development build",
            Source::System => "System",
        }
    }
}

/// A runnable engine command (program + leading arguments).
#[derive(Debug, Clone, PartialEq)]
pub struct Engine {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub description: String,
    pub source: Source,
}

impl Engine {
    fn dll(path: PathBuf, source: Source) -> Self {
        Engine {
            program: PathBuf::from("dotnet"),
            args: vec![path.display().to_string()],
            description: format!("{}: {}", source.label(), path.display()),
            source,
        }
    }

    fn binary(path: PathBuf, source: Source) -> Self {
        Engine { description: format!("{}: {}", source.label(), path.display()), program: path, args: vec![], source }
    }

    /// The engine file itself (`Cli`, `Cli.exe` or `Cli.dll`).
    pub fn file(&self) -> PathBuf {
        self.args.first().map(PathBuf::from).unwrap_or_else(|| self.program.clone())
    }

    /// Version from the `VERSION` file written by the release build (bundled engines).
    pub fn bundled_version(&self) -> Option<EngineVersion> {
        let text = std::fs::read_to_string(self.home_dir()?.join("VERSION")).ok()?;
        EngineVersion::parse(&text)
    }

    /// Ask the engine itself (`Cli --version`); `None` for engines without it.
    pub fn reported_version(&self) -> Option<String> {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        hide_console(&mut cmd);
        let mut child = cmd.spawn().ok()?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let mut out = String::new();
        io::Read::read_to_string(child.stdout.as_mut()?, &mut out).ok()?;
        let line = out.lines().next()?.trim().to_string();
        line.starts_with("CalcpadCE").then_some(line)
    }

    /// Short human-readable version text for the GUI ("8.0.0-beta4 (f6f3acb)").
    pub fn version_text(&self) -> String {
        match self.bundled_version() {
            Some(v) => v.short(),
            None => "unknown version".into(),
        }
    }

    /// Directory of the engine files (used as working directory).
    pub fn home_dir(&self) -> Option<PathBuf> {
        let target = self.args.first().map(PathBuf::from).unwrap_or_else(|| self.program.clone());
        target.parent().filter(|p| p.is_dir()).map(Path::to_path_buf)
    }
}

pub const NOT_FOUND_HINT: &str = "CalcpadCE calculation engine not found.

Release packages of this program include the engine. For a development build,
run scripts/build-engine.sh in the source folder, or build it from source:
  git clone https://github.com/imartincei/CalcpadCE.git
  cd CalcpadCE
  dotnet publish -c Release Calcpad.Cli -o ~/.local/share/CalcpadCE

Then either restart this program, set the environment variable
  CALCPAD_CLI=$HOME/.local/share/CalcpadCE/Cli.dll
or choose the engine file in Settings.";

fn is_executable(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Contents of the bundled engine's `VERSION` file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EngineVersion {
    pub version: String,
    pub commit: String,
    pub rid: String,
    pub dotnet_runtime: String,
}

impl EngineVersion {
    pub fn parse(text: &str) -> Option<Self> {
        let mut v = EngineVersion::default();
        for line in text.lines() {
            let Some((k, val)) = line.split_once('=') else { continue };
            let val = val.trim().to_string();
            match k.trim() {
                "version" => v.version = val,
                "commit" => v.commit = val,
                "rid" => v.rid = val,
                "dotnet_runtime" => v.dotnet_runtime = val,
                _ => {}
            }
        }
        (!v.version.is_empty()).then_some(v)
    }

    pub fn short(&self) -> String {
        let commit: String = self.commit.chars().take(7).collect();
        if commit.is_empty() {
            self.version.clone()
        } else {
            format!("{} ({commit})", self.version)
        }
    }
}

fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn from_path(p: &Path, source: Source) -> Option<Engine> {
    let is_dll = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"));
    if is_dll && p.is_file() {
        return Some(Engine::dll(p.to_path_buf(), source));
    }
    if !is_dll && is_executable(p) {
        return Some(Engine::binary(p.to_path_buf(), source));
    }
    None
}

/// File name of the self-contained engine executable.
pub const ENGINE_EXE: &str = if cfg!(windows) { "Cli.exe" } else { "Cli" };

/// .NET runtime identifier of this platform (engine build folder name).
pub const RID: &str = if cfg!(all(windows, target_arch = "aarch64")) {
    "win-arm64"
} else if cfg!(windows) {
    "win-x64"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "osx-arm64"
} else if cfg!(target_os = "macos") {
    "osx-x64"
} else if cfg!(target_arch = "aarch64") {
    "linux-arm64"
} else {
    "linux-x64"
};

/// Places where an engine shipped with the application can be.
pub fn bundled_candidates() -> Vec<(PathBuf, Source)> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(Path::to_path_buf)) {
        // Release layout: <program folder>/engine/Cli
        out.push((dir.join("engine").join(ENGINE_EXE), Source::Bundled));
        // Unix layout with the program in bin/: <prefix>/lib/calcpadeng/engine/Cli
        // (<prefix>/lib/calcpadce-gui/engine/Cli for releases before 5.5)
        if let Some(prefix) = dir.parent() {
            out.push((prefix.join("lib").join("calcpadeng").join("engine").join(ENGINE_EXE), Source::Bundled));
            out.push((prefix.join("lib").join("calcpadce-gui").join("engine").join(ENGINE_EXE), Source::Bundled));
        }
    }
    // Developers: engine built by scripts/build-engine.sh next to the sources.
    #[cfg(debug_assertions)]
    out.push((Path::new(env!("CARGO_MANIFEST_DIR")).join("build").join("engine").join(RID).join(ENGINE_EXE), Source::Development));
    out
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        vec![".exe".into(), ".cmd".into(), ".bat".into(), String::new()]
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path).find_map(|dir| {
        exts.iter().map(|e| dir.join(format!("{name}{e}"))).find(|c| is_executable(c))
    })
}

/// Find the engine.
///
/// Order: `$CALCPAD_CLI` (developer override) → the external engine chosen in
/// Settings (only when that advanced option is switched on, i.e. `external` is
/// `Some`) → the engine bundled with the application → system installations
/// (PATH, installed copies, local source builds).
pub fn discover(external: Option<&str>) -> Result<Engine, String> {
    if let Some(env) = std::env::var_os("CALCPAD_CLI") {
        let p = expand_home(&env.to_string_lossy());
        if let Some(e) = from_path(&p, Source::Environment) {
            return Ok(e);
        }
    }
    let mut external_missing = None;
    if let Some(c) = external.map(str::trim).filter(|c| !c.is_empty()) {
        let p = expand_home(c);
        match from_path(&p, Source::External) {
            Some(e) => return Ok(e),
            None => external_missing = Some(p),
        }
    }
    for (p, source) in bundled_candidates() {
        if let Some(mut e) = from_path(&p, source) {
            if let Some(missing) = &external_missing {
                e.description = format!("{} (external engine {} not found)", e.description, missing.display());
            }
            return Ok(e);
        }
    }
    for cmd in ["CalcpadCli", "calcpad-cli", "calcpadcli"] {
        if let Some(p) = which(cmd) {
            return Ok(Engine::binary(p, Source::System));
        }
    }
    let home = dirs::home_dir().unwrap_or_default();
    let mut dlls: Vec<PathBuf> = vec![
        "/usr/share/CalcpadCE/Cli.dll".into(),
        "/usr/lib/calcpadce/Cli.dll".into(),
        "/opt/CalcpadCE/Cli.dll".into(),
        home.join(".local/share/CalcpadCE/Cli.dll"),
    ];
    if let Some(local) = dirs::data_local_dir() {
        dlls.push(local.join("CalcpadCE").join("Cli.dll"));
        dlls.push(local.join("CalcpadCE").join("Cli.exe"));
    }
    if cfg!(windows) {
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            dlls.push(PathBuf::from(&pf).join("CalcpadCE").join("Cli.exe"));
            dlls.push(PathBuf::from(&pf).join("CalcpadCE").join("Cli.dll"));
        }
    }
    for d in dlls {
        if let Some(e) = from_path(&d, Source::System) {
            return Ok(e);
        }
    }
    let local = home.join("CalcpadCE/Calcpad.Cli/bin");
    for cfg in ["Release", "Debug"] {
        for tfm in ["net10.0", "net9.0", "net8.0"] {
            for name in ["Cli.dll", "Calcpad.Cli.dll"] {
                let p = local.join(cfg).join(tfm).join(name);
                if p.is_file() {
                    return Ok(Engine::dll(p, Source::System));
                }
            }
        }
    }
    Err(NOT_FOUND_HINT.to_string())
}

fn expand_home(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest);
        }
    }
    PathBuf::from(s)
}

/// Output formats supported by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Html,
    Pdf,
    Docx,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Pdf => "pdf",
            Format::Docx => "docx",
        }
    }
}

#[derive(Debug)]
pub enum RunError {
    NotFound(String),
    Io(String),
    Failed { code: Option<i32>, message: String },
    Timeout,
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::NotFound(h) => write!(f, "{h}"),
            RunError::Io(e) => write!(f, "{e}"),
            RunError::Failed { code, message } => {
                if message.is_empty() {
                    write!(f, "Engine exit code {}", code.map_or("?".into(), |c| c.to_string()))
                } else {
                    write!(f, "{message}")
                }
            }
            RunError::Timeout => write!(f, "Calculation timed out ({}s).", TIMEOUT.as_secs()),
        }
    }
}

/// Successful engine output. The temporary directory is removed on drop.
pub struct Output {
    pub path: PathBuf,
    _dir: tempfile::TempDir,
}

impl Output {
    pub fn read_string(&self) -> io::Result<String> {
        let bytes = std::fs::read(&self.path)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Run the engine on `source`. `body_only` requests an HTML fragment (preview).
pub fn run(engine: &Engine, source: &str, format: Format, body_only: bool) -> Result<Output, RunError> {
    run_in(engine, source, format, body_only, None)
}

static RELATIVE_RESOURCE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"(?mi)^\s*#(include|read|write|append)\b|\b(src|href)\s*=\s*["']?[^"'\s>:]+[^:]*?["'\s>]"#).unwrap()
});

/// Does the worksheet refer to files by (possibly relative) path: modules
/// (`#include`), data files (`#read/#write/#append`) or images?
pub fn uses_relative_files(source: &str) -> bool {
    RELATIVE_RESOURCE.is_match(source)
}

/// A hidden input file next to the worksheet; removed when dropped.
struct SideInput(PathBuf);
impl Drop for SideInput {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Run the engine. The engine resolves relative paths (`#include`, `#read`,
/// images) against the folder of its input file, so when the worksheet uses
/// such paths and `base_dir` (the worksheet's folder) is given, the input is
/// written there as a hidden temporary file (removed right after the run).
pub fn run_in(engine: &Engine, source: &str, format: Format, body_only: bool, base_dir: Option<&Path>) -> Result<Output, RunError> {
    run_with(engine, source, format, body_only, base_dir, &[])
}

/// [`run_in`] with global input variables: `(name, expression)` pairs in
/// dependency order. The engine evaluates them with its own parser before the
/// first worksheet line (see `ExpressionParser.GlobalDefinitions` in the
/// engine); they are passed in a file named by `CALCPAD_GLOBALS`.
pub fn run_with(
    engine: &Engine,
    source: &str,
    format: Format,
    body_only: bool,
    base_dir: Option<&Path>,
    globals: &[(String, String)],
) -> Result<Output, RunError> {
    let dir = tempfile::Builder::new()
        .prefix("calcpad-gui-")
        .tempdir()
        .map_err(|e| RunError::Io(format!("Cannot create temporary folder: {e}")))?;
    let output = dir.path().join(format!("worksheet.{}", format.ext()));
    let mut side: Option<SideInput> = None;
    if let Some(base) = base_dir.filter(|b| b.is_dir() && uses_relative_files(source)) {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = base.join(format!(".~calcpad-gui-{}-{n}.cpd", std::process::id()));
        if std::fs::write(&p, source).is_ok() {
            side = Some(SideInput(p));
        }
    }
    let input = match &side {
        Some(s) => s.0.clone(),
        None => {
            let p = dir.path().join("worksheet.cpd");
            std::fs::write(&p, source).map_err(|e| RunError::Io(format!("Cannot create temp file: {e}")))?;
            p
        }
    };

    let mut cmd = Command::new(&engine.program);
    cmd.args(&engine.args).arg(&input).arg(&output).arg("-s");
    if body_only && format == Format::Html {
        cmd.arg("-b");
    }
    if let Some(home) = engine.home_dir() {
        cmd.current_dir(home);
    }
    if !globals.is_empty() {
        let file = dir.path().join("globals.txt");
        let text: String = globals.iter().map(|(n, e)| format!("{n} = {}\n", e.replace(['\n', '\r'], " "))).collect();
        std::fs::write(&file, text).map_err(|e| RunError::Io(format!("Cannot write the global variables: {e}")))?;
        cmd.env("CALCPAD_GLOBALS", &file);
    } else {
        cmd.env_remove("CALCPAD_GLOBALS");
    }
    cmd.env("DOTNET_CLI_UI_LANGUAGE", "en")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| RunError::Io(format!("Cannot start {}: {e}", engine.program.display())))?;

    // Drain pipes on threads so a chatty engine never blocks.
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = so.as_mut() {
            let _ = io::Read::read_to_string(p, &mut s);
        }
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = se.as_mut() {
            let _ = io::Read::read_to_string(p, &mut s);
        }
        s
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() > TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(RunError::Timeout);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(RunError::Io(e.to_string())),
        }
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    if !status.success() || !output.is_file() {
        let msg = format!("{}\n{}", stderr.trim(), stdout.trim()).trim().to_string();
        return Err(RunError::Failed { code: status.code(), message: msg });
    }
    Ok(Output { path: output, _dir: dir })
}

/// One `--doctor` calculation check: worksheet and a text the report must contain.
pub const DOCTOR_CHECKS: &[(&str, &str, &[&str])] = &[
    ("Simple calculation", "x = 6\ny = 7\nz = x*y\n", &["42"]),
    ("Units", "U = 230 V\nR = 47 Ω\nI = U / R\n", &["4.894", "<i>A</i>"]),
    ("Plot", "$Plot{sin(x) @ x = 0 : 6}\n", &["data:image/"]),
];

/// Diagnostics for `--doctor`: which engine is used, its version, and whether
/// simple, unit and plot calculations work. Returns the process exit code.
pub fn doctor(external: Option<&str>, settings_path: &Path) -> i32 {
    println!("CalcpadEng - Doctor");
    println!("{}", "=".repeat(40));
    println!("GUI version:        {}", crate::data::APP_VERSION);
    println!("Platform:           {} {} ({RID})", std::env::consts::OS, std::env::consts::ARCH);
    println!("Settings:           {}", settings_path.display());
    let engine = match discover(external) {
        Ok(e) => e,
        Err(hint) => {
            println!("Engine:             NOT FOUND");
            println!();
            println!("{hint}");
            return 1;
        }
    };
    println!("Engine source:      {}", engine.source.label());
    println!("Engine path:        {}", engine.file().display());
    if let Some(v) = engine.bundled_version() {
        println!("Engine build:       {} commit {} ({}, .NET runtime {})", v.version, v.commit, v.rid, v.dotnet_runtime);
    }
    match engine.reported_version() {
        Some(v) => println!("Engine reports:     {v}"),
        None => println!("Engine reports:     (no --version support)"),
    }
    let mut failed = 0;
    for (name, code, expect) in DOCTOR_CHECKS {
        let t = Instant::now();
        let source = crate::calc::engine_source(code, 3);
        let result = run(&engine, &source, Format::Html, true).map_err(|e| e.to_string()).and_then(|out| {
            let html = out.read_string().map_err(|e| e.to_string())?;
            match expect.iter().find(|x| !html.contains(*x)) {
                None if !html.contains("class=\"err\"") => Ok(()),
                None => Err("engine reported an error".to_string()),
                Some(missing) => Err(format!("'{missing}' not found in {} bytes of output", html.len())),
            }
        });
        let label = format!("{name}:");
        match result {
            Ok(()) => println!("{label:<20}OK ({} ms)", t.elapsed().as_millis()),
            Err(e) => {
                failed += 1;
                println!("{label:<20}FAILED: {}", e.chars().take(300).collect::<String>());
            }
        }
    }
    println!("Result:             {}", if failed == 0 { "all checks passed" } else { "SOME CHECKS FAILED" });
    i32::from(failed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_file() {
        let v = EngineVersion::parse(
            "name=CalcpadCE CLI\nversion=8.0.0-beta4\ncommit=f6f3acb3125b2d6ce7cf6e4ebb7f417426c50a94\nrid=linux-x64\ndotnet_runtime=10.0.14\n",
        )
        .unwrap();
        assert_eq!(v.version, "8.0.0-beta4");
        assert_eq!(v.rid, "linux-x64");
        assert_eq!(v.short(), "8.0.0-beta4 (f6f3acb)");
        assert!(EngineVersion::parse("garbage").is_none());
    }

    #[test]
    fn missing_external_engine_falls_back() {
        if std::env::var_os("CALCPAD_CLI").is_some() {
            return;
        }
        // Without an engine anywhere this is an error; with a bundled or development
        // engine present it must be used instead of the missing external file.
        if let Ok(e) = discover(Some("/nonexistent/calcpad/Cli.dll")) {
            assert_ne!(e.source, Source::External);
        }
    }
}

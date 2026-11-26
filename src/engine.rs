//! CalcpadCE calculation engine: discovery and process boundary.
//!
//! The engine is the official Calcpad command line program. Worksheets are written
//! to a private temporary directory, converted, and the result handed back.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(60);

/// A runnable engine command (program + leading arguments).
#[derive(Debug, Clone, PartialEq)]
pub struct Engine {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub description: String,
}

impl Engine {
    fn dll(path: PathBuf, origin: &str) -> Self {
        Engine {
            program: PathBuf::from("dotnet"),
            args: vec![path.display().to_string()],
            description: format!("{origin}: {}", path.display()),
        }
    }

    fn binary(path: PathBuf, origin: &str) -> Self {
        Engine { program: path.clone(), args: vec![], description: format!("{origin}: {}", path.display()) }
    }

    /// Directory of the engine files (used as working directory).
    pub fn home_dir(&self) -> Option<PathBuf> {
        let target = self.args.first().map(PathBuf::from).unwrap_or_else(|| self.program.clone());
        target.parent().filter(|p| p.is_dir()).map(Path::to_path_buf)
    }
}

pub const NOT_FOUND_HINT: &str = "CalcpadCE command line engine not found.

Build it from source:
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

fn from_path(p: &Path, origin: &str) -> Option<Engine> {
    let is_dll = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"));
    if is_dll && p.is_file() {
        return Some(Engine::dll(p.to_path_buf(), origin));
    }
    if !is_dll && is_executable(p) {
        return Some(Engine::binary(p.to_path_buf(), origin));
    }
    None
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

/// Find the engine. Order: explicit setting, `$CALCPAD_CLI`, `PATH`, installed
/// locations, local source builds (same order as the previous GUI plus the
/// explicit setting and Windows locations).
pub fn discover(configured: Option<&str>) -> Result<Engine, String> {
    if let Some(c) = configured.map(str::trim).filter(|c| !c.is_empty()) {
        let p = expand_home(c);
        if let Some(e) = from_path(&p, "Configured") {
            return Ok(e);
        }
    }
    if let Some(env) = std::env::var_os("CALCPAD_CLI") {
        let p = expand_home(&env.to_string_lossy());
        if let Some(e) = from_path(&p, "$CALCPAD_CLI") {
            return Ok(e);
        }
    }
    for cmd in ["CalcpadCli", "calcpad-cli", "calcpadcli"] {
        if let Some(p) = which(cmd) {
            return Ok(Engine::binary(p, "PATH"));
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
        if let Some(e) = from_path(&d, "Installed") {
            return Ok(e);
        }
    }
    let local = home.join("CalcpadCE/Calcpad.Cli/bin");
    for cfg in ["Release", "Debug"] {
        for tfm in ["net10.0", "net9.0", "net8.0"] {
            for name in ["Cli.dll", "Calcpad.Cli.dll"] {
                let p = local.join(cfg).join(tfm).join(name);
                if p.is_file() {
                    return Ok(Engine::dll(p, "Local build"));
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
    let dir = tempfile::Builder::new()
        .prefix("calcpad-gui-")
        .tempdir()
        .map_err(|e| RunError::Io(format!("Cannot create temporary folder: {e}")))?;
    let input = dir.path().join("worksheet.cpd");
    let output = dir.path().join(format!("worksheet.{}", format.ext()));
    std::fs::write(&input, source).map_err(|e| RunError::Io(format!("Cannot create temp file: {e}")))?;

    let mut cmd = Command::new(&engine.program);
    cmd.args(&engine.args).arg(&input).arg(&output).arg("-s");
    if body_only && format == Format::Html {
        cmd.arg("-b");
    }
    if let Some(home) = engine.home_dir() {
        cmd.current_dir(home);
    }
    cmd.env("DOTNET_CLI_UI_LANGUAGE", "en")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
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

/// Diagnostics for `--doctor`.
pub fn doctor(configured: Option<&str>, settings_path: &Path) -> i32 {
    println!("CalcpadCE GUI (Rust) - Doctor");
    println!("{}", "=".repeat(35));
    println!("Version:       {}", crate::data::APP_VERSION);
    println!("Platform:      {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("Config:        {}", settings_path.display());
    let engine = match discover(configured) {
        Ok(e) => e,
        Err(hint) => {
            println!("CLI:           NOT FOUND");
            println!();
            println!("{hint}");
            return 1;
        }
    };
    println!("CLI:           OK  {}", engine.description);
    let t = Instant::now();
    match run(&engine, "x = 6\ny = 7\nz = x*y\n", Format::Html, true) {
        Ok(out) => {
            let body = out.read_string().unwrap_or_default();
            if body.contains("42") {
                println!("Roundtrip:     OK (6 * 7 = 42 found in output, {} ms)", t.elapsed().as_millis());
            } else {
                println!("Roundtrip:     UNCLEAR (no '42' in {} bytes)", body.len());
            }
            0
        }
        Err(RunError::Timeout) => {
            println!("Roundtrip:     TIMEOUT ({}s)", TIMEOUT.as_secs());
            1
        }
        Err(e) => {
            println!("Roundtrip:     FAILED: {}", e.to_string().chars().take(300).collect::<String>());
            1
        }
    }
}

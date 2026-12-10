//! Symbolic algebra directives: `#solve <equation> for <x>`, `#simplify`,
//! `#expand`, `#factor`. They are handled by a separate service (SymPy,
//! `symbolic/calcpad_symbolic.py`) and never by the numerical engine: before
//! a worksheet is calculated, each directive line is replaced by a comment
//! line that shows the formatted result. The numerical environment is not
//! touched (no variable is defined or changed), and every identifier is a
//! plain symbol (no values are substituted).
//!
//! Algebra blocks (`#algebra` … `#end algebra`) hold labelled equations
//! (`eq1: U = R*I`) and steps that refer to them (`eq3: #solve eq1 for I`,
//! `eq4: #substitute eq3 into eq2`, `#simplify eq4`). The whole block is
//! sent to the service at once; each line becomes a report comment line.

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
pub struct Item {
    /// Valid CalcPad syntax, e.g. `R = U/I`.
    pub calcpad: String,
    /// Formatted like the engine's report (fractions, roots).
    pub html: String,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
pub struct SymResult {
    pub ok: bool,
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default)]
    pub display: String,
    #[serde(default)]
    pub conditions: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// Label of an algebra block line (`eq1`), empty otherwise.
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct BlockAnswer {
    #[serde(default)]
    lines: Vec<SymResult>,
}

static BLOCK_START: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)^\s*#algebra\s*$").unwrap());
static BLOCK_END: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)^\s*#end\s+algebra\s*$").unwrap());
static LABEL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*([\p{L}_][\p{L}\p{N}_]*)\s*:").unwrap());

pub fn is_block_start(line: &str) -> bool {
    BLOCK_START.is_match(line)
}
pub fn is_block_end(line: &str) -> bool {
    BLOCK_END.is_match(line)
}

/// A worksheet's algebra blocks: (index of `#algebra`, index of `#end algebra`
/// or None when the block is not closed, the lines between).
pub fn blocks(lines: &[&str]) -> Vec<(usize, Option<usize>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if is_block_start(lines[i]) {
            let end = (i + 1..lines.len()).find(|&j| is_block_end(lines[j]) || is_block_start(lines[j]));
            match end {
                Some(j) if is_block_end(lines[j]) => {
                    out.push((i, Some(j)));
                    i = j + 1;
                }
                Some(j) => {
                    out.push((i, None));
                    i = j;
                }
                None => {
                    out.push((i, None));
                    i = lines.len();
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Labels used in the block that contains (or ends just before) `line`, and
/// the next free `eqN` label.
pub fn next_label(text: &str, block_start: usize) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut used = std::collections::HashSet::new();
    for l in lines.iter().skip(block_start + 1) {
        if is_block_end(l) || is_block_start(l) {
            break;
        }
        if let Some(c) = LABEL.captures(l) {
            used.insert(c[1].to_string());
        }
    }
    (1..).map(|n| format!("eq{n}")).find(|l| !used.contains(l)).unwrap()
}

/// Insert a formula into the algebra block at/around `cursor_line` (0-based),
/// or append a new block after it. Returns the new text and the line it went to.
pub fn insert_into_block(text: &str, cursor_line: usize, formula: &str) -> (String, usize) {
    let lines: Vec<&str> = text.split('\n').collect();
    let bl = blocks(&lines);
    let at = cursor_line.min(lines.len().saturating_sub(1));
    // The block holding the cursor, else the last block above it.
    let target = bl.iter().find(|(s, e)| *s <= at && e.map_or(true, |e| at <= e)).or_else(|| bl.iter().rev().find(|(s, _)| *s <= at)).copied();
    let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    match target {
        Some((start, end)) => {
            let label = next_label(text, start);
            let pos = end.unwrap_or(lines.len());
            out.insert(pos, format!("{label}: {formula}"));
            (out.join("\n"), pos)
        }
        None => {
            let pos = if text.is_empty() { 0 } else { at + 1 };
            let block = ["#algebra".to_string(), format!("eq1: {formula}"), "#end algebra".to_string()];
            for (k, l) in block.into_iter().enumerate() {
                out.insert(pos + k, l);
            }
            if text.is_empty() {
                out.pop();
            }
            (out.join("\n"), pos + 1)
        }
    }
}

static DIRECTIVE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)^\s*#(solve|simplify|expand|factor)\b").unwrap());

/// Is this worksheet line a symbolic directive?
pub fn is_directive(line: &str) -> bool {
    DIRECTIVE.is_match(line)
}

pub const MISSING_SYMPY: &str = "Symbolic algebra needs Python 3 with SymPy. On Linux Mint: sudo apt install python3-sympy";

/// The service script: `$CALCPAD_SYMBOLIC`, next to the program, in the
/// Unix layout `<prefix>/lib/calcpadeng/symbolic/`, or (development) in
/// the source tree.
pub fn service_script() -> Option<PathBuf> {
    let name = "calcpad_symbolic.py";
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("CALCPAD_SYMBOLIC") {
        c.push(PathBuf::from(p));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(PathBuf::from)) {
        c.push(dir.join("symbolic").join(name));
        if let Some(prefix) = dir.parent() {
            c.push(prefix.join("lib").join("calcpadeng").join("symbolic").join(name));
            c.push(prefix.join("lib").join("calcpadce-gui").join("symbolic").join(name));
        }
    }
    c.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("symbolic").join(name));
    c.into_iter().find(|p| p.is_file())
}

fn python() -> String {
    std::env::var("CALCPAD_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python".into() } else { "python3".into() })
}

/// Run the service for these directive lines (in one process).
pub fn run(lines: &[String]) -> Vec<SymResult> {
    let req: Vec<serde_json::Value> = lines.iter().map(|l| serde_json::json!({ "line": l })).collect();
    match call(&req, lines.len()) {
        Ok(v) => v.into_iter().map(|x| serde_json::from_value(x).unwrap_or_default()).collect(),
        Err(msg) => lines.iter().map(|_| SymResult { ok: false, error: Some(msg.clone()), ..Default::default() }).collect(),
    }
}

/// Send requests to the service; one answer per request.
fn call(req: &[serde_json::Value], work: usize) -> Result<Vec<serde_json::Value>, String> {
    let lines = vec![(); work.max(1)];
    let fail = |msg: String| Err(msg);
    let Some(script) = service_script() else { return fail("The symbolic algebra service is missing from this installation.".into()) };
    let mut cmd = Command::new(python());
    cmd.arg("-I").arg(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // -I ignores PYTHONPATH; extra module folders come in through sys.path below.
    let mut extra: Vec<PathBuf> = std::env::var_os("CALCPAD_SYMPY_PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build").join("pyvendor");
    if cfg!(debug_assertions) && dev.is_dir() {
        extra.push(dev);
    }
    if !extra.is_empty() {
        cmd = Command::new(python());
        let paths: Vec<String> = extra.iter().map(|p| p.display().to_string()).collect();
        let boot = format!(
            "import sys,runpy; sys.path[0:0]={paths:?}; sys.argv=[{s:?}]; runpy.run_path({s:?}, run_name='__main__')",
            s = script.display().to_string()
        );
        cmd.arg("-I").arg("-c").arg(boot).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("Cannot start Python for symbolic algebra ({e}). {MISSING_SYMPY}")),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(serde_json::to_string(&req).unwrap_or_default().as_bytes());
    } // stdin closes here
    // Read the answers while the service runs (a full pipe would block it).
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(p) = so.as_mut() {
            let _ = std::io::Read::read_to_end(p, &mut v);
        }
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(p) = se.as_mut() {
            let _ = std::io::Read::read_to_end(p, &mut v);
        }
        v
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            // About 15 s per line at most (the service stops each one after 15 s).
            Ok(None) if start.elapsed() > Duration::from_secs((30 + 16 * lines.len() as u64).min(1800)) => {
                let _ = child.kill();
                let _ = child.wait();
                return fail("The symbolic calculation took too long and was stopped.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return fail(e.to_string()),
        }
    }
    let out = std::process::Output { status: child.wait().unwrap_or_default(), stdout: t_out.join().unwrap_or_default(), stderr: t_err.join().unwrap_or_default() };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("No module named 'sympy'") || stderr.contains("No module named 'mpmath'") {
        return fail(MISSING_SYMPY.into());
    }
    match serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) {
        Ok(r) if r.len() == req.len() => Ok(r),
        _ => fail(format!("The symbolic service failed: {}", stderr.lines().last().unwrap_or("no answer"))),
    }
}

static CACHE: LazyLock<Mutex<HashMap<String, SymResult>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static BLOCK_CACHE: LazyLock<Mutex<HashMap<String, Vec<SymResult>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static RENDER_CACHE: LazyLock<Mutex<HashMap<String, SymResult>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn env_problem(r: &SymResult) -> bool {
    r.error.as_deref().is_some_and(|e| e.contains("SymPy") || e.contains("service") || e.contains("Python") || e.contains("too long"))
}

/// Results of algebra blocks (each a list of lines), from cache or service.
pub fn evaluate_blocks(blocks: &[Vec<String>]) -> Vec<Vec<SymResult>> {
    let key = |b: &Vec<String>| b.join("\n");
    let missing: Vec<&Vec<String>> = {
        let cache = BLOCK_CACHE.lock().unwrap();
        blocks.iter().filter(|b| !cache.contains_key(&key(b))).collect()
    };
    let mut fresh: HashMap<String, Vec<SymResult>> = HashMap::new();
    if !missing.is_empty() {
        let req: Vec<serde_json::Value> = missing.iter().map(|b| serde_json::json!({ "block": b })).collect();
        let work = missing.iter().map(|b| b.len()).sum();
        match call(&req, work) {
            Ok(v) => {
                let mut cache = BLOCK_CACHE.lock().unwrap();
                for (b, x) in missing.iter().zip(v) {
                    let ans: BlockAnswer = serde_json::from_value(x).unwrap_or_default();
                    let lines = if ans.lines.len() == b.len() { ans.lines } else { b.iter().map(|_| SymResult { ok: false, error: Some("no answer".into()), ..Default::default() }).collect() };
                    if !lines.iter().any(env_problem) {
                        cache.insert(key(b), lines.clone());
                    }
                    fresh.insert(key(b), lines);
                }
            }
            Err(msg) => {
                for b in &missing {
                    fresh.insert(key(b), b.iter().map(|_| SymResult { ok: false, error: Some(msg.clone()), ..Default::default() }).collect());
                }
            }
        }
    }
    let cache = BLOCK_CACHE.lock().unwrap();
    blocks.iter().map(|b| fresh.get(&key(b)).or_else(|| cache.get(&key(b))).cloned().unwrap_or_default()).collect()
}

/// A formula or equation as report HTML (`<span class="eq">…</span>`).
pub fn render(formula: &str) -> SymResult {
    if let Some(r) = RENDER_CACHE.lock().unwrap().get(formula) {
        return r.clone();
    }
    let r: SymResult = match call(&[serde_json::json!({ "render": formula })], 1) {
        Ok(mut v) => serde_json::from_value(v.remove(0)).unwrap_or_default(),
        Err(e) => SymResult { ok: false, error: Some(e), ..Default::default() },
    };
    if !env_problem(&r) {
        RENDER_CACHE.lock().unwrap().insert(formula.to_string(), r.clone());
    }
    r
}

/// Render several formulas in one service call (fills the cache).
pub fn render_many(formulas: &[String]) {
    let missing: Vec<&String> = {
        let c = RENDER_CACHE.lock().unwrap();
        formulas.iter().filter(|f| !c.contains_key(*f)).collect()
    };
    if missing.is_empty() {
        return;
    }
    let req: Vec<serde_json::Value> = missing.iter().map(|f| serde_json::json!({ "render": f })).collect();
    if let Ok(v) = call(&req, missing.len()) {
        let mut c = RENDER_CACHE.lock().unwrap();
        for (f, x) in missing.into_iter().zip(v) {
            c.insert(f.clone(), serde_json::from_value(x).unwrap_or_default());
        }
    }
}

/// Cached rendering only (never starts the service).
pub fn rendered(formula: &str) -> Option<SymResult> {
    RENDER_CACHE.lock().unwrap().get(formula).cloned()
}

/// Results for directive lines, from the cache or the service. Problems of
/// the Python installation are not cached (installing SymPy helps at once).
pub fn evaluate(lines: &[String]) -> Vec<SymResult> {
    let missing: Vec<String> = {
        let cache = CACHE.lock().unwrap();
        let mut m: Vec<String> = lines.iter().filter(|l| !cache.contains_key(l.trim())).map(|l| l.trim().to_string()).collect();
        m.sort();
        m.dedup();
        m
    };
    let mut fresh: HashMap<String, SymResult> = HashMap::new();
    if !missing.is_empty() {
        for (l, r) in missing.iter().zip(run(&missing)) {
            fresh.insert(l.clone(), r);
        }
        let mut cache = CACHE.lock().unwrap();
        for (l, r) in &fresh {
            if !env_problem(r) {
                cache.insert(l.clone(), r.clone());
            }
        }
    }
    let cache = CACHE.lock().unwrap();
    lines.iter().map(|l| fresh.get(l.trim()).or_else(|| cache.get(l.trim())).cloned().unwrap_or_default()).collect()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&#39;")
}

/// The comment line (CalcPad `'…`) that shows a result in the report.
pub fn report_line(line: &str, r: &SymResult) -> String {
    let op = DIRECTIVE.captures(line).map(|c| c[1].to_lowercase()).unwrap_or_default();
    if !r.ok {
        let msg = r.error.clone().unwrap_or_else(|| "no result".into());
        return format!("'<p><span class=\"err\">#{op}: {}</span></p>", esc(&msg));
    }
    let mut s = format!("'<p>{}", r.display.replace('\'', "&#39;"));
    let mut extra: Vec<String> = Vec::new();
    if !r.conditions.is_empty() {
        extra.push(format!("for {}", r.conditions.join(", ")));
    }
    extra.extend(r.notes.iter().cloned());
    if !extra.is_empty() {
        s.push_str(&format!("&ensp;<i>({})</i>", esc(&extra.join("; "))));
    }
    s.push_str("</p>");
    s
}

/// The worksheet with every directive line replaced by its result line.
/// Line count and order stay the same, so line numbers keep matching.
pub fn preprocess(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let bl = blocks(&lines);
    let in_block = |i: usize| bl.iter().any(|(s, e)| i >= *s && e.map_or(true, |e| i <= e));
    let dirs: Vec<String> = lines.iter().enumerate().filter(|(i, l)| is_directive(l) && !in_block(*i)).map(|(_, l)| l.to_string()).collect();
    let stray_end = |i: usize, l: &str| is_block_end(l) && !in_block(i);
    if dirs.is_empty() && bl.is_empty() && !lines.iter().enumerate().any(|(i, l)| stray_end(i, l)) {
        return text.to_string();
    }
    let results = evaluate(&dirs);
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut k = 0;
    for (i, l) in lines.iter().enumerate() {
        if is_directive(l) && !in_block(i) {
            out[i] = report_line(l, &results[k]);
            k += 1;
        } else if stray_end(i, l) {
            out[i] = "'<p><span class=\"err\">#end algebra without #algebra</span></p>".into();
        }
    }
    let bodies: Vec<Vec<String>> = bl.iter().map(|(s, e)| lines[s + 1..e.unwrap_or(lines.len())].iter().map(|l| l.to_string()).collect()).collect();
    let answers = evaluate_blocks(&bodies);
    for ((s, e), ans) in bl.iter().zip(answers) {
        out[*s] = if e.is_some() { "'<p><b>Algebra</b></p>".into() } else { "'<p><b>Algebra</b> <span class=\"err\">– this block has no \"#end algebra\" line</span></p>".into() };
        if let Some(e) = e {
            out[*e] = "'".into();
        }
        for (j, r) in ans.iter().enumerate() {
            let i = s + 1 + j;
            if r.op == "text" {
                continue; // comments and empty lines stay as they are
            }
            out[i] = block_line(lines[i], r);
        }
    }
    out.join("\n")
}

/// The report line for one line of an algebra block.
fn block_line(line: &str, r: &SymResult) -> String {
    if !r.ok {
        let msg = r.error.clone().unwrap_or_else(|| "no result".into());
        let label = if r.label.is_empty() { String::new() } else { format!("<b>{}:</b> ", esc(&r.label)) };
        let body = LABEL.replace(line.trim(), "");
        return format!("'<p>{label}<span class=\"err\">{} – {}</span></p>", esc(body.trim()), esc(&msg));
    }
    let mut s = format!("'<p>{}", r.display.replace('\'', "&#39;"));
    let mut extra: Vec<String> = Vec::new();
    if !r.conditions.is_empty() {
        extra.push(format!("for {}", r.conditions.join(", ")));
    }
    extra.extend(r.notes.iter().cloned());
    if !extra.is_empty() {
        s.push_str(&format!("&ensp;<i>({})</i>", esc(&extra.join("; "))));
    }
    s.push_str("</p>");
    s
}

/// Insertable CalcPad expressions per 0-based line (cached results only).
pub fn results(text: &str) -> BTreeMap<usize, Vec<String>> {
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let bl = blocks(&lines);
    let in_block = |i: usize| bl.iter().any(|(s, e)| i >= *s && e.map_or(true, |e| i <= e));
    let mut map: BTreeMap<usize, Vec<String>> = {
        let cache = CACHE.lock().unwrap();
        lines
            .iter()
            .enumerate()
            .filter(|(i, l)| is_directive(l) && !in_block(*i))
            .filter_map(|(i, l)| cache.get(l.trim()).filter(|r| r.ok && !r.items.is_empty()).map(|r| (i, r.items.iter().map(|it| it.calcpad.clone()).collect())))
            .collect()
    };
    let cache = BLOCK_CACHE.lock().unwrap();
    for (s, e) in bl {
        let body: Vec<String> = lines[s + 1..e.unwrap_or(lines.len())].iter().map(|l| l.to_string()).collect();
        if let Some(ans) = cache.get(&body.join("\n")) {
            for (j, r) in ans.iter().enumerate() {
                if r.ok && r.op != "text" && r.op != "equation" && !r.items.is_empty() {
                    map.insert(s + 1 + j, r.items.iter().map(|it| it.calcpad.clone()).collect());
                }
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directives_are_recognised() {
        assert!(is_directive("#solve U = R*I for R"));
        assert!(is_directive("  #Expand (a+b)^2"));
        assert!(!is_directive("#solver"));
        assert!(!is_directive("'#solve in a comment"));
        assert!(!is_directive("x = 1"));
    }

    #[test]
    fn algebra_block_insertion() {
        let t = "x = 1\n#algebra\neq1: U = R*I\n#end algebra\ny = 2";
        let (n, at) = insert_into_block(t, 2, "P = U*I");
        assert_eq!(n, "x = 1\n#algebra\neq1: U = R*I\neq2: P = U*I\n#end algebra\ny = 2");
        assert_eq!(at, 3);
        let (n, at) = insert_into_block("x = 1", 0, "E = 1/2*C*U^2");
        assert_eq!(n, "x = 1\n#algebra\neq1: E = 1/2*C*U^2\n#end algebra");
        assert_eq!(at, 2);
        let (n, _) = insert_into_block("", 0, "U = R*I");
        assert_eq!(n, "#algebra\neq1: U = R*I\n#end algebra");
        assert_eq!(blocks(&["#algebra", "a: x = 1"]), vec![(0, None)]);
    }

    #[test]
    fn result_lines() {
        let r = SymResult { ok: true, display: "<span class=\"eq\">R = U/I</span>".into(), conditions: vec!["I ≠ 0".into()], ..Default::default() };
        assert_eq!(report_line("#solve U = R*I for R", &r), "'<p><span class=\"eq\">R = U/I</span>&ensp;<i>(for I ≠ 0)</i></p>");
        let e = SymResult { ok: false, error: Some("U's problem".into()), ..Default::default() };
        let l = report_line("#solve x for y", &e);
        assert!(l.starts_with("'<p><span class=\"err\">#solve: U&#39;s problem"), "{l}");
        assert!(!l[1..].contains('\''), "no quote may end the comment early");
    }
}

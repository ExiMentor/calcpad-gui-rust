//! Application identity, symbol tables and the virtual keyboard layout (no GUI code).

pub const APP_ID: &str = "org.community.calcpadeng.linuxgui";
pub const APP_TITLE: &str = "CalcpadEng";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Demo worksheet (same content as the previous GUI).
pub const DEFAULT_SAMPLE: &str = "' CalcpadEng Demo
' Electrical power across a resistor
U = 230 V
R = 47 Ω
I = U / R
P = U * I

' Using micro prefix:
C = 4.7 μF
τ = R * C
";

/// (symbol, name, Calcpad shortcut trigger)
pub const GREEK_TABLE: &[(&str, &str, &str)] = &[
    ("α", "alpha", "`a"), ("β", "beta", "`b"), ("χ", "chi", "`c"),
    ("δ", "delta", "`d"), ("ε", "epsilon", "`e"), ("φ", "phi", "`f"),
    ("γ", "gamma", "`g"), ("η", "eta", "`h"), ("ι", "iota", "`i"),
    ("κ", "kappa", "`k"), ("λ", "lambda", "`l"), ("μ", "mu", "`m"),
    ("ν", "nu", "`n"), ("ο", "omicron", "`o"), ("π", "pi", "`p"),
    ("θ", "theta", "`q"), ("ρ", "rho", "`r"), ("σ", "sigma", "`s"),
    ("τ", "tau", "`t"), ("υ", "upsilon", "`u"), ("ω", "omega", "`w"),
    ("ξ", "xi", "`x"), ("ψ", "psi", "`y"), ("ζ", "zeta", "`z"),
    ("Α", "Alpha", "`A"), ("Β", "Beta", "`B"), ("Γ", "Gamma", "`G"),
    ("Δ", "Delta", "`D"), ("Ε", "Epsilon", "`E"), ("Ζ", "Zeta", "`Z"),
    ("Η", "Eta", "`H"), ("Θ", "Theta", "`Q"), ("Κ", "Kappa", "`K"),
    ("Λ", "Lambda", "`L"), ("Μ", "Mu", "`M"), ("Ν", "Nu", "`N"),
    ("Ξ", "Xi", "`X"), ("Π", "Pi", "`P"), ("Ρ", "Rho", "`R"),
    ("Σ", "Sigma", "`S"), ("Τ", "Tau", "`T"), ("Υ", "Upsilon", "`U"),
    ("Φ", "Phi", "`F"), ("Ψ", "Psi", "`Y"), ("Ω", "Omega", "`W"),
];

pub const SYMBOL_TABLE: &[(&str, &str, &str)] = &[
    ("°", "degree", "`@"), ("′", "prime", "`'"),
    ("″", "double prime", "`\""), ("±", "plus-minus", ""),
    ("·", "middle dot", ""), ("×", "times", ""),
    ("÷", "divide", ""), ("≤", "less or eq", "<="),
    ("≥", "greater or eq", "≥"), ("≠", "not equal", "≠"),
    ("≈", "approx", ""), ("∞", "infinity", ""),
    ("√", "sqrt", ""), ("∑", "sum", ""),
    ("∫", "integral", ""), ("∂", "partial", ""),
    ("²", "squared", ""), ("³", "cubed", ""),
];

/// Ctrl+Alt+<key> inserts the symbol.
pub const QUICK_HOTKEYS: &[(char, &str)] = &[
    ('o', "Ω"), ('m', "μ"), ('p', "π"), ('a', "α"), ('b', "β"),
    ('d', "δ"), ('t', "τ"), ('l', "λ"), ('s', "σ"), ('g', "γ"),
];

/// Special keyboard actions.
pub const KBD_CLEAR: &str = "__clear__";
pub const KBD_BACKSPACE: &str = "__bksp__";
pub const KBD_CASE: &str = "__case__";

/// One key of the virtual keyboard: (label, inserted text).
pub type Key = (&'static str, &'static str);

/// Full keyboard rows; columns 0..10 are "Basic", 10..18 "Functions", 18.. "Greek".
pub const KEYBOARD_ROWS: [&[Key]; 4] = [
    &[
        ("7", "7"), ("8", "8"), ("9", "9"), ("×", "*"), ("\\", "\\"), ("x²", "^2"), ("≡", "="),
        ("∧", "and"), ("e", "e"), ("AC", KBD_CLEAR),
        ("sin", "sin("), ("csc", "csc("), ("min", "min("), ("max", "max("), ("re", "re("),
        ("Root", "root("), ("Root2", "root2("), ("Find", "Find("),
        ("α", "α"), ("β", "β"), ("γ", "γ"), ("δ", "δ"), ("ε", "ε"), ("ζ", "ζ"), ("η", "η"), ("θ", "θ"),
    ],
    &[
        ("4", "4"), ("5", "5"), ("6", "6"), ("/", "/"), ("%", "%"), ("x³", "^3"), ("≠", "≠"),
        ("∨", "or"), ("π", "π"), ("←", KBD_BACKSPACE),
        ("cos", "cos("), ("sec", "sec("), ("round", "round("), ("trunc", "trunc("), ("im", "im("),
        ("Plot", "$Plot{"), ("Map", "$Map{"), ("Sum", "∑"),
        ("ι", "ι"), ("κ", "κ"), ("λ", "λ"), ("μ", "μ"), ("ν", "ν"), ("ξ", "ξ"), ("ο", "ο"), ("π", "π"),
    ],
    &[
        ("1", "1"), ("2", "2"), ("3", "3"), ("+", "+"), ("!", "!"), ("xʸ", "^"), ("≤", "≤"),
        ("xor", "xor"), ("i", "i"), ("↵", "\n"),
        ("tan", "tan("), ("cot", "cot("), ("floor", "floor("), ("ceiling", "ceiling("),
        ("phase", "phase("), ("Sup", "sup("), ("Inf", "inf("), ("Product", "∏"),
        ("ρ", "ρ"), ("ς", "ς"), ("σ", "σ"), ("τ", "τ"), ("υ", "υ"), ("φ", "φ"), ("χ", "χ"), ("ψ", "ψ"),
    ],
    &[
        ("0", "0"), (".", "."), ("=", "="), ("−", "-"), ("10ˣ", "10^"), ("eˣ", "exp("), ("≥", "≥"),
        ("∠", "∠"), ("(", "("), (")", ")"),
        ("atan2", "atan2("), ("random", "random("), ("abs", "abs("), ("sign", "sign("),
        ("conj", "conj("), ("Area", "area("), ("Slope", "slope("), ("Repeat", "repeat("),
        ("ω", "ω"), ("ϑ", "ϑ"), ("°", "°"), ("′", "′"), ("″", "″"), ("ø", "ø"), ("‰", "‰"), ("aA", KBD_CASE),
    ],
];

/// Keyboard tab "Units": SI, Imperial and US units (inserted with a leading space).
pub const UNIT_ROWS: [&[Key]; 4] = [
    &[("mm", " mm"), ("cm", " cm"), ("m", " m"), ("km", " km"), ("in", " in"), ("ft", " ft"), ("s", " s"), ("min", " min"), ("h", " h"), ("Hz", " Hz")],
    &[("N", " N"), ("kN", " kN"), ("MN", " MN"), ("Pa", " Pa"), ("kPa", " kPa"), ("MPa", " MPa"), ("GPa", " GPa"), ("kN/m", " kN/m"), ("kNm", " kNm"), ("psi", " psi")],
    &[("kg", " kg"), ("t", " t"), ("lb", " lb"), ("kip", " kip"), ("A", " A"), ("V", " V"), ("W", " W"), ("kW", " kW"), ("Ω", " Ω"), ("μF", " μF")],
    &[("°C", " °C"), ("K", " K"), ("°", "°"), ("rad", " rad"), ("%", "%"), ("m²", " m^2"), ("m³", " m^3"), ("L", " L"), ("bar", " bar"), ("kWh", " kWh")],
];

/// Keyboard tab "Code": program flow, modules, output control and numerical methods.
pub const CODE_ROWS: [&[Key]; 4] = [
    &[("#if", "#if "), ("#else if", "#else if "), ("#else", "#else"), ("#end if", "#end if"), ("#for", "#for i = 1 : 10"), ("#while", "#while "), ("#repeat", "#repeat "), ("#loop", "#loop"), ("#break", "#break"), ("#continue", "#continue")],
    &[("#def", "#def name$ = "), ("#end def", "#end def"), ("#include", "#include "), ("#local", "#local"), ("#global", "#global"), ("#read", "#read M from data.csv"), ("#write", "#write M to data.csv"), ("#hide", "#hide"), ("#show", "#show"), ("#pre", "#pre")],
    &[("#post", "#post"), ("#val", "#val"), ("#equ", "#equ"), ("#noc", "#noc"), ("#round", "#round 3"), ("#deg", "#deg"), ("#rad", "#rad"), ("#complex", "#complex"), ("? input", "? {0}"), ("page break", "'<p style=\"break-before:page;\"></p>")],
    &[("$Plot", "$Plot{f(x) @ x = 0 : 10}"), ("$Root", "$Root{f(x) = 0 @ x = 0 : 10}"), ("$Find", "$Find{f(x) @ x = 0 : 10}"), ("$Sup", "$Sup{f(x) @ x = 0 : 10}"), ("$Inf", "$Inf{f(x) @ x = 0 : 10}"), ("$Integral", "$Integral{f(x) @ x = 0 : 1}"), ("$Derivative", "$Derivative{f(x) @ x = 1}"), ("$Sum", "$Sum{f(k) @ k = 1 : 10}"), ("$Product", "$Product{f(k) @ k = 1 : 10}"), ("$Repeat", "$Repeat{f(k) @ k = 1 : 10}")],
];

/// Upper-case variant of a Greek keyboard key, if any.
pub fn greek_upper(lower: &str) -> Option<&'static str> {
    Some(match lower {
        "α" => "Α", "β" => "Β", "γ" => "Γ", "δ" => "Δ", "ε" => "Ε", "ζ" => "Ζ", "η" => "Η",
        "θ" => "Θ", "ι" => "Ι", "κ" => "Κ", "λ" => "Λ", "μ" => "Μ", "ν" => "Ν", "ξ" => "Ξ",
        "ο" => "Ο", "π" => "Π", "ρ" => "Ρ", "ς" => "Σ", "σ" => "Σ", "τ" => "Τ", "υ" => "Υ",
        "φ" => "Φ", "χ" => "Χ", "ψ" => "Ψ", "ω" => "Ω", "ϑ" => "Θ",
        _ => return None,
    })
}

/// Completion vocabulary: functions, directives and common units.
pub const AUTOCOMPLETE_ITEMS: &[&str] = &[
    "sin(", "cos(", "tan(", "asin(", "acos(", "atan(", "atan2(",
    "sinh(", "cosh(", "tanh(", "sqrt(", "root(", "root2(",
    "ln(", "log(", "log_2(", "exp(", "abs(",
    "min(", "max(", "round(", "trunc(", "floor(", "ceiling(",
    "random(", "sign(", "conj(", "re(", "im(", "phase(",
    "area(", "slope(", "sup(", "inf(",
    "#if", "#else", "#end if", "#for", "#repeat", "#loop",
    "#break", "#include", "#hide", "#show", "#pre", "#post",
    "#round", "#format", "#solve", "#simplify", "#expand", "#factor", "#algebra", "#end algebra", "#substitute", "#else if", "#while", "#continue", "#def", "#end def", "#local", "#global",
    "#read", "#write", "#append", "#val", "#equ", "#noc", "#nosub", "#novar", "#varsub", "#deg", "#rad",
    "#gra", "#complex", "#split", "#wrap", "$Plot{", "$Map{", "$Root{", "$Find{", "$Sup{", "$Inf{",
    "$Area{", "$Integral{", "$Slope{", "$Derivative{", "$Sum{", "$Product{", "$Repeat{", "$While{",
    "$Block{", "$Inline{", "sqr(", "cbrt(", "log_2(", "mod(", "gcd(", "lcm(", "if(", "switch(",
    "take(", "line(", "spline(", "sum(", "average(", "product(", "mean(", "srss(", "sumsq(",
    "vector(", "range(", "len(", "size(", "sort(", "rsort(", "order(", "reverse(", "find(", "lookup(",
    "count(", "search(", "matrix(", "identity(", "diagonal(", "transp(", "det(", "inverse(", "lsolve(",
    "eigenvals(", "eigenvecs(", "n_rows(", "n_cols(", "row(", "col(", "hlookup(", "vlookup(",
    "kN", "MN", "kNm", "GPa", "kg", "t", "lb", "kip", "psi", "ksi", "ft", "in", "°C", "kWh", "bar",
    "mm", "cm", "m", "km", "s", "ms", "min", "h",
    "V", "mV", "kV", "A", "mA", "µA", "μA", "Ω", "kΩ", "MΩ",
    "W", "mW", "kW", "F", "mF", "µF", "μF", "nF", "pF",
    "H", "mH", "µH", "μH", "nH", "Hz", "kHz", "MHz", "Pa", "kPa", "MPa",
];

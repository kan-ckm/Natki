// Deciphers YouTube WEB_REMIX signatureCipher (`s`) and throttle parameter (`n`)
// from the live `base.js` player script using an embedded pure-Rust JS engine.

use boa_engine::{Context, Source};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use url::Url;

const MAX_N_CACHE_ENTRIES: usize = 256;
const JS_LOOP_LIMIT: u64 = 500_000;
const GLOBAL_TABLE_SCAN_LIMIT: usize = 250_000;
const JS_PRELUDE: &str =
    "var window = globalThis; var self = globalThis; var _yt_player = {}; var g = _yt_player;\n";

static RE_SPLIT_TABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)(?:\b(?:var|let|const)\s+|;)\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*(?:"(?:\\.|[^"\\]){32,}"|'(?:\\.|[^'\\]){32,}')\s*\.split\(\s*(?:"(?:\\.|[^"\\]){1,16}"|'(?:\\.|[^'\\]){1,16}')\s*\)\s*;"#)
        .expect("split table regex")
});
static RE_SIG_CALL_ALR_TWO_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.set\(\s*"alr"\s*,\s*"yes"\s*\)\s*;\s*[A-Za-z0-9_$]+\s*&&\s*\(\s*[A-Za-z0-9_$]+\s*=\s*([A-Za-z_$][A-Za-z0-9_$]*)\(\s*(\d+)\s*,\s*(\d+)\s*,"#)
        .expect("sig alr two-prefix regex")
});
static RE_SIG_CALL_ALR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.set\(\s*"alr"\s*,\s*"yes"\s*\)\s*;\s*[A-Za-z0-9_$]+\s*&&\s*\(\s*[A-Za-z0-9_$]+\s*=\s*([A-Za-z_$][A-Za-z0-9_$]*)\(\s*(?:(\d+)\s*,\s*)?decodeURIComponent\("#)
        .expect("sig alr regex")
});
static RE_SIG_CALL_DECODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b[A-Za-z0-9_$]+\s*&&\s*\(\s*[A-Za-z0-9_$]+\s*=\s*([A-Za-z_$][A-Za-z0-9_$]*)\(\s*(?:(\d+)\s*,\s*)?decodeURIComponent\(\s*[A-Za-z0-9_$]+\s*\)\s*\)"#)
        .expect("sig decode regex")
});
static RE_SIG_CALL_ENCODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b[cs]\s*&&\s*[A-Za-z0-9_$]+\.set\(\s*[^,]+\s*,\s*encodeURIComponent\(\s*([A-Za-z_$][A-Za-z0-9_$]*)\(\s*(?:(\d+)\s*,\s*)?"#)
        .expect("sig encode regex")
});
static RE_SIG_DIRECT_SPLIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:\b|[^A-Za-z0-9_$])([A-Za-z_$][A-Za-z0-9_$]{1,})\s*=\s*function\(\s*[A-Za-z_$][A-Za-z0-9_$]*\s*\)\s*\{\s*[A-Za-z_$][A-Za-z0-9_$]*\s*=\s*[A-Za-z_$][A-Za-z0-9_$]*\.split\(\s*""\s*\)"#)
        .expect("sig direct split regex")
});
static RE_N_CALL_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.get\(\s*"n"\s*\)\s*\)\s*&&\s*\(\s*[A-Za-z0-9_$]+\s*=\s*([A-Za-z_$][A-Za-z0-9_$]*)(?:\[(\d+)\])?\(\s*[A-Za-z0-9_$]+\s*\)"#)
        .expect("n call literal regex")
});
static RE_HELPER_REF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b([A-Za-z_$][A-Za-z0-9_$]*)(?:\.[A-Za-z_$][A-Za-z0-9_$]*|\[[^\]]+\]|\[[^\]]*\[[^\]]*\][^\]]*\])\("#)
        .expect("helper ref regex")
});
static RE_FUNCTION_PARAMS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\bfunction(?:\s+[A-Za-z_$][A-Za-z0-9_$]*)?\s*\(([^)]*)\)"#)
        .expect("function params regex")
});
static RE_IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[A-Za-z_$][A-Za-z0-9_$]*"#).expect("identifier regex"));
static RE_DECLARATION_KEYWORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\b(?:var|let|const)\s+"#).expect("declaration keyword regex"));
static RE_DECLARATOR_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*([A-Za-z_$][A-Za-z0-9_$]*)"#).expect("declarator name regex")
});
static RE_CATCH_PARAMETER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\bcatch\s*\(\s*([A-Za-z_$][A-Za-z0-9_$]*)"#).expect("catch parameter regex")
});
static RE_NAMED_FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\bfunction\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*\("#).expect("named function regex")
});
static RE_DIRECT_CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b([A-Za-z_$][A-Za-z0-9_$]*)\s*\("#).expect("direct call regex")
});
static RE_SYM_ASSIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:(?:^|[^\w$])(?:var|let|const)\s+|[,;\n\r]|\})([A-Za-z_$][A-Za-z0-9_$]{1,})\s*=\s*(function\s*\([^)]*\)\s*\{|\{|-?\d+\s*[;,]|"(?:\\.|[^"\\])*"\s*[;,]|'(?:\\.|[^'\\])*'\s*[;,])"#,
    )
    .expect("symbol assign regex")
});
static RE_SYM_FN_DECL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[^\w$])function\s+([A-Za-z_$][A-Za-z0-9_$]{1,})\s*\([^)]*\)\s*\{"#)
        .expect("symbol fn decl regex")
});
static RE_LABEL_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[^\w$])([A-Za-z_$][A-Za-z0-9_$]*)\s*:\s*\{"#).expect("label block regex")
});
static RE_OUTER_FN_ASSIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[^\w$])([A-Za-z_$][A-Za-z0-9_$]{1,})\s*=\s*function\s*\("#)
        .expect("outer fn assign regex")
});
static RE_OUTER_FN_DECL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[^\w$])function\s+([A-Za-z_$][A-Za-z0-9_$]{1,})\s*\("#)
        .expect("outer fn decl regex")
});
static RE_TRY_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\btry\s*\{.*\bcatch\s*\("#).expect("try catch regex"));

#[derive(Clone, Copy, Debug)]
enum SymbolDefSpan {
    /// Function expression assignment: `name = function(...) { ... }`
    FnExpr { fn_start: usize, brace_open: usize },
    /// Function declaration: `function name(...) { ... }`
    FnDecl { fn_start: usize, brace_open: usize },
    /// Object literal assignment: `name = { ... }`
    Object { brace_open: usize },
    /// Primitive number/string literal assignment: `name = 123`
    Literal { rhs_start: usize, rhs_end: usize },
}

struct SymbolIndex<'a> {
    defs: HashMap<&'a str, SymbolDefSpan>,
}

impl<'a> SymbolIndex<'a> {
    fn build(js: &'a str) -> Self {
        let mut defs = HashMap::new();
        for caps in RE_SYM_ASSIGN.captures_iter(js) {
            let (Some(full), Some(name_m), Some(rhs_m)) = (caps.get(0), caps.get(1), caps.get(2))
            else {
                continue;
            };
            let name = name_m.as_str();
            if defs.contains_key(name) {
                continue;
            }
            let rhs = rhs_m.as_str();
            let span = if rhs.starts_with("function") {
                let brace_open = rhs_m.end() - 1;
                SymbolDefSpan::FnExpr {
                    fn_start: rhs_m.start(),
                    brace_open,
                }
            } else if rhs == "{" {
                SymbolDefSpan::Object {
                    brace_open: rhs_m.start(),
                }
            } else {
                let trimmed = rhs.trim_end_matches([',', ';']).trim_end();
                let rhs_end = rhs_m.start() + trimmed.len();
                let _ = full;
                SymbolDefSpan::Literal {
                    rhs_start: rhs_m.start(),
                    rhs_end,
                }
            };
            defs.insert(name, span);
        }
        for caps in RE_SYM_FN_DECL.captures_iter(js) {
            let (Some(full), Some(name_m)) = (caps.get(0), caps.get(1)) else {
                continue;
            };
            let name = name_m.as_str();
            if defs.contains_key(name) {
                continue;
            }
            let brace_open = full.end() - 1;
            let Some(rel_fn) = js[full.start()..brace_open].find("function") else {
                continue;
            };
            defs.insert(
                name,
                SymbolDefSpan::FnDecl {
                    fn_start: full.start() + rel_fn,
                    brace_open,
                },
            );
        }
        Self { defs }
    }

    fn extract(&self, js: &str, name: &str) -> Option<String> {
        match *self.defs.get(name)? {
            SymbolDefSpan::FnExpr {
                fn_start,
                brace_open,
            } => {
                let brace_close = find_matching_delimiter(js, brace_open, b'{', b'}')?;
                Some(format!("var {name} = {};", &js[fn_start..=brace_close]))
            }
            SymbolDefSpan::FnDecl {
                fn_start,
                brace_open,
            } => {
                let brace_close = find_matching_delimiter(js, brace_open, b'{', b'}')?;
                Some(js[fn_start..=brace_close].to_string())
            }
            SymbolDefSpan::Object { brace_open } => {
                let brace_close = find_matching_delimiter(js, brace_open, b'{', b'}')?;
                Some(format!("var {name} = {};", &js[brace_open..=brace_close]))
            }
            SymbolDefSpan::Literal { rhs_start, rhs_end } => {
                Some(format!("var {name} = {};", &js[rhs_start..rhs_end]))
            }
        }
    }
}

#[derive(Clone, Debug)]
struct GlobalTable {
    var_name: String,
    decl_js: String,
    entries: Vec<String>,
}

impl GlobalTable {
    fn index_of(&self, exact: &str) -> Option<usize> {
        self.entries.iter().position(|e| e == exact)
    }

    fn index_starting_with(&self, prefix: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.starts_with(prefix))
    }

    fn lookup_expr(&self, idx: usize) -> String {
        format!("{}[{idx}]", self.var_name)
    }
}

#[derive(Clone, Debug)]
struct SigSolver {
    fn_name: String,
    prefix_args: Vec<String>,
    script: String,
}

#[derive(Clone, Debug)]
struct NSolver {
    fn_name: String,
    script: String,
}

pub struct PlayerCipher {
    sig: Option<SigSolver>,
    n: Option<NSolver>,
    n_cache: Mutex<HashMap<String, String>>,
}

impl PlayerCipher {
    pub fn from_player_js(js: &str) -> Self {
        let table = extract_global_table(js);
        let sig = extract_sig_solver(js, table.as_ref());
        let n = extract_n_solver(js, table.as_ref());
        Self {
            sig,
            n,
            n_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn has_sig(&self) -> bool {
        self.sig.is_some()
    }

    pub fn has_n(&self) -> bool {
        self.n.is_some()
    }

    pub fn diagnostic(&self) -> String {
        format!("sig={} n={}", self.has_sig(), self.has_n())
    }

    pub fn decipher_signature(&self, raw_sig: &str) -> Result<String, String> {
        let solver = self
            .sig
            .as_ref()
            .ok_or_else(|| "player script signature solver unavailable".to_string())?;
        let arg_json = serde_json::to_string(raw_sig)
            .map_err(|e| format!("failed to encode signature argument: {e}"))?;
        let prefix = solver.prefix_args.join(", ");
        let args = if prefix.is_empty() {
            arg_json
        } else {
            format!("{prefix}, {arg_json}")
        };
        let call = format!("{}({args})", solver.fn_name);
        let program = format!("{JS_PRELUDE}{}\n{call};", solver.script);
        eval_js_string(&program)
    }

    pub fn decipher_n(&self, raw_n: &str) -> Result<String, String> {
        if let Ok(cache) = self.n_cache.lock() {
            if let Some(hit) = cache.get(raw_n) {
                return Ok(hit.clone());
            }
        }
        let solver = self
            .n
            .as_ref()
            .ok_or_else(|| "player script n-parameter solver unavailable".to_string())?;
        let arg_json = serde_json::to_string(raw_n)
            .map_err(|e| format!("failed to encode n argument: {e}"))?;
        let program = format!(
            "{JS_PRELUDE}{}\n{}({arg_json});",
            solver.script, solver.fn_name
        );
        let out = eval_js_string(&program)?;
        if out.starts_with("enhanced_except_")
            || out == raw_n
            || (out.len() > raw_n.len() + 8 && out.ends_with(raw_n))
        {
            return Err(format!("n-solver fell back inside base.js ({out})"));
        }
        if let Ok(mut cache) = self.n_cache.lock() {
            if cache.len() >= MAX_N_CACHE_ENTRIES {
                cache.clear();
            }
            cache.insert(raw_n.to_string(), out.clone());
        }
        Ok(out)
    }

    /// Resolves either a direct URL or a `signatureCipher` / `cipher` query blob
    /// into a playable googlevideo URL with signature attached and `n` transformed.
    pub fn resolve_format_url(
        &self,
        direct_url: Option<&str>,
        cipher_param: Option<&str>,
    ) -> Result<String, String> {
        let mut parsed = if let Some(raw_url) = direct_url {
            Url::parse(raw_url).map_err(|e| format!("invalid stream url: {e}"))?
        } else if let Some(raw_cipher) = cipher_param {
            let mut base_url: Option<String> = None;
            let mut sig_val: Option<String> = None;
            let mut sig_param = "signature".to_string();
            for (k, v) in url::form_urlencoded::parse(raw_cipher.as_bytes()) {
                match k.as_ref() {
                    "url" => base_url = Some(v.into_owned()),
                    "s" => sig_val = Some(v.into_owned()),
                    "sp" if !v.is_empty() => sig_param = v.into_owned(),
                    _ => {}
                }
            }
            let base = base_url.ok_or_else(|| "signatureCipher missing url".to_string())?;
            let mut url = Url::parse(&base).map_err(|e| format!("invalid cipher url: {e}"))?;
            if let Some(s) = sig_val {
                let deciphered = self.decipher_signature(&s)?;
                replace_query_param(&mut url, &sig_param, &deciphered);
            }
            url
        } else {
            return Err("format has neither url nor signatureCipher".to_string());
        };

        if self.has_n() {
            let existing_n = parsed
                .query_pairs()
                .find_map(|(k, v)| (k == "n").then(|| v.into_owned()));
            if let Some(raw_n) = existing_n {
                let deciphered_n = self.decipher_n(&raw_n)?;
                replace_query_param(&mut parsed, "n", &deciphered_n);
            }
        }

        Ok(parsed.to_string())
    }
}

fn replace_query_param(url: &mut Url, key: &str, value: &str) {
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| k != key)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.push((key.to_string(), value.to_string()));
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        serializer.append_pair(&k, &v);
    }
    url.set_query(Some(&serializer.finish()));
}

fn eval_js_string(script: &str) -> Result<String, String> {
    let mut ctx = Context::default();
    ctx.runtime_limits_mut()
        .set_loop_iteration_limit(JS_LOOP_LIMIT);
    let value = ctx
        .eval(Source::from_bytes(script.as_bytes()))
        .map_err(|e| format!("JS eval error: {e}"))?;
    value
        .to_string(&mut ctx)
        .map_err(|e| format!("JS toString error: {e}"))
        .map(|s| s.to_std_string_escaped())
}

fn extract_global_table(js: &str) -> Option<GlobalTable> {
    let scan_end = floor_char_boundary(js, js.len().min(GLOBAL_TABLE_SCAN_LIMIT));
    let head = &js[..scan_end];
    let mut best = None;
    for caps in RE_SPLIT_TABLE.captures_iter(head) {
        let Some(full) = caps.get(0) else { continue };
        let Some(name) = caps.get(1) else { continue };
        let decl_trimmed = full.as_str().trim_start();
        let decl_normalized = if let Some(rest) = decl_trimmed.strip_prefix(';') {
            let rest = rest.trim_start();
            if rest.starts_with("var ") || rest.starts_with("let ") || rest.starts_with("const ") {
                rest.to_string()
            } else {
                format!("var {rest}")
            }
        } else {
            decl_trimmed.to_string()
        };
        let var_name = name.as_str();
        let probe = format!("{JS_PRELUDE}{decl_normalized}\nJSON.stringify({var_name});");
        let Ok(json_str) = eval_js_string(&probe) else {
            continue;
        };
        let Ok(entries) = serde_json::from_str::<Vec<String>>(&json_str) else {
            continue;
        };
        if entries.len() >= 4 {
            let table = GlobalTable {
                var_name: var_name.to_string(),
                decl_js: decl_normalized,
                entries,
            };
            if table.index_of("n").is_some()
                && table.index_of("split").is_some()
                && (table.index_of("reverse").is_some() || table.index_of("alr").is_some())
            {
                return Some(table);
            }
            best.get_or_insert(table);
        }
    }
    best
}

fn extract_sig_solver(js: &str, table: Option<&GlobalTable>) -> Option<SigSolver> {
    let (fn_name, prefix_args) = find_sig_call(js, table)?;
    let fn_def = extract_identifier_definition(js, &fn_name)?;

    let mut script = String::new();
    if let Some(t) = table {
        script.push_str(&t.decl_js);
        script.push('\n');
    }

    let mut seen_helpers = HashSet::new();
    seen_helpers.insert(fn_name.clone());
    if let Some(t) = table {
        seen_helpers.insert(t.var_name.clone());
    }
    let mut pending = vec![fn_def.clone()];
    let mut definitions = Vec::new();
    while let Some(definition) = pending.pop() {
        let locals = local_identifiers(&definition);
        let mut helpers: Vec<String> = RE_HELPER_REF
            .captures_iter(&definition)
            .map(|cap| cap[1].to_string())
            .collect();
        for cap in RE_DIRECT_CALL.captures_iter(&definition) {
            let Some(identifier) = cap.get(1) else {
                continue;
            };
            let before = definition[..identifier.start()].trim_end();
            if before.ends_with('.') || before.ends_with("?.") {
                continue;
            }
            helpers.push(identifier.as_str().to_string());
        }
        for helper in helpers {
            if locals.contains(&helper)
                || is_js_builtin_or_keyword(&helper)
                || !seen_helpers.insert(helper.clone())
            {
                continue;
            }
            if let Some(helper_def) = extract_object_definition(js, &helper)
                .or_else(|| extract_identifier_definition(js, &helper))
            {
                pending.push(helper_def.clone());
                definitions.push(helper_def);
            }
        }
    }
    for definition in definitions {
        script.push_str(&definition);
        script.push('\n');
    }
    script.push_str(&fn_def);
    script.push('\n');

    Some(SigSolver {
        fn_name,
        prefix_args,
        script,
    })
}

fn find_sig_call(js: &str, table: Option<&GlobalTable>) -> Option<(String, Vec<String>)> {
    if let Some(c) = RE_SIG_CALL_ALR_TWO_PREFIX.captures(js) {
        return Some((c[1].to_string(), vec![c[2].to_string(), c[3].to_string()]));
    }
    if let Some(c) = RE_SIG_CALL_ALR.captures(js) {
        return Some((
            c[1].to_string(),
            c.get(2)
                .map(|m| vec![m.as_str().to_string()])
                .unwrap_or_default(),
        ));
    }
    if let Some(t) = table {
        if let Some(idx_alr) = t.index_of("alr") {
            let needle = t.lookup_expr(idx_alr);
            let mut search_from = 0;
            while let Some(pos) = js[search_from..].find(&needle) {
                let abs = search_from + pos;
                let window_end = floor_char_boundary(js, (abs + 260).min(js.len()));
                let slice = &js[abs..window_end];
                if let Some(c) = RE_SIG_CALL_DECODE.captures(slice) {
                    return Some((
                        c[1].to_string(),
                        c.get(2)
                            .map(|m| vec![m.as_str().to_string()])
                            .unwrap_or_default(),
                    ));
                }
                search_from = abs + needle.len();
            }
        }
    }
    if let Some(c) = RE_SIG_CALL_DECODE.captures(js) {
        return Some((
            c[1].to_string(),
            c.get(2)
                .map(|m| vec![m.as_str().to_string()])
                .unwrap_or_default(),
        ));
    }
    if let Some(c) = RE_SIG_CALL_ENCODE.captures(js) {
        return Some((
            c[1].to_string(),
            c.get(2)
                .map(|m| vec![m.as_str().to_string()])
                .unwrap_or_default(),
        ));
    }
    if let Some(c) = RE_SIG_DIRECT_SPLIT.captures(js) {
        return Some((c[1].to_string(), Vec::new()));
    }
    if let Some(t) = table {
        if let Some(idx_split) = t.index_of("split") {
            let pat = format!(
                r#"(?:\b|[^A-Za-z0-9_$])([A-Za-z_$][A-Za-z0-9_$]{{1,}})\s*=\s*function\(\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*\)\s*\{{\s*\2\s*=\s*\2\[{}\]\("#,
                regex::escape(&t.lookup_expr(idx_split))
            );
            if let Ok(re) = Regex::new(&pat) {
                if let Some(c) = re.captures(js) {
                    return Some((c[1].to_string(), Vec::new()));
                }
            }
        }
    }
    None
}

fn extract_n_solver(js: &str, table: Option<&GlobalTable>) -> Option<NSolver> {
    let mut prefix_js = String::new();
    if let Some(t) = table {
        prefix_js.push_str(&t.decl_js);
        prefix_js.push('\n');
    }

    // Strategy 1: call-site lookup (.get("n") or table[idx_n])
    if let Some((raw_name, array_idx)) = find_n_call(js, table) {
        let fn_name = match array_idx {
            Some(idx) => resolve_array_entry(js, &raw_name, idx).unwrap_or(raw_name),
            None => raw_name,
        };
        if let Some(def) = extract_identifier_definition(js, &fn_name) {
            return Some(NSolver {
                fn_name,
                script: format!("{prefix_js}{def}\n"),
            });
        }
    }

    // Strategy 2: anchor on "enhanced_except_" (literal or table index) inside the n-function
    let mut anchors: Vec<String> = vec![
        "\"enhanced_except_".to_string(),
        "'enhanced_except_".to_string(),
    ];
    if let Some(t) = table {
        if let Some(idx) = t.index_starting_with("enhanced_except_") {
            anchors.push(t.lookup_expr(idx));
        }
    }
    for anchor in &anchors {
        if let Some(def) = extract_enclosing_function(js, anchor, "__natki_n") {
            return Some(NSolver {
                fn_name: "__natki_n".to_string(),
                script: format!("{prefix_js}{def}\n"),
            });
        }
    }

    // Strategy 3: XOR-dispatched n-solver (2026 base.js without enhanced_except_ / .get("n") anchors)
    if let Some(t) = table {
        if let Some(solver) = extract_xor_n_solver(js, t) {
            return Some(solver);
        }
    }

    None
}

fn extract_xor_n_solver(js: &str, table: &GlobalTable) -> Option<NSolver> {
    let idx_split = table.index_of("split")?;
    let idx_empty = table.index_of("")?;
    let idx_join = table.index_of("join")?;
    let idx_undef = table.index_of("undefined")?;
    let t_esc = regex::escape(&table.var_name);

    let split_pat = format!(
        r#"([A-Za-z_$][A-Za-z0-9_$]*)\s*\[\s*{t_esc}\s*\[\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*\^\s*(\d+)\s*\]\s*\]\s*\(\s*{t_esc}\s*\[\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*\^\s*(\d+)\s*\]\s*\)"#
    );
    let re_split = Regex::new(&split_pat).ok()?;

    let join_pat = format!(
        r#"([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*[A-Za-z_$][A-Za-z0-9_$]*\s*\[\s*{t_esc}\s*\[\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*\^\s*(\d+)\s*\]\s*\]\s*\(\s*{t_esc}\s*\[\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*\^\s*(\d+)\s*\]\s*\)"#
    );
    let re_join = Regex::new(&join_pat).ok()?;

    let undef_pat = format!(
        r#"typeof\s+[A-Za-z_$][A-Za-z0-9_$]*\s*===\s*{t_esc}\s*\[\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*\^\s*(\d+)\s*\]"#
    );
    let re_undef = Regex::new(&undef_pat).ok()?;

    let mut index: Option<SymbolIndex<'_>> = None;

    for caps in re_split.captures_iter(js) {
        let (Some(full), Some(input_m), Some(k1_m), Some(x_m), Some(k2_m), Some(y_m)) = (
            caps.get(0),
            caps.get(1),
            caps.get(2),
            caps.get(3),
            caps.get(4),
            caps.get(5),
        ) else {
            continue;
        };
        let key_var = k1_m.as_str();
        if key_var != k2_m.as_str() {
            continue;
        }
        let (Ok(x), Ok(y)) = (x_m.as_str().parse::<usize>(), y_m.as_str().parse::<usize>()) else {
            continue;
        };
        let e_val = x ^ idx_split;
        if e_val != (y ^ idx_empty) {
            continue;
        }

        // Find the nearest enclosing labeled block `label:{ ... }` preceding the split call
        let back_start = floor_char_boundary(js, full.start().saturating_sub(160));
        let prefix = &js[back_start..full.start()];
        let Some(label_m) = RE_LABEL_BLOCK.find_iter(prefix).last() else {
            continue;
        };
        let label_rel_start = label_m.as_str().find(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$').unwrap_or(0);
        let label_start = back_start + label_m.start() + label_rel_start;
        let brace_open = back_start + label_m.end() - 1;
        let Some(brace_close) = find_matching_delimiter(js, brace_open, b'{', b'}') else {
            continue;
        };
        if brace_close <= full.end() {
            continue;
        }
        let block = &js[label_start..=brace_close];

        let mut ret_var: Option<&str> = None;
        for jcaps in re_join.captures_iter(block) {
            let (Some(rv), Some(jk1), Some(jv), Some(jk2), Some(yv)) = (
                jcaps.get(1),
                jcaps.get(2),
                jcaps.get(3),
                jcaps.get(4),
                jcaps.get(5),
            ) else {
                continue;
            };
            if jk1.as_str() != key_var || jk2.as_str() != key_var {
                continue;
            }
            if let (Ok(j), Ok(y2)) = (jv.as_str().parse::<usize>(), yv.as_str().parse::<usize>()) {
                if (j ^ idx_join) == e_val && (y2 ^ idx_empty) == e_val {
                    ret_var = Some(rv.as_str());
                    break;
                }
            }
        }
        let Some(ret_var) = ret_var else {
            continue;
        };

        let has_sentinel_undef = re_undef.captures_iter(block).any(|ucaps| {
            let (Some(uk), Some(uv)) = (ucaps.get(1), ucaps.get(2)) else {
                return false;
            };
            uk.as_str() == key_var
                && uv
                    .as_str()
                    .parse::<usize>()
                    .is_ok_and(|u| (u ^ idx_undef) == e_val)
        });
        if !has_sentinel_undef && !RE_TRY_BLOCK.is_match(block) {
            continue;
        }

        let input_var = input_m.as_str();
        let outer_start = floor_char_boundary(js, label_start.saturating_sub(240));
        let outer_prefix = &js[outer_start..label_start];
        let mut seed_syms: Vec<&str> = Vec::new();
        if let Some(om) = RE_OUTER_FN_ASSIGN.captures_iter(outer_prefix).last() {
            if let Some(name) = om.get(1) {
                seed_syms.push(name.as_str());
            }
        } else if let Some(om) = RE_OUTER_FN_DECL.captures_iter(outer_prefix).last() {
            if let Some(name) = om.get(1) {
                seed_syms.push(name.as_str());
            }
        }

        let idx = index.get_or_insert_with(|| SymbolIndex::build(js));
        let closure = collect_closure_script(js, idx, Some(table), &seed_syms, &[block]);
        let script = format!(
            "{closure}\nvar __natki_n = function({input_var}) {{\n  var {key_var} = {e_val}, {ret_var};\n  {block}\n  return {ret_var};\n}};\n"
        );
        return Some(NSolver {
            fn_name: "__natki_n".to_string(),
            script,
        });
    }

    None
}

fn collect_closure_script(
    js: &str,
    index: &SymbolIndex<'_>,
    table: Option<&GlobalTable>,
    seed_symbols: &[&str],
    extra_seed_bodies: &[&str],
) -> String {
    let mut script = String::new();
    if let Some(t) = table {
        script.push_str(&t.decl_js);
        script.push('\n');
    }

    let mut seen: HashSet<String> = HashSet::new();
    if let Some(t) = table {
        seen.insert(t.var_name.clone());
    }

    let mut pending: Vec<String> = Vec::new();
    let mut definitions: Vec<String> = Vec::new();

    for &sym in seed_symbols {
        if sym.len() < 2 || is_js_builtin_or_keyword(sym) || sym == "g" || !seen.insert(sym.to_string())
        {
            continue;
        }
        if let Some(def) = index.extract(js, sym) {
            pending.push(def.clone());
            definitions.push(def);
        }
    }
    for &body in extra_seed_bodies {
        pending.push(body.to_string());
    }

    while let Some(body) = pending.pop() {
        let locals = local_identifiers(&body);
        for ident in scan_referenced_identifiers(&body) {
            if ident.len() < 2
                || locals.contains(ident)
                || is_js_builtin_or_keyword(ident)
                || ident == "g"
                || table.is_some_and(|t| t.var_name == ident)
                || !seen.insert(ident.to_string())
            {
                continue;
            }
            if let Some(def) = index.extract(js, ident) {
                pending.push(def.clone());
                definitions.push(def);
            }
        }
    }

    for def in definitions {
        script.push_str(&def);
        script.push('\n');
    }
    script
}

fn scan_referenced_identifiers(src: &str) -> Vec<&str> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut prev_sig = b'\0';
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'\'' | b'"' | b'`' => {
                let quote = b;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        break;
                    }
                    i += 1;
                }
                prev_sig = quote;
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            _ if b.is_ascii_alphabetic() || b == b'_' || b == b'$' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
                {
                    i += 1;
                }
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let is_obj_key = bytes.get(j) == Some(&b':')
                    && matches!(prev_sig, b'{' | b',');
                if prev_sig != b'.' && !is_obj_key {
                    out.push(&src[start..i]);
                }
                prev_sig = bytes[i - 1];
            }
            _ => {
                if !b.is_ascii_whitespace() {
                    prev_sig = b;
                }
                i += 1;
            }
        }
    }
    out
}

fn find_n_call(js: &str, table: Option<&GlobalTable>) -> Option<(String, Option<usize>)> {
    if let Some(c) = RE_N_CALL_LITERAL.captures(js) {
        let idx = c.get(2).and_then(|m| m.as_str().parse::<usize>().ok());
        return Some((c[1].to_string(), idx));
    }
    if let Some(t) = table {
        if let Some(idx_n) = t.index_of("n") {
            let needle = t.lookup_expr(idx_n);
            let pat = format!(
                r#"{}\)\s*\)\s*&&\s*\(\s*[A-Za-z0-9_$]+\s*=\s*([A-Za-z_$][A-Za-z0-9_$]*)(?:\[(\d+)\])?\(\s*[A-Za-z0-9_$]+\s*\)"#,
                regex::escape(&needle)
            );
            if let Ok(re) = Regex::new(&pat) {
                if let Some(c) = re.captures(js) {
                    let idx = c.get(2).and_then(|m| m.as_str().parse::<usize>().ok());
                    return Some((c[1].to_string(), idx));
                }
            }
        }
    }
    None
}

fn resolve_array_entry(js: &str, array_name: &str, index: usize) -> Option<String> {
    let pat = format!(
        r#"(?:\bvar\s+|\blet\s+|\bconst\s+|[,;\n]){}\s*=\s*\["#,
        regex::escape(array_name)
    );
    let re = Regex::new(&pat).ok()?;
    let m = re.find(js)?;
    let open = m.end() - 1;
    let close = find_matching_delimiter(js, open, b'[', b']')?;
    let inner = &js[open + 1..close];
    inner
        .split(',')
        .nth(index)
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        })
        .map(str::to_string)
}

fn extract_identifier_definition(js: &str, name: &str) -> Option<String> {
    let escaped = regex::escape(name);
    // 1. `var NAME = function(...) { ... }` / `,NAME = function(...) { ... }`
    let assign_pat = format!(
        r#"(?:(?:^|[^\w$])(?:var|let|const)\s+|[,;\n\r]|\}}){escaped}\s*=\s*function\s*\([^)]*\)\s*\{{"#
    );
    if let Ok(re) = Regex::new(&assign_pat) {
        if let Some(m) = re.find(js) {
            let brace_open = m.end() - 1;
            if let Some(brace_close) = find_matching_delimiter(js, brace_open, b'{', b'}') {
                let fn_start = js[m.start()..brace_open].find("function")? + m.start();
                return Some(format!("var {name} = {};", &js[fn_start..=brace_close]));
            }
        }
    }

    // 2. `function NAME(...) { ... }`
    let decl_pat = format!(r#"(?:^|[^\w$])function\s+{escaped}\s*\([^)]*\)\s*\{{"#);
    if let Ok(re) = Regex::new(&decl_pat) {
        if let Some(m) = re.find(js) {
            let brace_open = m.end() - 1;
            if let Some(brace_close) = find_matching_delimiter(js, brace_open, b'{', b'}') {
                let fn_start = js[m.start()..brace_open].find("function")? + m.start();
                return Some(js[fn_start..=brace_close].to_string());
            }
        }
    }
    None
}

fn extract_object_definition(js: &str, name: &str) -> Option<String> {
    let escaped = regex::escape(name);
    let pat = format!(r#"(?:(?:^|[^\w$])(?:var|let|const)\s+|[,;\n\r]|\}}){escaped}\s*=\s*\{{"#);
    let re = Regex::new(&pat).ok()?;
    let m = re.find(js)?;
    let brace_open = m.end() - 1;
    let brace_close = find_matching_delimiter(js, brace_open, b'{', b'}')?;
    Some(format!("var {name} = {};", &js[brace_open..=brace_close]))
}

fn extract_enclosing_function(js: &str, anchor: &str, alias: &str) -> Option<String> {
    static RE_FN_HEADER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"function(?:\s+[A-Za-z_$][A-Za-z0-9_$]*)?\s*\(\s*[A-Za-z_$][A-Za-z0-9_$]*\s*\)\s*\{"#,
        )
        .expect("fn header regex")
    });
    let anchor_pos = js.find(anchor)?;
    let search_start = floor_char_boundary(js, anchor_pos.saturating_sub(24_000));
    let prefix = &js[search_start..anchor_pos];
    let headers: Vec<_> = RE_FN_HEADER.find_iter(prefix).collect();
    for m in headers.into_iter().rev() {
        let fn_start = search_start + m.start();
        let brace_open = search_start + m.end() - 1;
        if let Some(brace_close) = find_matching_delimiter(js, brace_open, b'{', b'}') {
            if brace_close > anchor_pos {
                let raw = &js[fn_start..=brace_close];
                return Some(format!("var {alias} = ({raw});"));
            }
        }
    }
    None
}

fn local_identifiers(definition: &str) -> HashSet<String> {
    let mut locals = HashSet::new();
    for captures in RE_FUNCTION_PARAMS.captures_iter(definition) {
        for identifier in RE_IDENTIFIER.find_iter(&captures[1]) {
            locals.insert(identifier.as_str().to_string());
        }
    }
    for keyword in RE_DECLARATION_KEYWORD.find_iter(definition) {
        let declarators = &definition[keyword.end()..];
        for declarator in top_level_declarators(declarators) {
            if let Some(captures) = RE_DECLARATOR_NAME.captures(declarator) {
                locals.insert(captures[1].to_string());
            }
        }
    }
    for pattern in [&*RE_CATCH_PARAMETER, &*RE_NAMED_FUNCTION] {
        for captures in pattern.captures_iter(definition) {
            if let Some(name) = captures.get(1) {
                locals.insert(name.as_str().to_string());
            }
        }
    }
    locals
}

fn top_level_declarators(source: &str) -> Vec<&str> {
    let bytes = source.as_bytes();
    let mut declarators = Vec::new();
    let mut start = 0;
    let (mut parens, mut brackets, mut braces) = (0usize, 0usize, 0usize);
    let mut quote = None;
    let mut i = 0;

    while i < bytes.len() {
        let byte = bytes[i];
        if let Some(delimiter) = quote {
            if byte == b'\\' {
                i += 2;
                continue;
            }
            if byte == delimiter {
                quote = None;
            }
        } else {
            match byte {
                b'\'' | b'"' | b'`' => quote = Some(byte),
                b'(' => parens += 1,
                b')' if parens > 0 => parens -= 1,
                b'[' => brackets += 1,
                b']' if brackets > 0 => brackets -= 1,
                b'{' => braces += 1,
                b'}' if braces > 0 => braces -= 1,
                b',' if parens == 0 && brackets == 0 && braces == 0 => {
                    declarators.push(&source[start..i]);
                    start = i + 1;
                }
                b';' | b')' if parens == 0 && brackets == 0 && braces == 0 => {
                    declarators.push(&source[start..i]);
                    return declarators;
                }
                _ => {}
            }
        }
        i += 1;
    }

    declarators.push(&source[start..]);
    declarators
}

fn is_js_builtin_or_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "Array"
            | "Boolean"
            | "BigInt"
            | "Date"
            | "Error"
            | "Function"
            | "JSON"
            | "Math"
            | "Number"
            | "Object"
            | "Promise"
            | "RegExp"
            | "Set"
            | "String"
            | "Symbol"
            | "URL"
            | "URLSearchParams"
            | "WeakMap"
            | "WeakSet"
            | "Map"
            | "Reflect"
            | "Proxy"
            | "Intl"
            | "decodeURI"
            | "decodeURIComponent"
            | "encodeURI"
            | "encodeURIComponent"
            | "eval"
            | "isFinite"
            | "isNaN"
            | "parseFloat"
            | "parseInt"
            | "arguments"
            | "await"
            | "break"
            | "case"
            | "catch"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "in"
            | "instanceof"
            | "new"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "globalThis"
            | "self"
            | "window"
            | "_yt_player"
    )
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Finds the byte index of the matching `close` delimiter for an ASCII `open` delimiter,
/// skipping string literals, template literals, comments, and simple regex literals.
fn find_matching_delimiter(src: &str, open_idx: usize, open: u8, close: u8) -> Option<usize> {
    let bytes = src.as_bytes();
    if *bytes.get(open_idx)? != open {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open_idx;
    let mut prev_sig: u8 = open;

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'\'' | b'"' | b'`' => {
                let quote = b;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        break;
                    }
                    i += 1;
                }
                prev_sig = quote;
            }
            b'/' => {
                if bytes.get(i + 1) == Some(&b'/') {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                } else if bytes.get(i + 1) == Some(&b'*') {
                    i += 2;
                    while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                        i += 1;
                    }
                    i += 1;
                } else if can_start_regex(prev_sig) {
                    i += 1;
                    let mut in_class = false;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' {
                            i += 2;
                            continue;
                        }
                        if bytes[i] == b'[' {
                            in_class = true;
                        } else if bytes[i] == b']' {
                            in_class = false;
                        } else if bytes[i] == b'/' && !in_class {
                            break;
                        } else if bytes[i] == b'\n' {
                            break;
                        }
                        i += 1;
                    }
                    prev_sig = b'/';
                } else {
                    prev_sig = b'/';
                }
            }
            _ => {
                if b == open {
                    depth += 1;
                } else if b == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                if !b.is_ascii_whitespace() {
                    prev_sig = b;
                }
            }
        }
        i += 1;
    }
    None
}

fn can_start_regex(prev: u8) -> bool {
    matches!(
        prev,
        b'(' | b'['
            | b'{'
            | b','
            | b';'
            | b'='
            | b':'
            | b'!'
            | b'?'
            | b'&'
            | b'|'
            | b'^'
            | b'~'
            | b'+'
            | b'-'
            | b'*'
            | b'%'
            | b'<'
            | b'>'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn deciphers_classic_signature_and_n_param_and_caches_n() {
        let js = r#"
var ab = {
  r1: function(a) { a.reverse(); },
  s2: function(a, b) { a.splice(0, b); }
};
var sigFn = function(a) {
  a = a.split("");
  ab.r1(a);
  ab.s2(a, 1);
  return a.join("");
};
var nArr = [nTransform];
function nTransform(a) {
  try {
    return a.split("").reverse().join("") + "_ok";
  } catch (e) {
    return "enhanced_except_test" + a;
  }
}
function wire(a, c) {
  a.set("alr","yes"); c && (c = sigFn(decodeURIComponent(c)));
  var b;
  if ((b = a.get("n")) && (b = nArr[0](b), a.set("n", b))) {}
}
"#;
        let cipher = PlayerCipher::from_player_js(js);
        assert!(cipher.has_sig());
        assert!(cipher.has_n());

        let raw_cipher = "s=12345&sp=sig&url=https%3A%2F%2Frr1.googlevideo.com%2Fvideoplayback%3Fitag%3D140%26n%3Dabcd";
        let resolved = cipher.resolve_format_url(None, Some(raw_cipher)).unwrap();
        let parsed = Url::parse(&resolved).unwrap();
        let map: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        // "12345" -> reverse "54321" -> splice(0, 1) -> "4321"
        assert_eq!(map.get("sig").map(String::as_str), Some("4321"));
        // "abcd" -> reverse + "_ok" -> "dcba_ok"
        assert_eq!(map.get("n").map(String::as_str), Some("dcba_ok"));
        // second call hits n_cache
        assert_eq!(cipher.decipher_n("abcd").unwrap(), "dcba_ok");
    }

    #[test]
    fn deciphers_modern_global_table_two_arg_sig_and_anchor_n() {
        let js = r#"
var _yt_player={};(function(g){var window=this;
var T="padding_entry_one;padding_entry_two;split;join;alr;yes;n;enhanced_except_999".split(";");
var hx={rev:function(a){a.reverse();}};
var sg=function(flag,a){
  a=a[T[2]]("");
  if(flag===29){hx.rev(a);}
  return a[T[3]]("");
};
var nf=function(a){
  try{return a+"Z";}catch(e){return T[7]+a;}
};
a.set(T[4],T[5]);c&&(c=sg(29,decodeURIComponent(c)));
})();
"#;
        let cipher = PlayerCipher::from_player_js(js);
        assert!(cipher.has_sig());
        assert!(cipher.has_n());

        let raw_cipher =
            "s=hello&sp=sig&url=https%3A%2F%2Frr1.googlevideo.com%2Fvideoplayback%3Fn%3Dxyz";
        let resolved = cipher.resolve_format_url(None, Some(raw_cipher)).unwrap();
        let parsed = Url::parse(&resolved).unwrap();
        let map: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(map.get("sig").map(String::as_str), Some("olleh"));
        assert_eq!(map.get("n").map(String::as_str), Some("xyzZ"));
    }

    #[test]
    fn deciphers_live_style_signature_call_with_two_numeric_prefix_args() {
        let js = r#"
var prefix=1;values="padding;split;join;reverse;alr;yes;n".split(";");
var ops={reverse:function(a){a.reverse();}};
var transform=function(mode, seed, value) {
  value=value[values[1]]("");
  ops[values[3]](value);
  return value[values[2]]("");
};
function wire(a,c) {
  a.set("alr","yes"); c&&(c=transform(2,5961,decodeURIComponent(c)));
}
"#;
        let cipher = PlayerCipher::from_player_js(js);
        assert!(cipher.has_sig(), "{}", cipher.diagnostic());
        assert_eq!(cipher.decipher_signature("sample").unwrap(), "elpmas");
    }

    #[test]
    fn signature_helper_extraction_ignores_local_one_letter_bindings() {
        let js = r#"
var values="split;join;reverse;push;alr;yes;n".split(";");
var transform=function(mode,seed,value){
  var m=value[values[0]](""),p=[];
  m[values[2]]();
  p[values[3]](m);
  return m[values[1]]("");
};
var p={isJspb:d};var m={isJspb:d};
function wire(a,c){a.set("alr","yes");c&&(c=transform(2,5961,decodeURIComponent(c)));}
"#;
        let cipher = PlayerCipher::from_player_js(js);
        assert!(cipher.has_sig(), "{}", cipher.diagnostic());
        assert_eq!(cipher.decipher_signature("sample").unwrap(), "elpmas");
    }

    #[test]
    fn direct_url_still_transforms_n_when_available() {
        let js = r#"
var nf = function(a) {
  try { return "N_" + a; } catch (e) { return "enhanced_except_1" + a; }
};
"#;
        let cipher = PlayerCipher::from_player_js(js);
        assert!(!cipher.has_sig());
        assert!(cipher.has_n());

        let resolved = cipher
            .resolve_format_url(
                Some("https://rr1.googlevideo.com/videoplayback?itag=140&n=raw1"),
                None,
            )
            .unwrap();
        assert!(resolved.contains("n=N_raw1"));
    }

    #[test]
    fn deciphers_xor_dispatched_n_solver_with_sentinel_and_closure() {
        let js = r#"
;T="pad0{split{pad2{join{undefined{pad5{pad6{".split("{");
var SENTINEL=42;
var helperFn=function(arr){arr.reverse();};
var dispatch=function(a,b,c){
  var e=b^a;
  if(a===1)a:{
    var f=c[T[e^1]](T[e^7]),h=[helperFn,f];
    if(typeof SENTINEL===T[e^4]){var k=c;break a}
    try{h[0](h[1])}catch(l){k="err_"+c;break a}
    k=f[T[e^3]](T[e^7]);
  }
  return k;
};
"#;
        let cipher = PlayerCipher::from_player_js(js);
        assert!(cipher.has_n(), "{}", cipher.diagnostic());
        assert_eq!(cipher.decipher_n("abcde").unwrap(), "edcba");
    }

    #[tokio::test]
    #[ignore = "downloads the current YouTube Music player script"]
    async fn live_player_script_deciphers_signature_and_n() {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("HTTP client");
        let html = client
            .get("https://music.youtube.com/")
            .header(
                reqwest::header::USER_AGENT,
                crate::youtube::client::YouTubeClient::WEB_USER_AGENT,
            )
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
            .send()
            .await
            .expect("YouTube Music page")
            .error_for_status()
            .expect("successful YouTube Music page response")
            .text()
            .await
            .expect("YouTube Music page body");
        let js_path = Regex::new(r#""jsUrl"\s*:\s*"([^"]+)""#)
            .expect("js URL regex")
            .captures(&html)
            .map(|capture| capture[1].replace("\\/", "/"))
            .expect("player js URL");
        let js_url = if js_path.starts_with("http") {
            js_path
        } else {
            format!("https://music.youtube.com{js_path}")
        };
        let js = client
            .get(js_url)
            .header(
                reqwest::header::USER_AGENT,
                crate::youtube::client::YouTubeClient::WEB_USER_AGENT,
            )
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
            .send()
            .await
            .expect("player script")
            .error_for_status()
            .expect("successful player script response")
            .text()
            .await
            .expect("player script body");
        let cipher = PlayerCipher::from_player_js(&js);
        assert!(cipher.has_sig(), "{}", cipher.diagnostic());
        let deciphered_sig = cipher
            .decipher_signature("sample_signature")
            .expect("live signature solver");
        assert_ne!(deciphered_sig, "sample_signature");
        assert!(!deciphered_sig.starts_with("enhanced_except_"));
        assert!(cipher.has_n(), "{}", cipher.diagnostic());
        let deciphered_n = cipher.decipher_n("sample_n").expect("live n solver");
        assert_ne!(deciphered_n, "sample_n");
        assert!(!deciphered_n.starts_with("enhanced_except_"));
    }
}

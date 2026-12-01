//! Receipt Line — a four-agent checking line (Zyrelyx build).
//! Gather -> Check -> Challenge -> Summarize.
//! Every handoff is structured data; every run leaves an ordered
//! receipt trace a judge can re-run and re-check. Std-only.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

// ---------- data ----------
#[derive(Debug, Clone, PartialEq)]
struct Source { name: String, text: String }
#[derive(Debug, Clone)]
struct Packet { claim: String, statements: Vec<String>, sources: Vec<Source> }
#[derive(Debug, Clone, PartialEq)]
enum Verdict { Supported, Unverified, Challenged }
#[derive(Debug, Clone)]
struct Checked { statement: String, verdict: Verdict, passage: String, source: String, note: String }
#[derive(Debug, Clone)]
struct Trace { seq: u32, stage: String, event: String }
struct Ledger { entries: Vec<Trace>, next: u32 }
impl Ledger {
    fn new() -> Self { Ledger { entries: Vec::new(), next: 1 } }
    fn log(&mut self, stage: &str, event: String) {
        let seq = self.next; self.next += 1;
        self.entries.push(Trace { seq, stage: stage.into(), event });
    }
}

// ---------- helpers ----------
fn words(s: &str) -> BTreeSet<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 3).map(|w| w.to_string()).collect()
}
fn numbers(s: &str) -> Vec<String> {
    // ',' stays inside a token so a grouped figure like 9,999 reads as
    // one figure; commas are stripped so 9,999 and 9999 compare equal.
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '%' || c == ','))
        .map(|t| t.replace(',', ""))
        .filter(|t| t.chars().any(|c| c.is_ascii_digit()) && t.len() > 1)
        .collect()
}
fn sentences(s: &str) -> Vec<String> {
    s.split(|c| c == '.' || c == '!' || c == '?')
        .map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn json_esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

// ---------- Agent 1: Gather ----------
fn gather(claim: &str, sources: Vec<Source>, led: &mut Ledger) -> Result<Packet, String> {
    if claim.trim().is_empty() {
        led.log("Gather", "rejected: empty claim (named reason, nothing dropped silently)".into());
        return Err("empty claim".into());
    }
    if sources.is_empty() {
        led.log("Gather", "rejected: no sources supplied".into());
        return Err("no sources".into());
    }
    let mut live = Vec::new();
    for s in sources {
        if s.text.trim().is_empty() {
            // dead-source path: named in the trace, claim proceeds marked
            led.log("Gather", format!("dead source '{}' marked unavailable; its claims will stand unverified, never guessed", s.name));
        } else { live.push(s); }
    }
    let stmts = sentences(claim);
    led.log("Gather", format!("packet built: {} statement(s), {} live source(s)", stmts.len(), live.len()));
    Ok(Packet { claim: claim.into(), statements: stmts, sources: live })
}

// ---------- Agent 2: Check ----------
fn check_one(stmt: &str, sources: &[Source]) -> Checked {
    let sw = words(stmt);
    let mut best: Option<(usize, String, String)> = None; // (overlap, passage, source)
    for src in sources {
        for sent in sentences(&src.text) {
            let overlap = sw.intersection(&words(&sent)).count();
            if overlap >= 2 && best.as_ref().map_or(true, |(b, _, _)| overlap > *b) {
                best = Some((overlap, sent, src.name.clone()));
            }
        }
    }
    match best {
        Some((_, passage, source)) => Checked {
            statement: stmt.into(), verdict: Verdict::Supported,
            passage, source, note: "verdict rests on the quoted passage".into(),
        },
        None => Checked {
            statement: stmt.into(), verdict: Verdict::Unverified,
            passage: String::new(), source: String::new(),
            note: "no source passage supports this statement".into(),
        },
    }
}
fn check(p: &Packet, led: &mut Ledger) -> Vec<Checked> {
    let out: Vec<Checked> = p.statements.iter().map(|s| check_one(s, &p.sources)).collect();
    for c in &out {
        led.log("Check", format!("{:?}: {}", c.verdict, c.statement));
    }
    out
}

// ---------- Agent 3: Challenge ----------
fn challenge(p: &Packet, checked: &mut Vec<Checked>, led: &mut Ledger) {
    let all_source_text: String = p.sources.iter().map(|s| s.text.clone()).collect::<Vec<_>>().join(" ");
    // Source figures go through the same numbers() normalisation as claim
    // figures, so a grouped figure (1,240) matches its ungrouped twin on
    // both sides of the comparison.
    let source_numbers: std::collections::BTreeSet<String> = numbers(&all_source_text).into_iter().collect();
    for c in checked.iter_mut() {
        // Attack 1: any figure in the statement that appears in no source.
        let stray: Vec<String> = numbers(&c.statement).into_iter()
            .filter(|n| !source_numbers.contains(n)).collect();
        if !stray.is_empty() && c.verdict == Verdict::Supported {
            led.log("Challenge", format!("figure(s) {:?} appear in no source; sending back to Check once", stray));
            // one bounded re-check, per spec
            let again = check_one(&c.statement, &p.sources);
            if again.verdict == Verdict::Supported {
                *c = Checked { verdict: Verdict::Challenged, note: format!("figure(s) {:?} unsupported by any source", stray), ..again };
                led.log("Challenge", "re-check still cannot source the figure; statement stands Challenged".into());
            }
        }
        // Attack 2: negation flip — source says "not <key word>" of a supported claim.
        if c.verdict == Verdict::Supported {
            let low = all_source_text.to_lowercase();
            for w in words(&c.statement) {
                if low.contains(&format!("not {}", w)) || low.contains(&format!("never {}", w)) {
                    c.verdict = Verdict::Challenged;
                    c.note = format!("a source negates '{}'", w);
                    led.log("Challenge", format!("negation found for '{}'; statement Challenged", w));
                    break;
                }
            }
        }
    }
    let n = checked.iter().filter(|c| c.verdict == Verdict::Challenged).count();
    led.log("Challenge", format!("challenge complete: {} statement(s) challenged", n));
}

// ---------- Agent 4: Summarize ----------
fn summarize(checked: &[Checked], led: &mut Ledger) -> String {
    let sup = checked.iter().filter(|c| c.verdict == Verdict::Supported).count();
    let out = format!(
        "{} of {} statement(s) are supported by a quoted source passage. {}",
        sup, checked.len(),
        if sup == checked.len() { "Nothing in the claim outruns its sources." }
        else { "The rest stand marked — unverified or challenged — never smoothed over." });
    led.log("Summarize", "plain summary written with the receipt ledger attached".into());
    out
}

// ---------- pipeline ----------
fn run_line(claim: &str, sources: Vec<Source>) -> (String, Vec<Checked>, Vec<Trace>, Result<(), String>) {
    let mut led = Ledger::new();
    match gather(claim, sources, &mut led) {
        Err(e) => (String::new(), Vec::new(), led.entries, Err(e)),
        Ok(p) => {
            let mut checked = check(&p, &mut led);
            challenge(&p, &mut checked, &mut led);
            let summary = summarize(&checked, &mut led);
            (summary, checked, led.entries, Ok(()))
        }
    }
}
fn trace_json(entries: &[Trace]) -> String {
    let items: Vec<String> = entries.iter()
        .map(|t| format!("{{\"seq\":{},\"stage\":\"{}\",\"event\":\"{}\"}}", t.seq, t.stage, json_esc(&t.event)))
        .collect();
    format!("[{}]", items.join(","))
}

// ---------- demo fixtures ----------
fn demo_cases() -> Vec<(&'static str, Vec<Source>)> {
    vec![
        ("The reservoir holds 40 litres. The pump runs at night.",
         vec![Source { name: "manual".into(), text: "The reservoir holds 40 litres when full. The pump runs at night to save power.".into() }]),
        ("The reservoir holds 90 litres. The fee is 12 percent.",
         vec![Source { name: "manual".into(), text: "The reservoir holds 40 litres when full.".into() },
              Source { name: "dead-link".into(), text: String::new() }]),
    ]
}

// ---------- web ----------
fn url_decode(s: &str) -> String {
    let b = s.as_bytes(); let mut out = Vec::new(); let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("00");
                out.push(u8::from_str_radix(h, 16).unwrap_or(b' ')); i += 3;
            }
            c => { out.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn field(body: &str, key: &str) -> String {
    for pair in body.split('&') {
        let mut it = pair.splitn(2, '=');
        if it.next() == Some(key) { return url_decode(it.next().unwrap_or("")); }
    }
    String::new()
}
const PAGE: &str = "<!doctype html><title>Receipt Line</title><h1>Receipt Line</h1>\
<p>Paste a claim and its sources. Four agents check it in order — Gather, Check, Challenge, Summarize — and every run leaves receipts.</p>\
<form method='post' action='/run'><p><textarea name='claim' rows='4' cols='70' placeholder='Claim, one or more sentences'></textarea></p>\
<p><textarea name='sources' rows='6' cols='70' placeholder='Sources, one per line as: name | text'></textarea></p>\
<p><button type='submit'>Run the line</button></p></form>";

fn serve(port: u16) {
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind");
    println!("receipt-line serving on http://0.0.0.0:{}", port);
    for stream in listener.incoming() {
        let mut s = match stream { Ok(s) => s, Err(_) => continue };
        let mut reader = BufReader::new(s.try_clone().unwrap());
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() { continue; }
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).is_err() || h.trim().is_empty() { break; }
            if h.to_lowercase().starts_with("content-length:") {
                len = h.split(':').nth(1).map(|v| v.trim().parse().unwrap_or(0)).unwrap_or(0);
            }
        }
        let mut body = vec![0u8; len];
        if len > 0 { let _ = reader.read_exact(&mut body); }
        let body = String::from_utf8_lossy(&body).into_owned();
        let html = if line.starts_with("POST /run") {
            let claim = field(&body, "claim");
            let sources: Vec<Source> = field(&body, "sources").lines().filter(|l| !l.trim().is_empty())
                .map(|l| { let mut it = l.splitn(2, '|');
                    Source { name: it.next().unwrap_or("source").trim().into(), text: it.next().unwrap_or("").trim().into() } })
                .collect();
            let (summary, checked, entries, _) = run_line(&claim, sources);
            let rows: Vec<String> = checked.iter().map(|c|
                format!("<li><b>{:?}</b> — {} <i>{}</i></li>", c.verdict, esc(&c.statement), esc(&c.note))).collect();
            let trace: Vec<String> = entries.iter().map(|t|
                format!("<li>{}. [{}] {}</li>", t.seq, t.stage, esc(&t.event))).collect();
            format!("<!doctype html><title>Receipt Line — result</title><h1>Result</h1><p>{}</p><ul>{}</ul><h2>Receipts</h2><ol>{}</ol><p><a href='/'>Run another</a></p>",
                esc(&summary), rows.join(""), trace.join(""))
        } else { PAGE.to_string() };
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}", html.len(), html);
        let _ = s.write_all(resp.as_bytes());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && args[1] == "serve" {
        let port = args.get(2).and_then(|p| p.parse().ok()).unwrap_or_else(|| {
            std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787)
        });
        serve(port);
        return;
    }
    // default: demo — one clean run, one broken claim caught live
    for (claim, sources) in demo_cases() {
        let (summary, checked, entries, _) = run_line(claim, sources);
        println!("CLAIM: {}", claim);
        println!("SUMMARY: {}", summary);
        for c in &checked { println!("  {:?} — {} ({})", c.verdict, c.statement, c.note); }
        println!("TRACE: {}", trace_json(&entries));
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn src(name: &str, text: &str) -> Source { Source { name: name.into(), text: text.into() } }

    #[test]
    fn clean_claim_is_supported() {
        let (_, checked, _, ok) = run_line("The reservoir holds 40 litres.",
            vec![src("manual", "The reservoir holds 40 litres when full.")]);
        assert!(ok.is_ok());
        assert_eq!(checked[0].verdict, Verdict::Supported);
        assert!(checked[0].passage.contains("40 litres"));
    }
    #[test]
    fn wrong_figure_is_challenged() {
        let (_, checked, _, _) = run_line("The reservoir holds 90 litres.",
            vec![src("manual", "The reservoir holds 40 litres when full. The reservoir holds steady pressure.")]);
        assert_eq!(checked[0].verdict, Verdict::Challenged);
    }
    #[test]
    fn grouped_figure_matches_on_both_sides() {
        // Claim grouped, source ungrouped — and the reverse — both Supported.
        let (_, checked, _, _) = run_line("The bridge carried 1,240 cars in March.",
            vec![src("toll log", "The bridge carried 1240 cars in March by the toll count.")]);
        assert_eq!(checked[0].verdict, Verdict::Supported);
        let (_, checked, _, _) = run_line("The bridge carried 1240 cars in March.",
            vec![src("toll log", "The bridge carried 1,240 cars in March by the toll count.")]);
        assert_eq!(checked[0].verdict, Verdict::Supported);
        // A grouped figure no source carries is still Challenged, whole.
        let (_, checked, _, _) = run_line("The bridge carried 9,999 cars in March.",
            vec![src("toll log", "The bridge carried 1,240 cars in March by the toll count.")]);
        assert_eq!(checked[0].verdict, Verdict::Challenged);
        assert!(checked[0].note.contains("9999"));
    }
    #[test]
    fn dead_source_marks_unverified_never_guessed() {
        let (_, checked, entries, _) = run_line("The fee is 12 percent.",
            vec![src("dead", "")]);
        assert_eq!(checked[0].verdict, Verdict::Unverified);
        assert!(entries.iter().any(|t| t.event.contains("dead source")));
    }
    #[test]
    fn empty_claim_is_rejected_with_a_named_reason() {
        let (_, _, entries, res) = run_line("  ", vec![src("m", "Some text here.")]);
        assert!(res.is_err());
        assert!(entries.iter().any(|t| t.event.contains("empty claim")));
    }
    #[test]
    fn trace_is_ordered_and_complete() {
        let (_, _, entries, _) = run_line("The pump runs at night.",
            vec![src("manual", "The pump runs at night to save power.")]);
        assert!(entries.windows(2).all(|w| w[0].seq < w[1].seq));
        assert!(entries.iter().any(|t| t.stage == "Challenge"));
        assert!(entries.iter().any(|t| t.stage == "Summarize"));
    }
}

//! How much of your plan with other AI tools is used, beside Claude's (claude.rs): ChatGPT's Codex,
//! GitHub Copilot and Google's Antigravity. Each is asked with the sign-in its own tool keeps on
//! this PC, only for this, and only once it's switched on (Settings > AI usage). A sign-in is never
//! renewed or changed here: that's for the tool it belongs to, which connect.rs has do it. As gently as Claude: every 3 minutes
//! while its page is open, else every 10 (`every`), and much less after "too many requests".
//! Numbers that are shown were fetched by us; nothing is kept on disk.
//!
//! The addresses of the first two aren't documented; an answer that can't be read shows as no
//! connection. Google forbids its sign-in in other programs but lets them run its own tool, so
//! only that is asked, by a documented command.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::claude::{self, field, State};
use crate::connect;
use crate::settings::Part;
use crate::gfx::Icon;
use crate::when;

/// There are new numbers (to the notch).
pub(crate) const WM_AI: u32 = WM_APP + 50;
/// A service's own tool gets this long to answer.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Who {
    Claude,
    Codex,
    Copilot,
    Antigravity,
}

/// (who, its name in the settings file, its name, its colour and its sign)
pub(crate) const ALL: [(Who, &str, &str, u32, Icon); 4] = [
    (Who::Claude, "claude", "Claude", 0xD97757, Icon::Star),
    (Who::Codex, "codex", "Codex", 0x19C39C, Icon::Code),
    (Who::Copilot, "copilot", "Copilot", 0xA371F7, Icon::Pilot),
    (Who::Antigravity, "antigravity", "Antigravity", 0x4285F4, Icon::Arch),
];

impl Who {
    pub(crate) fn about(self) -> (&'static str, u32, Icon) {
        let one = ALL.iter().find(|a| a.0 == self).unwrap_or(&ALL[0]);
        (one.2, one.3, one.4)
    }

    /// The switch for its limits in place of the clock.
    pub(crate) fn bar(self) -> Part {
        match self {
            Who::Claude => Part::ClaudeBar,
            Who::Codex => Part::CodexBar,
            Who::Copilot => Part::CopilotBar,
            Who::Antigravity => Part::AntigravityBar,
        }
    }
}

/// Whose app that program is. Copilot is mostly used in VS Code. Codex' is a Store app, and what it's
/// called isn't said anywhere: so by its folder too.
pub(crate) fn whose_app(path: &str) -> Option<Who> {
    let path = path.to_lowercase();
    let name = path.rsplit(['\\', '/']).next()?.strip_suffix(".exe")?;
    match name {
        "claude" => Some(Who::Claude),
        "antigravity" => Some(Who::Antigravity),
        "code" | "github copilot" | "github-copilot" | "copilot-app" => Some(Who::Copilot),
        "codex" => Some(Who::Codex),
        _ if path.contains("\\openai.codex_") => Some(Who::Codex),
        _ => None,
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Limit {
    pub(crate) name: String,
    /// 0 to 1, and when it starts over (Unix seconds; 0: not said).
    pub(crate) used: f32,
    pub(crate) reset: i64,
    /// How long it runs, s.
    pub(crate) len: i64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Plan {
    pub(crate) state: State,
    pub(crate) plan: String,
    pub(crate) updated: i64,
    pub(crate) limits: Vec<Limit>,
}

enum Say {
    /// These are switched on.
    Want(Vec<Who>),
    /// The page is open.
    Fast(bool),
    /// Game mode: ask nothing until it's over.
    Rest(bool),
    /// It was set up just now: ask it.
    Again(Who),
}

/// Is its tool on this PC? Settings wants to know at every frame, and looking through PATH takes
/// 1 ms: so it's looked for every 2 seconds.
pub(crate) fn has_tool(who: Who) -> bool {
    static SEEN: Mutex<Vec<(Who, Instant, bool)>> = Mutex::new(Vec::new());
    let Ok(mut seen) = SEEN.lock() else { return false };
    seen.retain(|s| s.1.elapsed() < Duration::from_secs(2));
    if let Some(s) = seen.iter().find(|s| s.0 == who) {
        return s.2;
    }
    let there = connect::find(who).is_some();
    seen.push((who, Instant::now(), there));
    there
}

/// Is there a sign-in, by looking on this PC only? Whether it still works shows once it's asked.
/// Takes a moment: Google's tool has to be started for it.
pub(crate) fn signed_in_now(who: Who) -> bool {
    match who {
        Who::Claude => claude::present(),
        Who::Codex => codex_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| codex_sign_in(&t).is_some()),
        Who::Copilot => copilot_token().is_some() || gh_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| gh_knows(&t)),
        Who::Antigravity => connect::find(who).is_some_and(|agy| agy_status(&agy) == Some(true)),
    }
}

/// What a sign-in is kept in, as it is now: it's no use asking again with one that was refused, or
/// without any, until this has changed. Google's isn't in a file.
pub(crate) fn mark(who: Who) -> Vec<Option<(std::time::SystemTime, u64)>> {
    let files = match who {
        Who::Codex => vec![codex_file()],
        Who::Copilot => ["apps.json", "hosts.json"].map(|f| Some(copilot_folder()?.join(f))).into_iter().chain([gh_file()]).collect(),
        Who::Claude => vec![claude::creds_path()],
        Who::Antigravity => Vec::new(),
    };
    files.into_iter().map(|f| std::fs::metadata(f?).ok().and_then(|m| Some((m.modified().ok()?, m.len())))).collect()
}

/// Asks nothing, and has no thread, until something is switched on.
#[derive(Default)]
pub(crate) struct Monitor {
    say: Option<Sender<Say>>,
    plans: Arc<Mutex<HashMap<Who, Plan>>>,
}

impl Monitor {
    /// Made-up numbers.
    #[cfg(test)]
    pub(crate) fn put(&self, who: Who, plan: Plan) {
        self.plans.lock().unwrap().insert(who, plan);
    }

    pub(crate) fn want(&mut self, who: &[Who], notify: HWND) {
        let who: Vec<Who> = who.iter().copied().filter(|w| *w != Who::Claude).collect();
        if who.is_empty() && self.say.is_none() {
            return;
        }
        // Once there it stays, asking nothing: it knows who said "too many", and when.
        if self.say.is_none() {
            let (say, said) = channel();
            let (plans, notify) = (self.plans.clone(), notify.0 as isize);
            let _ = std::thread::Builder::new().name("ai".into()).spawn(move || run(&said, &plans, notify));
            self.say = Some(say);
        }
        if let Some(say) = &self.say {
            let _ = say.send(Say::Want(who));
        }
    }

    pub(crate) fn set_fast(&self, fast: bool) {
        if let Some(say) = &self.say {
            let _ = say.send(Say::Fast(fast));
        }
    }

    /// It has a sign-in now: ask with it, and say so meanwhile.
    pub(crate) fn again(&self, who: Who) {
        if let Ok(mut plans) = self.plans.lock() {
            plans.insert(who, Plan::default());
        }
        if let Some(say) = &self.say {
            let _ = say.send(Say::Again(who));
        }
    }

    pub(crate) fn rest(&self, on: bool) {
        if let Some(say) = &self.say {
            let _ = say.send(Say::Rest(on));
        }
    }

    pub(crate) fn get(&self, who: Who) -> Plan {
        self.plans.lock().ok().and_then(|p| p.get(&who).cloned()).unwrap_or_default()
    }
}

/// How long until it's asked again. Antigravity less often: it's a program to start each time, and
/// Google wants no busy loops around it.
fn every(who: Who, fast: bool, strikes: u32) -> Duration {
    claude::poll_every(fast, strikes) * if who == Who::Antigravity { 3 } else { 1 }
}

/// Without a sign-in, look for one this often while the page is open: you may be signing in just
/// now, and nobody should wait for the next time it'd be asked.
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 10_000 });

/// How it went the last time.
struct Asked {
    at: Instant,
    /// How often in a row it said "too many".
    strikes: u32,
    /// There was no sign-in, or it was refused: what it was kept in then.
    without: Option<Vec<Option<(std::time::SystemTime, u64)>>>,
}

impl Asked {
    /// How long until it's asked again.
    fn left(&self, who: Who, fast: bool) -> Duration {
        let period = match &self.without {
            // Its own tool only looks on this PC.
            Some(_) if who == Who::Antigravity && fast => LOOK,
            Some(was) if *was != mark(who) => Duration::ZERO,
            _ => every(who, fast, self.strikes),
        };
        period.saturating_sub(self.at.elapsed())
    }

    /// ...and until it's worth a look whether that has changed.
    fn wake(&self, who: Who, fast: bool) -> Duration {
        let left = self.left(who, fast);
        if self.without.is_some() && fast { left.min(LOOK) } else { left }
    }
}

fn run(said: &Receiver<Say>, plans: &Mutex<HashMap<Who, Plan>>, notify: isize) {
    let (mut want, mut fast, mut rests) = (Vec::new(), false, false);
    let mut asked: HashMap<Who, Asked> = HashMap::new();
    loop {
        for who in want.iter().filter(|_| !rests) {
            let strikes = asked.get(who).map_or(0, |a| a.strikes);
            if asked.get(who).is_some_and(|a| !a.left(*who, fast).is_zero()) {
                continue;
            }
            let now = mark(*who);
            let answer = match who {
                Who::Claude => continue, // by claude.rs
                Who::Codex => ask_codex(),
                Who::Copilot => ask_copilot(),
                Who::Antigravity => ask_antigravity(),
            };
            let strikes = if answer == Answer::Limited { (strikes + 1).min(4) } else { 0 };
            asked.insert(*who, Asked { at: Instant::now(), strikes, without: (answer == Answer::NoLogin).then_some(now) });
            if let Ok(mut plans) = plans.lock() {
                let plan = plans.entry(*who).or_default();
                *plan = after(plan, answer, when::unix_now());
            }
            // SAFETY: a plain message; a window that's gone just fails.
            let _ = unsafe { PostMessageW(Some(HWND(notify as *mut _)), WM_AI, WPARAM(0), LPARAM(0)) };
        }
        let next = want.iter().filter(|_| !rests).filter_map(|w| Some(asked.get(w)?.wake(*w, fast))).min();
        match said.recv_timeout(next.unwrap_or(Duration::from_secs(3600)).max(Duration::from_millis(50))) {
            Ok(Say::Want(now)) => {
                // One switched off and on again is asked at once.
                asked.retain(|who, a| now.contains(who) || a.strikes > 0);
                want = now;
            }
            Ok(Say::Fast(on)) => fast = on,
            Ok(Say::Rest(on)) => rests = on,
            Ok(Say::Again(who)) => drop(asked.remove(&who)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[derive(PartialEq, Debug)]
enum Answer {
    Is(Plan),
    /// Not signed in, or no longer.
    NoLogin,
    /// Too many requests.
    Limited,
    /// No connection, or nothing we can read.
    Error,
}

/// What to show after an answer: without new numbers the last ones stay, and say how old they are.
fn after(was: &Plan, answer: Answer, now: i64) -> Plan {
    let mut plan = match answer {
        Answer::Is(plan) => Plan { updated: now, state: if plan.limits.is_empty() { State::NoLimits } else { State::Ok }, ..plan },
        Answer::NoLogin => Plan { state: State::NoLogin, ..Plan::default() },
        Answer::Limited if was.updated == 0 => Plan { state: State::Busy, ..was.clone() },
        Answer::Limited => was.clone(),
        Answer::Error => Plan { state: State::Error, ..was.clone() },
    };
    for l in &mut plan.limits {
        if l.reset > 0 && l.reset <= now {
            (l.used, l.reset) = (0.0, 0); // it has started over since
        }
    }
    plan
}

fn by_status(status: u32, read: impl FnOnce() -> Option<Plan>) -> Answer {
    match status {
        200 => read().map_or(Answer::Error, Answer::Is),
        401 => Answer::NoLogin,
        429 => Answer::Limited,
        _ => Answer::Error,
    }
}

/// The object `"key": {…}` in `json`, or the list `"key": […]`, whole.
fn object<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    whole(json.split_once(&format!("\"{key}\""))?.1.trim_start().strip_prefix(':')?.trim_start())
}

/// The object or list that `json` begins with.
fn whole(json: &str) -> Option<&str> {
    let (mut deep, mut text, mut skip) = (0, false, false);
    for (i, c) in json.char_indices() {
        match c {
            _ if skip => skip = false,
            '\\' if text => skip = true,
            '"' => text = !text,
            '{' | '[' if !text => deep += 1,
            '}' | ']' if !text => {
                deep -= 1;
                if deep == 0 {
                    return Some(&json[..=i]);
                }
            }
            _ if deep == 0 => return None, // null, or something else
            _ => {}
        }
    }
    None
}

/// The objects in a list of them.
fn items(mut list: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let from = &list[list.find('{')?..];
        let one = whole(from)?;
        list = &from[one.len()..];
        Some(one)
    })
}

fn number(json: &str, key: &str) -> Option<f64> {
    field(json, key)?.parse().ok()
}

fn capital(text: &str) -> String {
    let mut c = text.chars();
    c.next().map_or(String::new(), |first| first.to_uppercase().chain(c).collect())
}

// ---- Codex: ChatGPT's plan

fn codex_file() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")));
    Some(home?.join("auth.json"))
}

fn ask_codex() -> Answer {
    let Some(text) = codex_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return Answer::NoLogin };
    let Some((token, account)) = codex_sign_in(&text) else { return Answer::NoLogin };
    let account = account.map(|a| format!("ChatGPT-Account-ID: {a}\r\n")).unwrap_or_default();
    let headers = format!("Authorization: Bearer {token}\r\nAccept: application/json\r\n{account}");
    let Some((status, body)) = claude::https("GET", "chatgpt.com", "/backend-api/wham/usage", &headers, "") else { return Answer::Error };
    by_status(status, || codex_plan(&body))
}

/// The token and the account in Codex's file. None for a key: that has no plan.
fn codex_sign_in(text: &str) -> Option<(&str, Option<&str>)> {
    let tokens = object(text, "tokens")?;
    let clean = |t: &&str| !t.is_empty() && t.chars().all(|c| c.is_ascii_graphic());
    Some((field(tokens, "access_token").filter(clean)?, field(tokens, "account_id").filter(clean)))
}

fn codex_plan(json: &str) -> Option<Plan> {
    let plan = field(json, "plan_type").map(|p| if p == "prolite" { "Pro Lite".into() } else { capital(p) }).unwrap_or_default();
    let Some(limits) = object(json, "rate_limit") else {
        // A real answer without any, not an error page.
        return json.contains("\"rate_limit\"").then(|| Plan { plan, ..Default::default() });
    };
    let window = |key: &str| {
        let w = object(limits, key)?;
        let len = number(w, "limit_window_seconds").unwrap_or(0.0) as i64;
        // Seconds; an older form of it had milliseconds.
        let reset = number(w, "reset_at").unwrap_or(0.0) as i64;
        let reset = if reset > 10_000_000_000 { reset / 1000 } else { reset };
        Some(Limit { name: span(len), used: (number(w, "used_percent")? / 100.0).clamp(0.0, 1.0) as f32, reset, len })
    };
    Some(Plan { plan, limits: ["primary_window", "secondary_window"].into_iter().filter_map(window).collect(), ..Default::default() })
}

/// What a limit that runs this long is called.
fn span(secs: i64) -> String {
    match secs {
        0 => "Limit".into(),
        s if s == claude::WEEK_SECS => "Weekly".into(),
        s if s >= 28 * 86_400 => "Monthly".into(),
        s if s >= 86_400 => format!("{}-day", s / 86_400),
        s => format!("{}-hour session", (s + 1800) / 3600),
    }
}

// ---- GitHub Copilot

const COPILOT: &str = "copilot_internal/user";

fn copilot_folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("github-copilot"))
}

/// The sign-in Copilot's own plug-ins keep (JetBrains, Neovim, Vim).
fn copilot_token() -> Option<String> {
    let folder = copilot_folder()?;
    ["apps.json", "hosts.json"].iter().find_map(|f| {
        let text = std::fs::read_to_string(folder.join(f)).ok()?;
        github_token(&text).map(str::to_string)
    })
}

/// The one for github.com itself: a company's own server has one too, which is for nobody else.
fn github_token(text: &str) -> Option<&str> {
    text.split("\"github.com").skip(1).find_map(|after| {
        // "github.com" or "github.com:<app>", then what belongs to it.
        let after = after.strip_prefix('"').or_else(|| after.strip_prefix(':'))?;
        field(&after[..after.find('}')?], "oauth_token").filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_graphic()))
    })
}

/// Where GitHub's tool says who's signed in. (The sign-in itself Windows keeps for it.)
fn gh_file() -> Option<PathBuf> {
    let own = std::env::var_os("GH_CONFIG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    Some(own.or_else(|| Some(PathBuf::from(std::env::var_os("APPDATA")?).join("GitHub CLI")))?.join("hosts.yml"))
}

/// Is there someone for github.com itself in that file?
fn gh_knows(text: &str) -> bool {
    text.lines().skip_while(|l| l.trim_end() != "github.com:").skip(1).take_while(|l| l.starts_with(char::is_whitespace)).any(|l| l.trim_start().starts_with("user:"))
}

/// Runs a service's own tool, unseen, and waits for it. It uses its own sign-in, which we never
/// see. None if it can't be run or takes too long.
fn ended(tool: &mut Command) -> Option<Output> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let one = crate::helper::starting()?;
    let mut child = tool.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().ok()?;
    drop(one);
    let since = Instant::now();
    while child.try_wait().is_ok_and(|done| done.is_none()) {
        if since.elapsed() > PATIENCE {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    child.wait_with_output().ok()
}

fn ask_copilot() -> Answer {
    if let Some(token) = copilot_token() {
        let headers = format!("Authorization: token {token}\r\nAccept: application/json\r\n");
        let Some((status, body)) = claude::https("GET", "api.github.com", &format!("/{COPILOT}"), &headers, "") else { return Answer::Error };
        return by_status(status, || copilot_plan(&body));
    }
    let Some(gh) = connect::find(Who::Copilot) else { return Answer::NoLogin };
    let Some(out) = ended(Command::new(gh).args(["api", COPILOT])) else { return Answer::Error };
    if out.status.success() {
        return copilot_plan(&String::from_utf8_lossy(&out.stdout)).map_or(Answer::Error, Answer::Is);
    }
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let status = said.split_once("(HTTP ").and_then(|(_, n)| n.get(..3)?.parse().ok());
    // It ends with 4 if it has no sign-in.
    if out.status.code() == Some(4) { Answer::NoLogin } else { by_status(status.unwrap_or(0), || None) }
}

fn copilot_plan(json: &str) -> Option<Plan> {
    let sku = field(json, "access_type_sku").unwrap_or("");
    let plan = match field(json, "copilot_plan")? {
        _ if sku.contains("educational") => "Student".to_string(),
        _ if sku.contains("free") => "Free".to_string(),
        "individual" => "Pro".to_string(),
        "individual_pro" => "Pro+".to_string(),
        other => capital(&other.replace('_', " ")),
    };
    // "2027-01-01T00:00:00.000Z", or only the day.
    let date = ["quota_reset_date_utc", "limited_user_reset_date", "quota_reset_date"].iter().find_map(|k| field(json, k));
    let reset = date.and_then(|d| claude::iso_secs(&if d.len() == 10 { format!("{d}T00:00:00Z") } else { d.to_string() })).unwrap_or(0);
    let limit = |name: &str, used: f64| Limit { name: name.into(), used: used.clamp(0.0, 1.0) as f32, reset, len: month_before(reset) };
    let mut limits = Vec::new();
    if let Some(all) = object(json, "quota_snapshots") {
        // Since it's counted in credits, the same place has those.
        let name = if field(all, "token_based_billing") == Some("true") { "Credits" } else { "Premium requests" };
        for (key, name) in [("premium_interactions", name), ("chat", "Chat"), ("completions", "Completions")] {
            let Some(q) = object(all, key) else { continue };
            if field(q, "unlimited") != Some("true") && number(q, "entitlement").is_some_and(|n| n > 0.0) {
                limits.extend(number(q, "percent_remaining").map(|left| limit(name, 1.0 - left / 100.0)));
            }
        }
    }
    // The free plan says what's left, and how much there is in a month.
    if let (Some(left), Some(of)) = (object(json, "limited_user_quotas"), object(json, "monthly_quotas")) {
        for (key, name) in [("chat", "Chat"), ("completions", "Completions")] {
            if let (Some(left), Some(of)) = (number(left, key), number(of, key).filter(|n| *n > 0.0)) {
                limits.push(limit(name, 1.0 - left / of));
            }
        }
    }
    limits.truncate(3);
    Some(Plan { plan, limits, ..Default::default() })
}

/// How long the month ending at `reset` is, s.
fn month_before(reset: i64) -> i64 {
    let (y, m, _) = when::date(when::local(1970, 1, 1, reset - 1));
    crate::calendar::days_in(y, m) as i64 * when::DAY
}

// ---- Antigravity: Google's plan

/// Google's command line tool. In its own folder, so it doesn't take another for a project of yours;
/// and without updating itself, which is for you to start.
fn run_agy(agy: &Path, args: [&str; 2]) -> Option<Output> {
    ended(Command::new(agy).args(args).current_dir(agy.with_file_name("")).env("AGY_CLI_DISABLE_AUTO_UPDATE", "true"))
}

/// Is it signed in? This only looks. None: it can't say.
fn agy_status(agy: &Path) -> Option<bool> {
    match run_agy(agy, ["login", "--status"])?.status.code()? {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

fn ask_antigravity() -> Answer {
    let Some(agy) = connect::find(Who::Antigravity) else { return Answer::NoLogin };
    // Asked for the numbers without a sign-in, it might open the browser for one.
    match agy_status(&agy) {
        Some(true) => {}
        Some(false) => return Answer::NoLogin,
        None => return Answer::Error,
    }
    let Some(out) = run_agy(&agy, ["usage", "--json"]) else { return Answer::Error };
    agy_said(out.status.success(), &String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}

/// What came of asking it. Its complaints can have your address in them: they're only looked
/// through, never shown or kept.
fn agy_said(done: bool, out: &str, err: &str) -> Answer {
    if done {
        return antigravity_plan(out).map_or(Answer::Error, Answer::Is);
    }
    let said = format!("{out} {err}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    if has(&["sign in", "not logged in", "authentication required", "invalid_grant", "expired or revoked"]) {
        Answer::NoLogin
    } else if has(&["resource_exhausted", "too many requests", " 429"]) {
        Answer::Limited
    } else {
        Answer::Error
    }
}

/// Models share limits in groups, most with one for 5 hours and one for the week.
fn antigravity_plan(json: &str) -> Option<Plan> {
    if field(json, "status") != Some("SUCCESS") {
        return None;
    }
    let (mut limits, mut any) = (Vec::new(), false);
    for group in object(object(json, "command")?, "groups").into_iter().flat_map(items) {
        let Some(buckets) = object(group, "buckets") else { continue };
        // Without them, or the name found might be one of theirs.
        let own = group.replacen(buckets, "", 1);
        let name = field(&own, "name").unwrap_or("").trim_end_matches(" models").trim_end_matches(" Models").replace(" and ", "/");
        let from = limits.len();
        for b in items(buckets) {
            any = true;
            // One that's off, as the 5 hours are once the week is used up, or says nothing.
            let Some(left) = number(b, "remaining_fraction").filter(|_| field(b, "disabled") != Some("true")) else { continue };
            let (run, len) = match field(b, "window").unwrap_or("") {
                "5h" => ("5-hour", claude::SESSION_SECS),
                "weekly" => ("weekly", claude::WEEK_SECS),
                other => (other, 0),
            };
            // The year 1 or 1970 if nothing of it is used yet.
            let reset = field(b, "reset_time").and_then(claude::iso_secs).unwrap_or(0).max(0);
            limits.push(Limit { name: format!("{name} {run}").trim().into(), used: (1.0 - left).clamp(0.0, 1.0) as f32, reset, len });
        }
        limits[from..].sort_by_key(|l| l.len);
    }
    // Limits it says nothing about aren't the same as none.
    (!limits.is_empty() || !any).then(|| Plan { limits, ..Default::default() })
}

#[cfg(test)]
#[path = "tests/ai.rs"]
mod tests;

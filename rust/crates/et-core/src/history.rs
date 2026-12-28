//! Entity Tracker read-only API client, match classifier, Home Stats & streaks engine, and background poller.

use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, TimeZone};
use serde::Serialize;
use serde_json::Value;

pub const PALETTES: &[&str] = &["website", "mono", "cvd"];
pub const HISTORY_ROLES: &[&str] = &["all", "survivor", "killer"];
pub const STATS_PERIODS: &[&str] = &["all", "today", "week", "last-week", "month"];
pub const RECENT_ROLE_STRIP_LIMIT: usize = 12;
pub const DEFAULT_API_URL: &str = "https://api.entity-tracker.com";
pub const POLL_SECONDS: f64 = 45.0;

const NEUTRAL_OUTCOMES: &[&str] = &["canceled", "surrender_draw"];
const SURVIVOR_LOSS_OUTCOMES: &[&str] = &[
    "died",
    "bledout",
    "sacrificed",
    "dc",
    "ragequit",
    "surrender_loss",
];

#[derive(Debug, Clone)]
pub struct HistoryError {
    pub message: String,
    pub retry_after: f64,
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HistoryError {}

impl HistoryError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            retry_after: 0.0,
        }
    }

    pub fn with_retry(msg: impl Into<String>, retry_after: f64) -> Self {
        Self {
            message: msg.into(),
            retry_after,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryCell {
    pub match_id: String,
    pub role: String,
    pub result: String,
    pub day: Option<(i32, u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct HistorySnapshot {
    pub cells: Vec<HistoryCell>,
    pub status: String,
    pub has_token: bool,
}

impl HistorySnapshot {
    pub fn wins(&self) -> usize {
        self.cells.iter().filter(|c| c.result == "win").count()
    }
    pub fn draws(&self) -> usize {
        self.cells.iter().filter(|c| c.result == "draw").count()
    }
    pub fn losses(&self) -> usize {
        self.cells.iter().filter(|c| c.result == "loss").count()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct StreakInfo {
    pub current: usize,
    pub current_type: String,
    pub best: usize,
    pub worst: usize,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RoleSummary {
    pub matches: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub rate_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeStatsSnapshot {
    pub overall: StreakInfo,
    pub survivor_streak: StreakInfo,
    pub killer_streak: StreakInfo,
    pub survivor: RoleSummary,
    pub killer: RoleSummary,
    pub today_wins: usize,
    pub today_draws: usize,
    pub today_losses: usize,
    pub today_best_run: usize,
    pub recent_survivor: Vec<HistoryCell>,
    pub recent_killer: Vec<HistoryCell>,
    pub period: String,
    pub has_stats_scope: bool,
    pub status: String,
    pub has_token: bool,
}

impl Default for HomeStatsSnapshot {
    fn default() -> Self {
        Self {
            overall: StreakInfo::default(),
            survivor_streak: StreakInfo::default(),
            killer_streak: StreakInfo::default(),
            survivor: RoleSummary::default(),
            killer: RoleSummary::default(),
            today_wins: 0,
            today_draws: 0,
            today_losses: 0,
            today_best_run: 0,
            recent_survivor: Vec::new(),
            recent_killer: Vec::new(),
            period: "all".to_string(),
            has_stats_scope: false,
            status: String::new(),
            has_token: false,
        }
    }
}

pub fn normalize_token(raw: &str) -> String {
    let mut v = raw.trim();
    if v.len() >= 7 && v[..7].eq_ignore_ascii_case("bearer ") {
        v = v[7..].trim();
    }
    v.to_string()
}

pub fn is_header_safe_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

pub fn validate_api_url(url: &str) -> Result<String, HistoryError> {
    let base_raw = url.trim();
    let base = if base_raw.is_empty() {
        DEFAULT_API_URL
    } else {
        base_raw.trim_end_matches('/')
    };
    if let Some(rest) = base.strip_prefix("https://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        if !host.is_empty() {
            return Ok(base.to_string());
        }
    }
    if let Some(rest) = base.strip_prefix("http://") {
        let host_part = if let Some(after) = rest.strip_prefix('[') {
            after.split(']').next().unwrap_or("")
        } else {
            rest.split(['/', ':']).next().unwrap_or("")
        };
        let host = host_part.to_lowercase();
        if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
            return Ok(base.to_string());
        }
    }
    Err(HistoryError::new("API URL must use HTTPS (or localhost)."))
}

fn local_day(val: Option<&Value>) -> Option<(i32, u32, u32)> {
    let v = val?;
    if v.is_null() || v.is_boolean() {
        return None;
    }
    let num_opt = v
        .as_f64()
        .or_else(|| v.as_i64().map(|i| i as f64))
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()));
    if let Some(mut ts) = num_opt {
        if ts > 0.0 {
            if ts > 1e11 {
                ts /= 1000.0;
            }
            let secs = ts.trunc() as i64;
            let nanos = ((ts.fract()) * 1e9) as u32;
            if let chrono::LocalResult::Single(dt) = Local.timestamp_opt(secs, nanos) {
                return Some((dt.year(), dt.month(), dt.day()));
            }
        }
    }
    if let Some(s) = v.as_str() {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            let loc = dt.with_timezone(&Local);
            return Some((loc.year(), loc.month(), loc.day()));
        }
    }
    None
}

pub fn classify_match(row: &Value) -> Option<HistoryCell> {
    let obj = row.as_object()?;
    let outcome = obj.get("outcome").and_then(|v| v.as_str()).unwrap_or("");
    if NEUTRAL_OUTCOMES.contains(&outcome) {
        return None;
    }
    let role = obj
        .get("role")
        .and_then(|v| v.as_str())
        .or_else(|| obj.get("self_role").and_then(|v| v.as_str()))?;

    let result = match role {
        "survivor" => {
            let escaped = obj
                .get("escaped")
                .or_else(|| obj.get("self_escaped"))
                .and_then(|v| v.as_bool());
            if escaped == Some(true) || outcome == "escaped" {
                "win"
            } else if escaped == Some(false) || SURVIVOR_LOSS_OUTCOMES.contains(&outcome) {
                "loss"
            } else {
                return None;
            }
        }
        "killer" => {
            let kills_v = obj.get("kills").or_else(|| obj.get("self_kills"))?;
            if kills_v.is_boolean() || kills_v.is_null() {
                return None;
            }
            let kills = kills_v
                .as_i64()
                .or_else(|| kills_v.as_str().and_then(|s| s.parse::<i64>().ok()))?;
            if kills < 0 {
                return None;
            }
            let is_2v8 = obj.get("is_2v8").and_then(|v| v.as_bool()).unwrap_or(false)
                || obj.get("game_mode").and_then(|v| v.as_str()) == Some("Calamari");
            let half = if is_2v8 { 4 } else { 2 };
            if kills > half {
                "win"
            } else if kills == half {
                "draw"
            } else {
                "loss"
            }
        }
        _ => return None,
    };

    let match_id = obj
        .get("match_id")
        .and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default();

    Some(HistoryCell {
        match_id,
        role: role.to_string(),
        result: result.to_string(),
        day: local_day(obj.get("played_at")),
    })
}

pub fn parse_matches(payload: &Value, limit: usize) -> Vec<HistoryCell> {
    let Some(arr) = payload.get("matches").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let target = limit.max(1);
    let mut cells = Vec::new();
    for item in arr {
        if let Some(cell) = classify_match(item) {
            cells.push(cell);
            if cells.len() >= target {
                break;
            }
        }
    }
    cells
}

fn compute_streak(cells_newest_first: &[HistoryCell]) -> StreakInfo {
    if cells_newest_first.is_empty() {
        return StreakInfo::default();
    }
    let first_res = cells_newest_first[0].result.as_str();
    let mut current = 0usize;
    let mut current_type = String::new();
    if matches!(first_res, "win" | "loss") {
        current_type = first_res.to_string();
        for c in cells_newest_first {
            if c.result == first_res {
                current += 1;
            } else {
                break;
            }
        }
    }

    let mut best_win = 0usize;
    let mut worst_loss = 0usize;
    let mut run_win = 0usize;
    let mut run_loss = 0usize;
    for c in cells_newest_first.iter().rev() {
        match c.result.as_str() {
            "win" => {
                run_win += 1;
                run_loss = 0;
                if run_win > best_win {
                    best_win = run_win;
                }
            }
            "loss" => {
                run_loss += 1;
                run_win = 0;
                if run_loss > worst_loss {
                    worst_loss = run_loss;
                }
            }
            _ => {
                run_win = 0;
                run_loss = 0;
            }
        }
    }

    StreakInfo {
        current,
        current_type,
        best: best_win,
        worst: worst_loss,
    }
}

fn summarize_role(cells: &[HistoryCell]) -> RoleSummary {
    let total = cells.len();
    let wins = cells.iter().filter(|c| c.result == "win").count();
    let draws = cells.iter().filter(|c| c.result == "draw").count();
    let losses = cells.iter().filter(|c| c.result == "loss").count();
    let rate_pct = if total > 0 {
        Some(100.0 * wins as f64 / total as f64)
    } else {
        None
    };
    RoleSummary {
        matches: total,
        wins,
        draws,
        losses,
        rate_pct,
    }
}

pub fn compute_stats_from_matches(
    cells: &[HistoryCell],
    period: &str,
    today_override: Option<(i32, u32, u32)>,
    has_token: bool,
    status: &str,
) -> HomeStatsSnapshot {
    let surv_cells: Vec<HistoryCell> = cells
        .iter()
        .filter(|c| c.role == "survivor")
        .cloned()
        .collect();
    let kill_cells: Vec<HistoryCell> = cells
        .iter()
        .filter(|c| c.role == "killer")
        .cloned()
        .collect();

    let today = today_override.unwrap_or_else(|| {
        let now = Local::now();
        (now.year(), now.month(), now.day())
    });

    let today_cells: Vec<HistoryCell> = cells
        .iter()
        .filter(|c| c.day == Some(today))
        .cloned()
        .collect();
    let today_wins = today_cells.iter().filter(|c| c.result == "win").count();
    let today_draws = today_cells.iter().filter(|c| c.result == "draw").count();
    let today_losses = today_cells.iter().filter(|c| c.result == "loss").count();
    let today_best = compute_streak(&today_cells).best;

    HomeStatsSnapshot {
        overall: compute_streak(cells),
        survivor_streak: compute_streak(&surv_cells),
        killer_streak: compute_streak(&kill_cells),
        survivor: summarize_role(&surv_cells),
        killer: summarize_role(&kill_cells),
        today_wins,
        today_draws,
        today_losses,
        today_best_run: today_best,
        recent_survivor: surv_cells
            .into_iter()
            .take(RECENT_ROLE_STRIP_LIMIT)
            .collect(),
        recent_killer: kill_cells
            .into_iter()
            .take(RECENT_ROLE_STRIP_LIMIT)
            .collect(),
        period: if STATS_PERIODS.contains(&period) {
            period.to_string()
        } else {
            "all".to_string()
        },
        has_stats_scope: false,
        status: status.to_string(),
        has_token,
    }
}

fn safe_usize(v: Option<&Value>, default: usize) -> usize {
    let Some(val) = v else {
        return default;
    };
    if val.is_boolean() || val.is_null() {
        return default;
    }
    val.as_u64()
        .map(|n| n as usize)
        .or_else(|| val.as_i64().map(|n| n.max(0) as usize))
        .or_else(|| val.as_f64().map(|f| f.max(0.0) as usize))
        .unwrap_or(default)
}

fn safe_rate_pct(v: Option<&Value>) -> Option<f64> {
    let val = v?;
    if val.is_boolean() || val.is_null() {
        return None;
    }
    let num = val
        .as_f64()
        .or_else(|| val.as_i64().map(|i| i as f64))
        .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))?;
    if num < 0.0 {
        return None;
    }
    if num <= 1.0 {
        Some((num * 100.0).clamp(0.0, 100.0))
    } else {
        Some(num.clamp(0.0, 100.0))
    }
}

fn merge_streak_dict(raw: Option<&Value>, fallback: &StreakInfo) -> StreakInfo {
    let Some(obj) = raw.and_then(|v| v.as_object()) else {
        return fallback.clone();
    };
    let cur = safe_usize(obj.get("current"), fallback.current);
    let mut ctype = obj
        .get("currentType")
        .or_else(|| obj.get("current_type"))
        .or_else(|| obj.get("type"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| fallback.current_type.clone());
    if !matches!(ctype.as_str(), "win" | "loss") {
        ctype = if cur > 0 {
            fallback.current_type.clone()
        } else {
            String::new()
        };
    }

    let best_raw = obj
        .get("best")
        .or_else(|| obj.get("bestWin"))
        .or_else(|| obj.get("best_win"))
        .or_else(|| obj.get("highest"));
    let mut best = safe_usize(best_raw, fallback.best);
    if best_raw.is_none() && best < fallback.best {
        best = fallback.best;
    }

    let worst_raw = obj
        .get("worst")
        .or_else(|| obj.get("worstLoss"))
        .or_else(|| obj.get("worst_loss"))
        .or_else(|| obj.get("lowest"));
    let worst = if worst_raw.is_some() {
        safe_usize(worst_raw, fallback.worst)
    } else {
        fallback.worst
    };

    StreakInfo {
        current: cur,
        current_type: ctype,
        best,
        worst,
    }
}

fn merge_role_dict(raw: Option<&Value>, fallback: &RoleSummary) -> RoleSummary {
    let Some(obj) = raw.and_then(|v| v.as_object()) else {
        return fallback.clone();
    };
    let matches = safe_usize(
        obj.get("matches")
            .or_else(|| obj.get("trials"))
            .or_else(|| obj.get("total")),
        fallback.matches,
    );
    let wins = safe_usize(
        obj.get("wins")
            .or_else(|| obj.get("escaped"))
            .or_else(|| obj.get("escapes")),
        fallback.wins,
    );
    let draws = safe_usize(obj.get("draws"), fallback.draws);
    let losses = safe_usize(obj.get("losses"), fallback.losses);
    let rate_raw = obj
        .get("escape_rate")
        .or_else(|| obj.get("escapeRate"))
        .or_else(|| obj.get("win_rate"))
        .or_else(|| obj.get("winRate"))
        .or_else(|| obj.get("rate"));
    let mut rate_pct = safe_rate_pct(rate_raw);
    if rate_pct.is_none() {
        if matches > 0 {
            rate_pct = Some(100.0 * wins as f64 / matches as f64);
        } else {
            rate_pct = fallback.rate_pct;
        }
    }
    RoleSummary {
        matches,
        wins,
        draws,
        losses,
        rate_pct,
    }
}

pub fn parse_stats_payload(
    payload: &Value,
    fallback: &HomeStatsSnapshot,
    period: &str,
) -> HomeStatsSnapshot {
    let Some(obj) = payload.as_object() else {
        return fallback.clone();
    };
    let streaks = obj.get("streaks").and_then(|v| v.as_object());
    let overall = merge_streak_dict(streaks.and_then(|s| s.get("overall")), &fallback.overall);
    let surv_streak = merge_streak_dict(
        streaks.and_then(|s| s.get("survivor")),
        &fallback.survivor_streak,
    );
    let kill_streak = merge_streak_dict(
        streaks.and_then(|s| s.get("killer")),
        &fallback.killer_streak,
    );
    let surv_summary = merge_role_dict(obj.get("survivor"), &fallback.survivor);
    let kill_summary = merge_role_dict(obj.get("killer"), &fallback.killer);

    HomeStatsSnapshot {
        overall,
        survivor_streak: surv_streak,
        killer_streak: kill_streak,
        survivor: surv_summary,
        killer: kill_summary,
        today_wins: fallback.today_wins,
        today_draws: fallback.today_draws,
        today_losses: fallback.today_losses,
        today_best_run: fallback.today_best_run,
        recent_survivor: fallback.recent_survivor.clone(),
        recent_killer: fallback.recent_killer.clone(),
        period: if STATS_PERIODS.contains(&period) {
            period.to_string()
        } else {
            fallback.period.clone()
        },
        has_stats_scope: true,
        status: fallback.status.clone(),
        has_token: fallback.has_token,
    }
}

pub fn fetch_matches(
    token: &str,
    limit: usize,
    api_url: &str,
) -> Result<Vec<HistoryCell>, HistoryError> {
    let clean = normalize_token(token);
    if !is_header_safe_token(&clean) {
        return Err(HistoryError::new("Invalid token format (expected et_…)."));
    }
    let base = validate_api_url(api_url)?;
    let fetch_limit = (limit + 15).max(30).min(100);
    let url = format!("{base}/api/v1/matches?limit={fetch_limit}");

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build();
    match agent
        .get(&url)
        .set("Authorization", &format!("Bearer {clean}"))
        .set("Accept", "application/json")
        .set("User-Agent", "entity-tracker-hud/0.10")
        .call()
    {
        Ok(resp) => {
            let val: Value = resp
                .into_json()
                .map_err(|_| HistoryError::new("Invalid API response."))?;
            if !val.is_object() {
                return Err(HistoryError::new("Invalid API response."));
            }
            Ok(parse_matches(&val, limit))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let retry_hdr = resp
                .header("Retry-After")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            let detail = resp
                .into_json::<Value>()
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
                .unwrap_or_default();
            match code {
                401 => Err(HistoryError::new("API token invalid or revoked (401).")),
                403 => {
                    if detail == "scope_required" {
                        Err(HistoryError::new("Token requires read:matches scope (403)."))
                    } else if detail == "token_requires_supporter" {
                        Err(HistoryError::new(
                            "API access requires Supporter tier (403).",
                        ))
                    } else {
                        Err(HistoryError::new("Access denied (403)."))
                    }
                }
                429 => Err(HistoryError::with_retry(
                    "Rate limit reached (429).",
                    retry_hdr,
                )),
                other => Err(HistoryError::new(format!("Entity Tracker error ({other})."))),
            }
        }
        Err(_) => Err(HistoryError::new("Entity Tracker unreachable.")),
    }
}

pub fn fetch_stats(token: &str, period: &str, api_url: &str) -> (Option<Value>, bool) {
    let clean = normalize_token(token);
    if !is_header_safe_token(&clean) {
        return (None, false);
    }
    let Ok(base) = validate_api_url(api_url) else {
        return (None, false);
    };
    let safe_period = if STATS_PERIODS.contains(&period) {
        period
    } else {
        "all"
    };
    let url = format!("{base}/api/v1/stats?period={safe_period}");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build();
    match agent
        .get(&url)
        .set("Authorization", &format!("Bearer {clean}"))
        .set("Accept", "application/json")
        .set("User-Agent", "entity-tracker-hud/0.10")
        .call()
    {
        Ok(resp) => match resp.into_json::<Value>() {
            Ok(val) if val.is_object() => (Some(val), true),
            _ => (None, false),
        },
        Err(_) => (None, false),
    }
}

pub fn demo_cells(limit: usize, role: &str) -> Vec<HistoryCell> {
    let pattern: &[(&str, &str, (i32, u32, u32))] = &[
        ("survivor", "win", (2026, 12, 28)),
        ("survivor", "win", (2026, 12, 28)),
        ("killer", "win", (2026, 12, 28)),
        ("killer", "win", (2026, 12, 28)),
        ("survivor", "loss", (2026, 12, 28)),
        ("killer", "win", (2026, 12, 28)),
        ("survivor", "loss", (2026, 12, 28)),
        ("survivor", "win", (2026, 12, 27)),
        ("killer", "draw", (2026, 12, 27)),
        ("survivor", "win", (2026, 12, 27)),
        ("killer", "loss", (2026, 12, 27)),
        ("survivor", "loss", (2026, 12, 27)),
        ("killer", "win", (2026, 12, 27)),
        ("survivor", "win", (2026, 12, 26)),
        ("survivor", "win", (2026, 12, 26)),
        ("killer", "loss", (2026, 12, 26)),
        ("survivor", "win", (2026, 12, 26)),
        ("killer", "win", (2026, 12, 26)),
    ];
    let mut filtered: Vec<_> = pattern
        .iter()
        .copied()
        .filter(|row| role == "all" || row.0 == role)
        .collect();
    if filtered.is_empty() {
        filtered = pattern.to_vec();
    }
    let count = limit.max(1);
    (0..count)
        .map(|idx| {
            let (r, res, day) = filtered[idx % filtered.len()];
            HistoryCell {
                match_id: format!("demo-{idx}"),
                role: r.to_string(),
                result: res.to_string(),
                day: Some(day),
            }
        })
        .collect()
}

pub fn demo_home_stats(period: &str) -> HomeStatsSnapshot {
    let cells = demo_cells(36, "all");
    let computed =
        compute_stats_from_matches(&cells, period, Some((2026, 12, 28)), true, "Demo · Home Stats");
    HomeStatsSnapshot {
        overall: StreakInfo {
            current: 4,
            current_type: "win".to_string(),
            best: 7,
            worst: 3,
        },
        survivor_streak: StreakInfo {
            current: 2,
            current_type: "win".to_string(),
            best: 5,
            worst: 3,
        },
        killer_streak: StreakInfo {
            current: 3,
            current_type: "win".to_string(),
            best: 6,
            worst: 2,
        },
        survivor: RoleSummary {
            matches: 48,
            wins: 28,
            draws: 0,
            losses: 20,
            rate_pct: Some(58.3),
        },
        killer: RoleSummary {
            matches: 34,
            wins: 25,
            draws: 3,
            losses: 6,
            rate_pct: Some(73.5),
        },
        today_wins: 5,
        today_draws: 0,
        today_losses: 2,
        today_best_run: 3,
        recent_survivor: computed.recent_survivor,
        recent_killer: computed.recent_killer,
        period: if STATS_PERIODS.contains(&period) {
            period.to_string()
        } else {
            "all".to_string()
        },
        has_stats_scope: true,
        status: "Demo · Home Stats".to_string(),
        has_token: true,
    }
}

struct PollerInner {
    stop: bool,
    wake_seq: u64,
    token: String,
    limit: usize,
    api_url: String,
    role_filter: String,
    stats_period: String,
    want_stats: bool,
    demo: bool,
    all_cells: Vec<HistoryCell>,
    cells: Vec<HistoryCell>,
    stats: HomeStatsSnapshot,
    status: String,
}

impl PollerInner {
    fn filtered_cells(&self) -> Vec<HistoryCell> {
        if self.role_filter == "all" {
            self.all_cells.iter().take(self.limit).cloned().collect()
        } else {
            self.all_cells
                .iter()
                .filter(|c| c.role == self.role_filter)
                .take(self.limit)
                .cloned()
                .collect()
        }
    }
}

pub struct HistoryPoller {
    shared: Arc<(Mutex<PollerInner>, Condvar)>,
    on_update: Option<Arc<dyn Fn() + Send + Sync>>,
    handle: Mutex<Option<thread::JoinHandle<()>>>,
}

impl HistoryPoller {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        token: &str,
        limit: usize,
        api_url: &str,
        role_filter: &str,
        stats_period: &str,
        want_stats: bool,
        demo: bool,
        on_update: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let clean_tok = normalize_token(token);
        let rf = if HISTORY_ROLES.contains(&role_filter) {
            role_filter.to_string()
        } else {
            "all".to_string()
        };
        let sp = if STATS_PERIODS.contains(&stats_period) {
            stats_period.to_string()
        } else {
            "all".to_string()
        };
        let has_tok = !clean_tok.is_empty() || demo;
        let inner = PollerInner {
            stop: false,
            wake_seq: 0,
            token: clean_tok,
            limit: limit.max(1),
            api_url: api_url.to_string(),
            role_filter: rf,
            stats_period: sp.clone(),
            want_stats,
            demo,
            all_cells: Vec::new(),
            cells: Vec::new(),
            stats: HomeStatsSnapshot {
                period: sp,
                has_token: has_tok,
                ..Default::default()
            },
            status: String::new(),
        };
        Self {
            shared: Arc::new((Mutex::new(inner), Condvar::new())),
            on_update,
            handle: Mutex::new(None),
        }
    }

    pub fn start(&self) {
        {
            let guard = self.shared.0.lock().unwrap();
            if guard.demo {
                drop(guard);
                self.apply_demo();
                return;
            }
        }
        let mut h_guard = self.handle.lock().unwrap();
        if h_guard.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let cb = self.on_update.clone();
        let jh = thread::Builder::new()
            .name("entity-tracker-poller".to_string())
            .spawn(move || Self::worker_loop(shared, cb))
            .ok();
        *h_guard = jh;
    }

    pub fn stop(&self) {
        {
            let mut inner = self.shared.0.lock().unwrap();
            inner.stop = true;
            inner.wake_seq += 1;
            self.shared.1.notify_all();
        }
        if let Some(jh) = self.handle.lock().unwrap().take() {
            let _ = jh.join();
        }
    }

    pub fn snapshot(&self) -> HistorySnapshot {
        let inner = self.shared.0.lock().unwrap();
        HistorySnapshot {
            cells: inner.cells.clone(),
            status: inner.status.clone(),
            has_token: !inner.token.is_empty() || inner.demo,
        }
    }

    pub fn stats_snapshot(&self) -> HomeStatsSnapshot {
        self.shared.0.lock().unwrap().stats.clone()
    }

    pub fn configure(
        &self,
        token: Option<&str>,
        limit: Option<usize>,
        api_url: Option<&str>,
        role_filter: Option<&str>,
        stats_period: Option<&str>,
        want_stats: Option<bool>,
    ) {
        let mut changed = false;
        let mut needs_fetch = false;
        let is_demo;
        {
            let mut inner = self.shared.0.lock().unwrap();
            is_demo = inner.demo;
            if let Some(tok) = token {
                let clean = normalize_token(tok);
                if clean != inner.token {
                    inner.token = clean.clone();
                    if clean.is_empty() {
                        inner.all_cells.clear();
                        inner.cells.clear();
                        inner.status = "No API token saved.".to_string();
                        inner.stats = HomeStatsSnapshot {
                            period: inner.stats_period.clone(),
                            status: inner.status.clone(),
                            has_token: false,
                            ..Default::default()
                        };
                    } else {
                        inner.status = "Loading matches…".to_string();
                    }
                    changed = true;
                    needs_fetch = true;
                }
            }
            if let Some(lim) = limit {
                let nl = lim.max(1);
                if nl != inner.limit {
                    inner.limit = nl;
                    inner.cells = inner.filtered_cells();
                    changed = true;
                    needs_fetch = true;
                }
            }
            if let Some(u) = api_url {
                if u != inner.api_url {
                    inner.api_url = u.to_string();
                    changed = true;
                    needs_fetch = true;
                }
            }
            if let Some(rf_in) = role_filter {
                let rf = if HISTORY_ROLES.contains(&rf_in) {
                    rf_in
                } else {
                    "all"
                };
                if rf != inner.role_filter {
                    inner.role_filter = rf.to_string();
                    inner.cells = inner.filtered_cells();
                    changed = true;
                    if rf != "all" && inner.cells.len() < inner.limit {
                        needs_fetch = true;
                    }
                }
            }
            if let Some(sp_in) = stats_period {
                let sp = if STATS_PERIODS.contains(&sp_in) {
                    sp_in
                } else {
                    "all"
                };
                if sp != inner.stats_period {
                    inner.stats_period = sp.to_string();
                    changed = true;
                    needs_fetch = true;
                }
            }
            if let Some(ws) = want_stats {
                if ws != inner.want_stats {
                    inner.want_stats = ws;
                    changed = true;
                    if ws {
                        needs_fetch = true;
                    }
                }
            }
            if needs_fetch && !is_demo {
                inner.wake_seq += 1;
                self.shared.1.notify_all();
            }
        }
        if is_demo {
            self.apply_demo();
            return;
        }
        if changed {
            if let Some(cb) = &self.on_update {
                cb();
            }
        }
    }

    fn apply_demo(&self) {
        {
            let mut inner = self.shared.0.lock().unwrap();
            inner.all_cells = demo_cells(inner.limit.max(36), "all");
            inner.cells = inner.filtered_cells();
            inner.stats = demo_home_stats(&inner.stats_period);
            inner.status = format!("Demo · {} matches", inner.cells.len());
        }
        if let Some(cb) = &self.on_update {
            cb();
        }
    }

    fn worker_loop(
        shared: Arc<(Mutex<PollerInner>, Condvar)>,
        cb: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        loop {
            let (stop, wake_seq, token, limit, api_url, role_filter, stats_period, want_stats) = {
                let inner = shared.0.lock().unwrap();
                (
                    inner.stop,
                    inner.wake_seq,
                    inner.token.clone(),
                    inner.limit,
                    inner.api_url.clone(),
                    inner.role_filter.clone(),
                    inner.stats_period.clone(),
                    inner.want_stats,
                )
            };
            if stop {
                break;
            }

            let mut wait_secs = POLL_SECONDS;
            if token.is_empty() {
                {
                    let mut inner = shared.0.lock().unwrap();
                    inner.all_cells.clear();
                    inner.cells.clear();
                    inner.status = "No API token saved.".to_string();
                    inner.stats = HomeStatsSnapshot {
                        period: stats_period.clone(),
                        status: inner.status.clone(),
                        has_token: false,
                        ..Default::default()
                    };
                }
                if let Some(f) = &cb {
                    f();
                }
            } else {
                let fetch_count = if want_stats || role_filter != "all" {
                    100
                } else {
                    limit
                };
                match fetch_matches(&token, fetch_count, &api_url) {
                    Ok(all_cells) => {
                        let computed = compute_stats_from_matches(
                            &all_cells,
                            &stats_period,
                            None,
                            true,
                            "",
                        );
                        let mut final_stats = computed.clone();
                        if want_stats {
                            let (payload, has_scope) =
                                fetch_stats(&token, &stats_period, &api_url);
                            if let (Some(p), true) = (payload, has_scope) {
                                final_stats = parse_stats_payload(&p, &computed, &stats_period);
                            }
                        }
                        {
                            let mut inner = shared.0.lock().unwrap();
                            if inner.token == token {
                                inner.all_cells = all_cells;
                                inner.cells = inner.filtered_cells();
                                let scope_note = if want_stats && final_stats.has_stats_scope {
                                    " · Home stats synced"
                                } else if want_stats {
                                    " · Add read:stats for all-time totals"
                                } else {
                                    ""
                                };
                                inner.status = format!(
                                    "Connected · {} matches{scope_note}",
                                    inner.cells.len()
                                );
                                final_stats.status = inner.status.clone();
                                final_stats.has_token = true;
                                inner.stats = final_stats;
                            }
                        }
                        if let Some(f) = &cb {
                            f();
                        }
                    }
                    Err(err) => {
                        if err.retry_after > 0.0 {
                            wait_secs = err.retry_after.clamp(POLL_SECONDS, 300.0);
                        }
                        {
                            let mut inner = shared.0.lock().unwrap();
                            if inner.token == token {
                                inner.status = err.message;
                            }
                        }
                        if let Some(f) = &cb {
                            f();
                        }
                    }
                }
            }

            let guard = shared.0.lock().unwrap();
            if guard.stop || guard.wake_seq != wake_seq {
                continue;
            }
            let _ = shared
                .1
                .wait_timeout(guard, Duration::from_secs_f64(wait_secs));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stats_streaks_and_roles_match_python() {
        let today = (2026, 12, 28);
        let prev = (2026, 12, 27);
        let cells = vec![
            HistoryCell { match_id: "1".into(), role: "survivor".into(), result: "win".into(), day: Some(today) },
            HistoryCell { match_id: "2".into(), role: "survivor".into(), result: "win".into(), day: Some(today) },
            HistoryCell { match_id: "3".into(), role: "killer".into(), result: "win".into(), day: Some(today) },
            HistoryCell { match_id: "4".into(), role: "killer".into(), result: "draw".into(), day: Some(today) },
            HistoryCell { match_id: "5".into(), role: "survivor".into(), result: "loss".into(), day: Some(prev) },
            HistoryCell { match_id: "6".into(), role: "survivor".into(), result: "loss".into(), day: Some(prev) },
            HistoryCell { match_id: "7".into(), role: "killer".into(), result: "loss".into(), day: Some(prev) },
            HistoryCell { match_id: "8".into(), role: "killer".into(), result: "win".into(), day: Some(prev) },
            HistoryCell { match_id: "9".into(), role: "killer".into(), result: "win".into(), day: Some(prev) },
        ];
        let stats = compute_stats_from_matches(&cells, "all", Some(today), true, "Synced");
        assert_eq!(stats.overall.current, 3);
        assert_eq!(stats.overall.best, 3);
        assert_eq!(stats.overall.worst, 3);
        assert_eq!(stats.survivor_streak.current, 2);
        assert_eq!(stats.killer_streak.best, 2);
        assert_eq!(stats.today_wins, 3);
        assert_eq!(stats.today_draws, 1);

        let payload = json!({
            "streaks": {
                "overall": { "current": 7, "currentType": "win", "best": 14 },
                "survivor": { "current": 3, "currentType": "loss", "best": 9, "worst": 5 }
            },
            "survivor": { "matches": 200, "wins": 112, "escape_rate": 0.56 }
        });
        let merged = parse_stats_payload(&payload, &stats, "all");
        assert!(merged.has_stats_scope);
        assert_eq!(merged.overall.current, 7);
        assert_eq!(merged.overall.best, 14);
        assert_eq!(merged.overall.worst, 3);
        assert_eq!(merged.survivor_streak.worst, 5);
        assert!((merged.survivor.rate_pct.unwrap() - 56.0).abs() < 0.01);
    }
}

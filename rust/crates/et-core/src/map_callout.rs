//! Comp Clock Callout Maps (22 Realms · 46 Maps · 59 Variants), 180° flip, Numpad Blind-Grid,
//! F5 Type-to-Filter picker, PNG preprocessing & EN/DE noisy OCR matcher (1:1 parity with map_callout.py).

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use serde::Serialize;
use serde_json::Value;

/// Canonical catalog shared byte-for-byte with Python `dbd_overlay/data/maps_callouts.json` & `entity-tracker`.
pub const EMBEDDED_CATALOG_JSON: &str =
    include_str!("../../../../dbd_overlay/data/maps_callouts.json");

pub const PICKER_OPEN_TIMEOUT_SEC: f64 = 4.0;
pub const PICKER_TYPE_TIMEOUT_SEC: f64 = 3.5;

pub const BANNER_CROP_X_RATIO: f64 = 0.0;
pub const BANNER_CROP_Y_RATIO: f64 = 0.58;
pub const BANNER_CROP_W_RATIO: f64 = 0.68;
pub const BANNER_CROP_H_RATIO: f64 = 0.40;
pub const SPAWN_OCR_DELAYS_MS: &[u64] = &[900, 2100, 3500, 5000];

const UI_NOISE_WORDS: &[&str] = &[
    "BACK",
    "ESC",
    "THROW",
    "DROP",
    "RESUME",
    "LEAVE",
    "MATCH",
    "DETAILS",
    "OFFERINGS",
    "SETTINGS",
    "PING",
    "FPS",
    "PRESS",
    "HOLD",
    "ZURUECK",
    "WEITER",
    "VERLASSEN",
    "EINSTELLUNGEN",
    "OPFERGABEN",
    "BLUTPUNKTE",
    "OVERLAY",
    "GESTARTET",
    "DRUECKE",
    "HALTE",
    "AMD",
    "NVIDIA",
    "STEAM",
    "RADEON",
    "GEFORCE",
];

const GENERIC_SHORT_WORDS: &[&str] = &[
    "GAME", "SPIEL", "SHOP", "YARD", "FARM", "WARD", "MALL", "MINE", "CORN", "COAL", "BOAT",
    "HOUSE", "RUINS", "LODGE", "CREEK", "TOWER", "SCHOOL", "FOREST", "GARDEN", "TEMPLE", "CHAPEL",
    "OFFICE", "STREET", "SALOON", "SWAMP", "RESORT", "MANOR", "SHRINE", "CROWS", "PIZZA",
];

fn extra_ocr_official_titles(slug: &str) -> &'static [&'static str] {
    match slug {
        "coal-tower" => &["Kohlenturm"],
        "wretched-shop" => &["Elende Werkstatt", "Verfallene Werkstatt"],
        "blood-lodge" => &["Blutlodge"],
        "gas-heaven" => &["Benzinparadies", "Benzinhimmel"],
        "wreckers-yard" => &["Schrottplatz der Autoverwerter"],
        "father-campbells-chapel" => &["Vater Campbells Kapelle"],
        "mount-ormond-resort" => &["Skiresort am Mount Ormond", "Skiresort auf dem Mount Ormond"],
        "raccoon-city-police-station-east-wing" => &[
            "Raccoon City Polizeistation Ostflügel",
            "Polizeistation von Raccoon City Ostflügel",
        ],
        "raccoon-city-police-station-west-wing" => &[
            "Raccoon City Polizeistation Westflügel",
            "Polizeistation von Raccoon City Westflügel",
        ],
        "the-shattered-square" => &["Zerstörter Platz"],
        _ => &[],
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CalloutDef {
    pub clock: i32,
    pub label: String,
    pub short: String,
    pub x: f64,
    pub y: f64,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StructureDef {
    pub kind: String,
    pub label: String,
    pub sublabel: String,
    pub rect: Option<(f64, f64, f64, f64)>,
    pub pos: Option<(f64, f64)>,
    pub window: String,
    pub pallet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapFloorDef {
    pub id: String,
    pub label: String,
    pub outline: Vec<(f64, f64)>,
    pub structures: Vec<StructureDef>,
    pub callouts: Vec<CalloutDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapVariantDef {
    pub id: String,
    pub label: String,
    pub title: String,
    pub pool: String,
    pub size_sqt: i32,
    pub size_m2: i32,
    pub aspect: (f64, f64),
    pub orientation: String,
    pub floors: Vec<MapFloorDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapDef {
    pub slug: String,
    pub bhvr_id: String,
    pub bhvr_ids: Vec<String>,
    pub realm_id: String,
    pub name: String,
    pub de_name: String,
    pub aliases: Vec<String>,
    pub indoor: bool,
    pub release_patch: String,
    pub variants: Vec<MapVariantDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RealmDef {
    pub id: String,
    pub wiki_id: i32,
    pub abbr: String,
    pub name: String,
    pub de_name: String,
    pub short_name: String,
    pub aliases: Vec<String>,
    pub maps: Vec<MapDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapCatalog {
    pub version: String,
    pub brand: String,
    pub source: String,
    pub realms: Vec<RealmDef>,
    pub maps: Vec<MapDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OcrMatch {
    pub realm_idx: usize,
    pub map_idx: usize,
    pub variant_idx: usize,
    pub realm_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PickerItem {
    pub realm_idx: usize,
    pub map_idx: usize,
    pub map_name: String,
    pub realm_short: String,
    pub slug: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapCalloutSnapshot {
    pub mode: String,
    pub realm: Option<RealmDef>,
    pub map_def: Option<MapDef>,
    pub variant: Option<MapVariantDef>,
    pub variant_pos: usize,
    pub variant_total: usize,
    pub floors: Vec<MapFloorDef>,
    pub orientation: String,
    pub flipped_180: bool,
    pub hidden_in_match: bool,
    pub realm_only: bool,
    pub picker_open: bool,
    pub picker_query: String,
    pub picker_remaining: f64,
    pub picker_timeout: f64,
    pub picker_items: Vec<PickerItem>,
}

pub fn rotate_clock_180(clock: i32) -> i32 {
    let c = clock.clamp(1, 12);
    ((c + 5) % 12) + 1
}

pub fn flip_cardinal_180(edge: &str) -> String {
    match edge.trim().to_uppercase().as_str() {
        "N" => "S".to_string(),
        "S" => "N".to_string(),
        "E" => "W".to_string(),
        "W" => "E".to_string(),
        "NE" => "SW".to_string(),
        "SW" => "NE".to_string(),
        "NW" => "SE".to_string(),
        "SE" => "NW".to_string(),
        other => other.to_string(),
    }
}

pub fn flip_orientation_180(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let prev_is_word = start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
            let next_is_word = i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_');
            let tok = &text[start..i];
            if !prev_is_word && !next_is_word {
                if let Ok(num) = tok.parse::<i32>() {
                    if (1..=12).contains(&num) {
                        out.push_str(&rotate_clock_180(num).to_string());
                        continue;
                    }
                }
            }
            out.push_str(tok);
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn strip_leading_clock(s: &str) -> (&str, bool) {
    let t = s.trim();
    let mut parts = t.splitn(2, char::is_whitespace);
    if let (Some(first), Some(rest)) = (parts.next(), parts.next()) {
        if let Ok(num) = first.parse::<i32>() {
            if (1..=12).contains(&num) {
                return (rest.trim_start(), true);
            }
        }
    }
    (t, false)
}

pub fn format_callout_pin_text(clock: i32, short: &str) -> String {
    let (clean, _) = strip_leading_clock(short);
    if clean.is_empty() {
        clock.to_string()
    } else {
        format!("{clock} {clean}")
    }
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round_ties_even() / 1_000_000.0
}

pub fn transform_floor(floor: &MapFloorDef, flipped_180: bool) -> MapFloorDef {
    if !flipped_180 {
        return floor.clone();
    }
    let flipped_outline = floor
        .outline
        .iter()
        .map(|&(x, y)| (round6(1.0 - x), round6(1.0 - y)))
        .collect();
    let flipped_structures = floor
        .structures
        .iter()
        .map(|st| StructureDef {
            kind: st.kind.clone(),
            label: st.label.clone(),
            sublabel: st.sublabel.clone(),
            rect: st.rect.map(|(rx, ry, rw, rh)| (round6(1.0 - rx - rw), round6(1.0 - ry - rh), rw, rh)),
            pos: st.pos.map(|(px, py)| (round6(1.0 - px), round6(1.0 - py))),
            window: flip_cardinal_180(&st.window),
            pallet: flip_cardinal_180(&st.pallet),
        })
        .collect();
    let flipped_callouts = floor
        .callouts
        .iter()
        .map(|co| {
            let new_clock = rotate_clock_180(co.clock);
            let (clean_short, had_clock) = strip_leading_clock(&co.short);
            let short_out = if had_clock {
                format!("{new_clock} {clean_short}")
            } else {
                co.short.clone()
            };
            CalloutDef {
                clock: new_clock,
                label: co.label.clone(),
                short: short_out,
                x: round6(1.0 - co.x),
                y: round6(1.0 - co.y),
                role: co.role.clone(),
            }
        })
        .collect();

    MapFloorDef {
        id: floor.id.clone(),
        label: floor.label.clone(),
        outline: flipped_outline,
        structures: flipped_structures,
        callouts: flipped_callouts,
    }
}

fn parse_structure(raw: &Value) -> StructureDef {
    let mut rect = None;
    if let Some(arr) = raw.get("rect").and_then(|v| v.as_array()) {
        if arr.len() == 4 {
            if let (Some(a), Some(b), Some(c), Some(d)) = (
                arr[0].as_f64(),
                arr[1].as_f64(),
                arr[2].as_f64(),
                arr[3].as_f64(),
            ) {
                rect = Some((a, b, c, d));
            }
        }
    } else if let Some(poly) = raw.get("poly").and_then(|v| v.as_array()) {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for pt in poly {
            if let Some(p) = pt.as_array() {
                if p.len() >= 2 {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                        xs.push(x);
                        ys.push(y);
                    }
                }
            }
        }
        if !xs.is_empty() && !ys.is_empty() {
            let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
            let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
            let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            rect = Some((min_x, min_y, (max_x - min_x).max(0.02), (max_y - min_y).max(0.02)));
        }
    }

    let pos = raw.get("pos").and_then(|v| v.as_array()).and_then(|a| {
        if a.len() >= 2 {
            Some((a[0].as_f64()?, a[1].as_f64()?))
        } else {
            None
        }
    });

    StructureDef {
        kind: raw
            .get("kind")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("landmark")
            .to_string(),
        label: raw.get("label").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        sublabel: raw.get("sublabel").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        rect,
        pos,
        window: raw.get("window").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        pallet: raw.get("pallet").and_then(|v| v.as_str()).unwrap_or("").to_string(),
    }
}

fn parse_floor(raw: &Value) -> MapFloorDef {
    let mut outline = Vec::new();
    if let Some(arr) = raw.get("outline").and_then(|v| v.as_array()) {
        for pt in arr {
            if let Some(p) = pt.as_array() {
                if p.len() >= 2 {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                        outline.push((x, y));
                    }
                }
            }
        }
    }
    if outline.is_empty() {
        outline = vec![(0.10, 0.10), (0.90, 0.10), (0.90, 0.90), (0.10, 0.90)];
    }

    let structures = raw
        .get("structures")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|v| v.is_object()).map(parse_structure).collect())
        .unwrap_or_default();

    let callouts = raw
        .get("callouts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|v| v.is_object())
                .map(|item| {
                    let label = item
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let short = item
                        .get("short")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&label)
                        .to_string();
                    CalloutDef {
                        clock: item
                            .get("clock")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(12)
                            .clamp(1, 12) as i32,
                        label,
                        short,
                        x: item.get("x").and_then(|v| v.as_f64()).unwrap_or(0.5),
                        y: item.get("y").and_then(|v| v.as_f64()).unwrap_or(0.5),
                        role: item
                            .get("role")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or("landmark")
                            .to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    MapFloorDef {
        id: raw
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("ground")
            .to_string(),
        label: raw
            .get("label")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("GROUND")
            .to_string(),
        outline,
        structures,
        callouts,
    }
}

fn parse_variant(raw: &Value, map_name: &str) -> MapVariantDef {
    let aspect = raw
        .get("aspect")
        .and_then(|v| v.as_array())
        .and_then(|a| {
            if a.len() >= 2 {
                Some((a[0].as_f64()?.max(0.2), a[1].as_f64()?.max(0.2)))
            } else {
                None
            }
        })
        .unwrap_or((1.0, 1.0));
    let floors = raw
        .get("floors")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|v| v.is_object()).map(parse_floor).collect())
        .unwrap_or_default();
    let label = raw
        .get("label")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("I")
        .to_string();
    MapVariantDef {
        id: raw
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("{}-{}", map_name.to_lowercase(), label.to_lowercase())),
        label,
        title: raw
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(map_name)
            .to_string(),
        pool: raw
            .get("pool")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("standard")
            .to_string(),
        size_sqt: raw.get("size_sqt").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        size_m2: raw.get("size_m2").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        aspect,
        orientation: raw
            .get("orientation")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        floors,
    }
}

pub fn parse_map_catalog(payload: &Value) -> MapCatalog {
    let mut maps_by_realm: HashMap<String, Vec<MapDef>> = HashMap::new();
    let mut all_maps = Vec::new();

    if let Some(raw_maps) = payload.get("maps").and_then(|v| v.as_array()) {
        for item in raw_maps {
            if !item.is_object() {
                continue;
            }
            let name = item
                .get("name")
                .or_else(|| item.get("slug"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let variants: Vec<MapVariantDef> = item
                .get("variants")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter(|v| v.is_object())
                        .map(|v| parse_variant(v, name))
                        .collect()
                })
                .unwrap_or_default();
            if variants.is_empty() {
                continue;
            }
            let realm_id = item
                .get("realm_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let bhvr_id = item
                .get("bhvr_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let bhvr_ids = item
                .get("bhvr_ids")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_else(|| {
                    if bhvr_id.is_empty() {
                        Vec::new()
                    } else {
                        vec![bhvr_id.clone()]
                    }
                });
            let aliases = item
                .get("aliases")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let md = MapDef {
                slug: item
                    .get("slug")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| name.to_lowercase().replace(' ', "-")),
                bhvr_id,
                bhvr_ids,
                realm_id: realm_id.clone(),
                name: name.to_string(),
                de_name: item
                    .get("de_name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(name)
                    .to_string(),
                aliases,
                indoor: item.get("indoor").and_then(|v| v.as_bool()).unwrap_or(false),
                release_patch: item
                    .get("release_patch")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                variants,
            };
            all_maps.push(md.clone());
            maps_by_realm.entry(realm_id).or_default().push(md);
        }
    }

    let mut realms = Vec::new();
    let mut seen_realm_ids = HashSet::new();
    if let Some(raw_realms) = payload.get("realms").and_then(|v| v.as_array()) {
        for r in raw_realms {
            if !r.is_object() {
                continue;
            }
            let rid = r.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let Some(r_maps) = maps_by_realm.get(&rid) else {
                continue;
            };
            if rid.is_empty() || r_maps.is_empty() {
                continue;
            }
            seen_realm_ids.insert(rid.clone());
            let r_name = r
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&rid)
                .to_string();
            let aliases = r
                .get("aliases")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            realms.push(RealmDef {
                id: rid,
                wiki_id: r.get("wiki_id").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                abbr: r.get("abbr").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                de_name: r
                    .get("de_name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&r_name)
                    .to_string(),
                short_name: r
                    .get("short_name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&r_name)
                    .to_string(),
                name: r_name,
                aliases,
                maps: r_maps.clone(),
            });
        }
    }

    MapCatalog {
        version: payload
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("1.0")
            .to_string(),
        brand: payload
            .get("brand")
            .and_then(|v| v.as_str())
            .unwrap_or("ENTITY TRACKER")
            .to_string(),
        source: payload
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        realms,
        maps: all_maps,
    }
}

pub const DEFAULT_CATALOG_URL: &str = "https://app.entity-tracker.com/dbd-info/maps_callouts.json";

pub fn load_embedded_catalog() -> MapCatalog {
    let val: Value =
        serde_json::from_str(EMBEDDED_CATALOG_JSON).expect("Embedded maps_callouts.json must parse");
    parse_map_catalog(&val)
}

/// Load the locally cached map catalog if valid and non-empty, otherwise fall back to the embedded catalog.
pub fn load_catalog_with_cache(cache_path: &std::path::Path) -> MapCatalog {
    if let Ok(raw) = std::fs::read_to_string(cache_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            let ver = val.get("version").and_then(|v| v.as_str()).unwrap_or("");
            if ver == "1.0" {
                let cat = parse_map_catalog(&val);
                if !cat.maps.is_empty() && !cat.realms.is_empty() {
                    return cat;
                }
            }
        }
    }
    load_embedded_catalog()
}

/// Passively fetch the canonical `maps_callouts.json` from `entity-tracker.com`, validate it,
/// cache it locally, and return `(catalog, variant_count)`.
pub fn sync_remote_catalog(
    url: &str,
    cache_path: &std::path::Path,
) -> Result<(MapCatalog, usize), String> {
    let clean_url = url.trim();
    if !clean_url.starts_with("https://") && !clean_url.starts_with("http://127.0.0.1") {
        return Err("Catalog URL must use HTTPS.".to_string());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(10))
        .build();
    let resp = agent
        .get(clean_url)
        .set("Accept", "application/json")
        .set("User-Agent", &format!("entity-tracker-hud/{}", crate::VERSION))
        .call()
        .map_err(|e| format!("Catalog fetch failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Catalog read failed: {e}"))?;
    if body.len() > 2 * 1024 * 1024 {
        return Err("Catalog response too large.".to_string());
    }
    let val: Value =
        serde_json::from_str(&body).map_err(|_| "Invalid catalog JSON.".to_string())?;
    let ver = val.get("version").and_then(|v| v.as_str()).unwrap_or("");
    if ver != "1.0" {
        return Err(format!("Unsupported catalog schema version: {ver}"));
    }
    let cat = parse_map_catalog(&val);
    let variant_count: usize = cat.maps.iter().map(|m| m.variants.len()).sum();
    if cat.maps.is_empty() || variant_count == 0 {
        return Err("Remote catalog contains no maps.".to_string());
    }
    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = cache_path.with_extension("json.tmp");
    std::fs::write(&tmp, &body).map_err(|e| format!("Cache write failed: {e}"))?;
    std::fs::rename(&tmp, cache_path).map_err(|e| format!("Cache commit failed: {e}"))?;
    Ok((cat, variant_count))
}

pub fn compute_banner_crop_rect(
    mon_x: i32,
    mon_y: i32,
    mon_w: i32,
    mon_h: i32,
    overlay_rect: Option<(i32, i32, i32, i32)>,
) -> (i32, i32, i32, i32, Vec<(i32, i32, i32, i32)>) {
    let cx = mon_x + (mon_w as f64 * BANNER_CROP_X_RATIO).round_ties_even() as i32;
    let cy = mon_y + (mon_h as f64 * BANNER_CROP_Y_RATIO).round_ties_even() as i32;
    let mut cw = ((mon_w as f64 * BANNER_CROP_W_RATIO).round_ties_even() as i32).max(64);
    let mut ch = ((mon_h as f64 * BANNER_CROP_H_RATIO).round_ties_even() as i32).max(48);
    cw = cw.min(((mon_x + mon_w) - cx).max(16));
    ch = ch.min(((mon_y + mon_h) - cy).max(16));

    let mut exclude = Vec::new();
    if let Some((ox, oy, ow, oh)) = overlay_rect {
        let ix0 = cx.max(ox);
        let iy0 = cy.max(oy);
        let ix1 = (cx + cw).min(ox + ow);
        let iy1 = (cy + ch).min(oy + oh);
        if ix1 > ix0 && iy1 > iy0 {
            exclude.push((ix0 - cx, iy0 - cy, ix1 - ix0, iy1 - iy0));
        }
    }
    (cx, cy, cw, ch, exclude)
}

/// Convert screen-space overlay rectangles into crop-relative exclusion boxes inside `(cx, cy, cw, ch)`.
pub fn compute_banner_exclude_rects(
    cx: i32,
    cy: i32,
    cw: i32,
    ch: i32,
    screen_rects: &[(i32, i32, i32, i32)],
) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    for &(ox, oy, ow, oh) in screen_rects {
        if ow <= 0 || oh <= 0 {
            continue;
        }
        let ix0 = cx.max(ox);
        let iy0 = cy.max(oy);
        let ix1 = (cx + cw).min(ox + ow);
        let iy1 = (cy + ch).min(oy + oh);
        if ix1 > ix0 && iy1 > iy0 {
            out.push((ix0 - cx, iy0 - cy, ix1 - ix0, iy1 - iy0));
        }
    }
    out
}

/// Compute average RGB luminance (`0.0..=255.0`) of a PNG image (flags black Exclusive Fullscreen frames).
pub fn png_average_luma(png_bytes: &[u8]) -> Option<f64> {
    let (w, h, rgb) = decode_png_rgb(png_bytes)?;
    let total = (w as usize).saturating_mul(h as usize);
    if total == 0 {
        return None;
    }
    let step = (total / 4096).max(1);
    let mut sum = 0.0_f64;
    let mut count = 0usize;
    let mut idx = 0usize;
    while idx < total {
        let base = idx * 3;
        let r = rgb[base] as f64;
        let g = rgb[base + 1] as f64;
        let b = rgb[base + 2] as f64;
        sum += 0.299 * r + 0.587 * g + 0.114 * b;
        count += 1;
        idx += step;
    }
    (count > 0).then(|| sum / count as f64)
}

fn decode_png_rgb(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    match info.color_type {
        png::ColorType::Rgb => rgb.extend_from_slice(raw),
        png::ColorType::Rgba => {
            for px in raw.chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in raw {
                rgb.extend_from_slice(&[g, g, g]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in raw.chunks_exact(2) {
                rgb.extend_from_slice(&[px[0], px[0], px[0]]);
            }
        }
        _ => return None,
    }
    Some((w, h, rgb))
}

fn encode_png_rgb(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = enc.write_header() {
            let _ = writer.write_image_data(rgb);
        }
    }
    out
}

fn upscale_rgb_2x(w: u32, h: u32, src: &[u8]) -> (u32, u32, Vec<u8>) {
    let nw = w * 2;
    let nh = h * 2;
    let mut dst = vec![0u8; (nw * nh * 3) as usize];
    for y in 0..nh {
        let sy = (y / 2).min(h - 1);
        let sy2 = (sy + 1).min(h - 1);
        let fy = if y % 2 == 1 { 1u32 } else { 0u32 };
        for x in 0..nw {
            let sx = (x / 2).min(w - 1);
            let sx2 = (sx + 1).min(w - 1);
            let fx = if x % 2 == 1 { 1u32 } else { 0u32 };
            let i00 = ((sy * w + sx) * 3) as usize;
            let i10 = ((sy * w + sx2) * 3) as usize;
            let i01 = ((sy2 * w + sx) * 3) as usize;
            let i11 = ((sy2 * w + sx2) * 3) as usize;
            let di = ((y * nw + x) * 3) as usize;
            for c in 0..3 {
                let v = match (fx, fy) {
                    (0, 0) => src[i00 + c] as u32,
                    (1, 0) => (src[i00 + c] as u32 + src[i10 + c] as u32) / 2,
                    (0, 1) => (src[i00 + c] as u32 + src[i01 + c] as u32) / 2,
                    _ => {
                        (src[i00 + c] as u32
                            + src[i10 + c] as u32
                            + src[i01 + c] as u32
                            + src[i11 + c] as u32)
                            / 4
                    }
                };
                dst[di + c] = v as u8;
            }
        }
    }
    (nw, nh, dst)
}

fn apply_exclude_rects_rgb(w: u32, h: u32, rgb: &mut [u8], exclude_rects: &[(i32, i32, i32, i32)]) {
    for &(rx, ry, rw, rh) in exclude_rects {
        let x0 = rx.max(0) as u32;
        let y0 = ry.max(0) as u32;
        let x1 = (rx + rw).max(0).min(w as i32) as u32;
        let y1 = (ry + rh).max(0).min(h as i32) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 3) as usize;
                rgb[i] = 0;
                rgb[i + 1] = 0;
                rgb[i + 2] = 0;
            }
        }
    }
}

/// Produce `(bright_text_mask_rgb_png, contrast_inverted_rgb_png)` for WinRT / Tesseract OCR.
pub fn preprocess_banner_png_for_ocr(
    png_bytes: &[u8],
    exclude_rects: &[(i32, i32, i32, i32)],
) -> (Vec<u8>, Vec<u8>) {
    let Some((w, h, mut rgb)) = decode_png_rgb(png_bytes) else {
        return (png_bytes.to_vec(), png_bytes.to_vec());
    };
    apply_exclude_rects_rgb(w, h, &mut rgb, exclude_rects);
    let (ww, wh, work) = if w < 1100 {
        upscale_rgb_2x(w, h, &rgb)
    } else {
        (w, h, rgb)
    };

    let mut mask_rgb = vec![255u8; (ww * wh * 3) as usize];
    let mut inv_gray = vec![0u8; (ww * wh) as usize];
    for i in 0..(ww * wh) as usize {
        let r = work[i * 3];
        let g = work[i * 3 + 1];
        let b = work[i * 3 + 2];
        let mn = r.min(g).min(b);
        let mx = r.max(g).max(b);
        if (mn >= 162 && (mx - mn) <= 44) || (mn >= 195 && (mx - mn) <= 68) {
            mask_rgb[i * 3] = 0;
            mask_rgb[i * 3 + 1] = 0;
            mask_rgb[i * 3 + 2] = 0;
        }
        let luma = ((299u32 * r as u32 + 587u32 * g as u32 + 114u32 * b as u32) / 1000) as u8;
        inv_gray[i] = 255 - luma;
    }

    // Autocontrast on inverted grayscale (2% histogram cutoff)
    let mut hist = [0usize; 256];
    for &v in &inv_gray {
        hist[v as usize] += 1;
    }
    let cut = (inv_gray.len() as f64 * 0.02) as usize;
    let mut lo = 0usize;
    let mut acc = 0usize;
    for (v, &c) in hist.iter().enumerate() {
        acc += c;
        if acc > cut {
            lo = v;
            break;
        }
    }
    let mut hi = 255usize;
    acc = 0;
    for (v, &c) in hist.iter().enumerate().rev() {
        acc += c;
        if acc > cut {
            hi = v;
            break;
        }
    }
    let mut contrast_rgb = vec![0u8; (ww * wh * 3) as usize];
    let span = hi.saturating_sub(lo).max(1);
    for (i, &v) in inv_gray.iter().enumerate() {
        let stretched = if (v as usize) <= lo {
            0u8
        } else if (v as usize) >= hi {
            255u8
        } else {
            (((v as usize - lo) * 255) / span) as u8
        };
        contrast_rgb[i * 3] = stretched;
        contrast_rgb[i * 3 + 1] = stretched;
        contrast_rgb[i * 3 + 2] = stretched;
    }

    (
        encode_png_rgb(ww, wh, &mask_rgb),
        encode_png_rgb(ww, wh, &contrast_rgb),
    )
}

pub fn prepare_raw_banner_png_for_ocr(
    png_bytes: &[u8],
    exclude_rects: &[(i32, i32, i32, i32)],
) -> Vec<u8> {
    let Some((w, h, mut rgb)) = decode_png_rgb(png_bytes) else {
        return png_bytes.to_vec();
    };
    apply_exclude_rects_rgb(w, h, &mut rgb, exclude_rects);
    let (ww, wh, work) = if w < 1100 {
        upscale_rgb_2x(w, h, &rgb)
    } else {
        (w, h, rgb)
    };
    encode_png_rgb(ww, wh, &work)
}

fn norm_phrase(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '’' | '`' => out.push('\''),
            '-' => out.push(' '),
            'Ä' | 'ä' => out.push_str("AE"),
            'Ö' | 'ö' => out.push_str("OE"),
            'Ü' | 'ü' => out.push_str("UE"),
            'ß' | 'ẞ' => out.push_str("SS"),
            'É' | 'é' | 'È' | 'è' => out.push('E'),
            c if c.is_ascii_alphanumeric() => out.push(c.to_ascii_uppercase()),
            _ => out.push(' '),
        }
    }
    collapse_spaces(&out)
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_article(phrase: &str) -> String {
    for prefix in ["THE ", "DAS ", "DER ", "DIE "] {
        if let Some(rest) = phrase.strip_prefix(prefix) {
            if rest.len() >= 6 && !GENERIC_SHORT_WORDS.contains(&rest) {
                return rest.to_string();
            }
        }
    }
    phrase.to_string()
}

fn contains_whole_phrase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let left_ok = abs == 0 || !hb[abs - 1].is_ascii_alphanumeric();
        let right = abs + nb.len();
        let right_ok = right == hb.len() || !hb[right].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn remove_whole_phrase(haystack: &str, needle: &str) -> String {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len());
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    let mut i = 0;
    while i < hb.len() {
        if i + nb.len() <= hb.len() && &hb[i..i + nb.len()] == nb {
            let left_ok = i == 0 || !hb[i - 1].is_ascii_alphanumeric();
            let right = i + nb.len();
            let right_ok = right == hb.len() || !hb[right].is_ascii_alphanumeric();
            if left_ok && right_ok {
                out.push(' ');
                i = right;
                continue;
            }
        }
        out.push(hb[i] as char);
        i += 1;
    }
    collapse_spaces(&out)
}

/// Exact Python `difflib.SequenceMatcher(None, a, b).ratio()` Gestalt matcher.
fn sequence_matcher_ratio(a: &str, b: &str) -> f64 {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let total = ab.len() + bb.len();
    if total == 0 {
        return 1.0;
    }
    fn longest_match(a: &[u8], b: &[u8], alo: usize, ahi: usize, blo: usize, bhi: usize) -> (usize, usize, usize) {
        let mut best_i = alo;
        let mut best_j = blo;
        let mut best_size = 0usize;
        let mut prev = vec![0usize; bhi - blo + 1];
        let mut curr = vec![0usize; bhi - blo + 1];
        for i in alo..ahi {
            curr.fill(0);
            for j in blo..bhi {
                if a[i] == b[j] {
                    let k = prev[j - blo] + 1;
                    curr[j - blo + 1] = k;
                    if k > best_size {
                        best_i = i + 1 - k;
                        best_j = j + 1 - k;
                        best_size = k;
                    }
                }
            }
            std::mem::swap(&mut prev, &mut curr);
        }
        (best_i, best_j, best_size)
    }

    let mut queue = vec![(0, ab.len(), 0, bb.len())];
    let mut matches = 0usize;
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest_match(ab, bb, alo, ahi, blo, bhi);
        if k > 0 {
            matches += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    (2.0 * matches as f64) / total as f64
}

fn normalize_ocr_segments(raw_text: &str) -> (String, Vec<String>) {
    if raw_text.trim().is_empty() {
        return (String::new(), Vec::new());
    }
    // Replace pipe-like tokens (" l ", " | ", " ! ") cleanly before uppercasing
    let mut pre = raw_text.replace('\r', "\n");
    for pat in [" l ", " | ", " ! "] {
        pre = pre.replace(pat, " | ");
    }

    let mut norm = String::with_capacity(pre.len() + 16);
    for ch in pre.chars() {
        match ch {
            '\n' | '|' => norm.push('|'),
            '’' | '`' => norm.push(' '),
            '-' => norm.push(' '),
            'Ä' | 'ä' => norm.push_str("AE"),
            'Ö' | 'ö' => norm.push_str("OE"),
            'Ü' | 'ü' => norm.push_str("UE"),
            'ß' | 'ẞ' => norm.push_str("SS"),
            'É' | 'é' | 'È' | 'è' => norm.push('E'),
            c if c.is_ascii_alphanumeric() => norm.push(c.to_ascii_uppercase()),
            _ => norm.push(' '),
        }
    }

    let mut segments = Vec::new();
    for part in norm.split('|') {
        let filtered: Vec<&str> = part
            .split_whitespace()
            .filter(|w| !UI_NOISE_WORDS.contains(w))
            .collect();
        let cleaned = filtered.join(" ");
        if cleaned.len() >= 2 {
            segments.push(cleaned);
        }
    }
    let full = segments.join(" ");
    (full, segments)
}

fn phrase_match_score(phrase: &str, full_text: &str, segments: &[String]) -> f64 {
    if phrase.len() < 4 || full_text.is_empty() {
        return 0.0;
    }
    if contains_whole_phrase(full_text, phrase) {
        return 1.0 + (phrase.len() as f64 * 0.004).min(0.25);
    }
    let stripped = strip_article(phrase);
    if stripped != phrase && stripped.len() >= 6 && contains_whole_phrase(full_text, &stripped) {
        return 0.98 + (stripped.len() as f64 * 0.004).min(0.22);
    }

    let target = stripped;
    if target.len() < 8 && !target.contains(' ') {
        return 0.0;
    }

    let target_words: Vec<&str> = target.split_whitespace().collect();
    let min_fuzzy = if target.len() < 11 { 0.84 } else { 0.80 };
    let mut best = 0.0_f64;

    let mut all_segs: Vec<&str> = Vec::with_capacity(1 + segments.len());
    all_segs.push(full_text);
    for s in segments {
        all_segs.push(s.as_str());
    }

    for seg in all_segs {
        if seg.is_empty() {
            continue;
        }
        if seg.len() >= 7
            && target.starts_with(seg)
            && seg.len() as f64 >= target.len() as f64 * 0.55
        {
            best = best.max(0.86);
        }
        let seg_words: Vec<&str> = seg.split_whitespace().collect();
        for idx in 0..seg_words.len() {
            let tail = seg_words[idx..].join(" ");
            if tail.len() >= 7
                && target.starts_with(&tail)
                && tail.len() as f64 >= target.len() as f64 * 0.55
            {
                best = best.max(0.85);
            }
        }

        let mut win_sizes = vec![target_words.len(), target_words.len().saturating_sub(1).max(1), target_words.len() + 1];
        win_sizes.sort_unstable();
        win_sizes.dedup();

        for wsize in win_sizes {
            if wsize > seg_words.len() {
                if seg.len() >= 7 {
                    let ratio = sequence_matcher_ratio(&target, seg);
                    if ratio >= min_fuzzy {
                        best = best.max(ratio * 0.92);
                    }
                }
                continue;
            }
            for start in 0..=(seg_words.len() - wsize) {
                let chunk = seg_words[start..start + wsize].join(" ");
                if chunk.len() < 6 {
                    continue;
                }
                let ratio = sequence_matcher_ratio(&target, &chunk);
                if ratio >= min_fuzzy {
                    best = best.max(ratio * 0.95 + (target.len() as f64 * 0.001).min(0.05));
                }
            }
        }
    }

    best
}

fn resolve_variant_index(map_def: &MapDef, full_text: &str, segments: &[String]) -> usize {
    if map_def.variants.len() <= 1 {
        return 0;
    }
    let map_norm = norm_phrase(&map_def.name);
    let mut best_idx = 0usize;
    let mut best_len = 0usize;
    for (idx, var) in map_def.variants.iter().enumerate() {
        let vtitle = norm_phrase(&var.title);
        if !vtitle.is_empty()
            && vtitle != map_norm
            && contains_whole_phrase(full_text, &vtitle)
            && vtitle.len() > best_len
        {
            best_idx = idx;
            best_len = vtitle.len();
        }
    }
    if best_len > 0 {
        return best_idx;
    }

    let label_to_idx: HashMap<String, usize> = map_def
        .variants
        .iter()
        .enumerate()
        .map(|(i, v)| (v.label.to_uppercase(), i))
        .collect();

    for base in [norm_phrase(&map_def.name), norm_phrase(&map_def.de_name)] {
        if base.is_empty() {
            continue;
        }
        for roman in ["III", "II", "IV", "V", "I"] {
            let pat = format!("{base} {roman}");
            if contains_whole_phrase(full_text, &pat) {
                if let Some(&idx) = label_to_idx.get(roman) {
                    return idx;
                }
            }
        }
    }

    if let Some(first) = segments.first() {
        if let Some(last_tok) = first.split_whitespace().last() {
            if matches!(last_tok, "I" | "II" | "III" | "IV" | "V") {
                if let Some(&idx) = label_to_idx.get(last_tok) {
                    return idx;
                }
            }
        }
    }
    0
}

pub fn match_ocr_banner(raw_text: &str, catalog: &MapCatalog) -> Option<OcrMatch> {
    let (full_text, segments) = normalize_ocr_segments(raw_text);
    if full_text.len() < 4 || catalog.realms.is_empty() {
        return None;
    }

    let mut realm_scores = Vec::with_capacity(catalog.realms.len());
    let mut realm_phrase_sets: Vec<Vec<String>> = Vec::with_capacity(catalog.realms.len());

    for realm in &catalog.realms {
        let mut r_phrases = HashSet::new();
        let rn = norm_phrase(&realm.name);
        let rde = norm_phrase(&realm.de_name);
        r_phrases.insert(strip_article(&rn));
        r_phrases.insert(rn);
        r_phrases.insert(strip_article(&rde));
        r_phrases.insert(rde);
        let short_norm = norm_phrase(&realm.short_name);
        if short_norm.len() >= 7 && !GENERIC_SHORT_WORDS.contains(&short_norm.as_str()) {
            r_phrases.insert(short_norm);
        }
        r_phrases.remove("");
        let phrase_vec: Vec<String> = r_phrases.into_iter().collect();
        let r_best = phrase_vec
            .iter()
            .map(|p| phrase_match_score(p, &full_text, &segments))
            .fold(0.0_f64, f64::max);
        realm_scores.push(r_best);
        realm_phrase_sets.push(phrase_vec);
    }

    let best_r_idx = realm_scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    let strong_realm_idx: Option<usize> = if realm_scores[best_r_idx] >= 0.92 {
        Some(best_r_idx)
    } else {
        None
    };

    let mut best_map_score = 0.0_f64;
    let mut best_map_raw = 0.0_f64;
    let mut best_map_coords: Option<(usize, usize)> = None;

    let score_map_phrase = |phrase: &str, r_idx: usize| -> f64 {
        let mut overlapping: Vec<&String> = realm_phrase_sets[r_idx]
            .iter()
            .filter(|rp| {
                rp.as_str() != phrase
                    && rp.len() > phrase.len()
                    && contains_whole_phrase(rp, phrase)
            })
            .collect();
        if !overlapping.is_empty() && realm_scores[r_idx] >= 0.84 {
            overlapping.sort_by(|a, b| b.len().cmp(&a.len()));
            let mut stripped_full = full_text.clone();
            for rp in &overlapping {
                stripped_full = remove_whole_phrase(&stripped_full, rp);
            }
            if stripped_full.is_empty() {
                return 0.0;
            }
            let mut stripped_segs = Vec::new();
            for seg in &segments {
                let mut s = seg.clone();
                for rp in &overlapping {
                    s = remove_whole_phrase(&s, rp);
                }
                if s.len() >= 2 {
                    stripped_segs.push(s);
                }
            }
            return phrase_match_score(phrase, &stripped_full, &stripped_segs);
        }
        phrase_match_score(phrase, &full_text, &segments)
    };

    for (r_idx, realm) in catalog.realms.iter().enumerate() {
        let r_bonus = if realm_scores[r_idx] >= 0.84 { 0.16 } else { 0.0 };
        for (m_idx, map_def) in realm.maps.iter().enumerate() {
            let mut primary = HashSet::new();
            let mn = norm_phrase(&map_def.name);
            let mde = norm_phrase(&map_def.de_name);
            primary.insert(strip_article(&mn));
            primary.insert(mn);
            primary.insert(strip_article(&mde));
            primary.insert(mde);
            for extra in extra_ocr_official_titles(&map_def.slug) {
                let nt = norm_phrase(extra);
                if !nt.is_empty() {
                    primary.insert(strip_article(&nt));
                    primary.insert(nt);
                }
            }
            for var in &map_def.variants {
                let vt = norm_phrase(&var.title);
                if vt.len() >= 6 {
                    primary.insert(vt);
                }
            }
            primary.remove("");

            let m_score = primary
                .iter()
                .map(|p| score_map_phrase(p, r_idx))
                .fold(0.0_f64, f64::max);

            let min_threshold = if r_bonus == 0.0 { 0.82 } else { 0.78 };
            if m_score >= min_threshold {
                if let Some(sri) = strong_realm_idx {
                    if r_idx != sri && m_score < 0.99 {
                        continue;
                    }
                }
                let total = m_score + r_bonus;
                if total > best_map_score {
                    best_map_score = total;
                    best_map_raw = m_score;
                    best_map_coords = Some((r_idx, m_idx));
                }
            }
        }
    }

    if let Some((r_idx, m_idx)) = best_map_coords {
        if best_map_raw >= 0.78 {
            let map_def = &catalog.realms[r_idx].maps[m_idx];
            let v_idx = resolve_variant_index(map_def, &full_text, &segments);
            return Some(OcrMatch {
                realm_idx: r_idx,
                map_idx: m_idx,
                variant_idx: v_idx,
                realm_only: false,
            });
        }
    }

    if realm_scores[best_r_idx] >= 0.82 {
        let only_one = catalog.realms[best_r_idx].maps.len() == 1;
        return Some(OcrMatch {
            realm_idx: best_r_idx,
            map_idx: 0,
            variant_idx: 0,
            realm_only: !only_one,
        });
    }

    None
}

#[derive(Debug)]
pub struct MapCalloutState {
    pub catalog: MapCatalog,
    pub include_custom_variants: bool,
    pub active: bool,
    pub realm_idx: usize,
    pub map_idx: usize,
    pub variant_idx: usize,
    pub realm_only: bool,
    pub flipped_180: bool,
    pub hidden_in_match: bool,
    pub picker_open: bool,
    pub picker_query: String,
    picker_deadline: f64,
    picker_timeout_span: f64,
    hotkey_sources: HashMap<String, HashSet<String>>,
    mod_sources: HashMap<String, HashSet<String>>,
}

impl MapCalloutState {
    pub fn new(catalog: MapCatalog, include_custom_variants: bool) -> Self {
        Self {
            catalog,
            include_custom_variants,
            active: false,
            realm_idx: 0,
            map_idx: 0,
            variant_idx: 0,
            realm_only: false,
            flipped_180: false,
            hidden_in_match: false,
            picker_open: false,
            picker_query: String::new(),
            picker_deadline: 0.0,
            picker_timeout_span: PICKER_OPEN_TIMEOUT_SEC,
            hotkey_sources: HashMap::new(),
            mod_sources: HashMap::new(),
        }
    }

    pub fn allowed_variants(&self, map_def: &MapDef) -> Vec<usize> {
        if map_def.variants.is_empty() {
            return vec![0];
        }
        if self.include_custom_variants {
            return (0..map_def.variants.len()).collect();
        }
        let std: Vec<usize> = map_def
            .variants
            .iter()
            .enumerate()
            .filter(|(_, v)| v.pool == "standard")
            .map(|(i, _)| i)
            .collect();
        if std.is_empty() {
            vec![0]
        } else {
            std
        }
    }

    pub fn set_include_custom_variants(&mut self, enabled: bool) -> bool {
        if self.include_custom_variants == enabled {
            return false;
        }
        self.include_custom_variants = enabled;
        if !self.catalog.realms.is_empty() {
            let map_def = &self.catalog.realms[self.realm_idx].maps[self.map_idx];
            let allowed = self.allowed_variants(map_def);
            if !allowed.contains(&self.variant_idx) {
                self.variant_idx = allowed[0];
            }
        }
        true
    }

    pub fn select_map(
        &mut self,
        realm_idx: usize,
        map_idx: usize,
        variant_idx: usize,
        realm_only: bool,
    ) -> bool {
        if self.catalog.realms.is_empty() {
            return false;
        }
        let r_idx = realm_idx.min(self.catalog.realms.len() - 1);
        let realm = &self.catalog.realms[r_idx];
        let m_idx = map_idx.min(realm.maps.len().saturating_sub(1));
        let map_def = &realm.maps[m_idx];
        let allowed = self.allowed_variants(map_def);
        let v_idx = if allowed.contains(&variant_idx) {
            variant_idx
        } else {
            allowed[0]
        };
        self.realm_idx = r_idx;
        self.map_idx = m_idx;
        self.variant_idx = v_idx;
        self.active = true;
        self.realm_only = realm_only;
        self.hidden_in_match = false;
        self.flipped_180 = false;
        true
    }

    pub fn select_by_slug(&mut self, slug: &str, variant_idx: usize) -> bool {
        for (r_idx, realm) in self.catalog.realms.iter().enumerate() {
            for (m_idx, map_def) in realm.maps.iter().enumerate() {
                if map_def.slug == slug {
                    return self.select_map(r_idx, m_idx, variant_idx, false);
                }
            }
        }
        false
    }

    pub fn replace_catalog(&mut self, new_catalog: MapCatalog) {
        let prev_slug = self
            .catalog
            .realms
            .get(self.realm_idx)
            .and_then(|r| r.maps.get(self.map_idx))
            .map(|m| m.slug.clone());
        let was_active = self.active;
        let prev_variant = self.variant_idx;
        self.catalog = new_catalog;
        self.realm_idx = 0;
        self.map_idx = 0;
        self.variant_idx = 0;
        if was_active {
            if let Some(slug) = prev_slug {
                if !self.select_by_slug(&slug, prev_variant) {
                    self.active = false;
                }
            }
        }
    }

    pub fn apply_ocr_match(&mut self, m: OcrMatch) -> bool {
        self.select_map(m.realm_idx, m.map_idx, m.variant_idx, m.realm_only)
    }

    pub fn reset_idle(&mut self) -> bool {
        let changed = self.active
            || self.hidden_in_match
            || self.flipped_180
            || self.picker_open
            || !self.picker_query.is_empty();
        self.active = false;
        self.realm_only = false;
        self.hidden_in_match = false;
        self.flipped_180 = false;
        self.picker_open = false;
        self.picker_query.clear();
        changed
    }

    pub fn on_lobby_return(&mut self) -> bool {
        self.reset_idle()
    }

    pub fn seed_demo(&mut self) {
        if !self.select_by_slug("coal-tower", 0) {
            self.select_map(0, 0, 0, false);
        }
    }

    pub fn handle_modifier(&mut self, name: &str, pressed: bool, source: &str) {
        if pressed {
            self.mod_sources
                .entry(name.to_string())
                .or_default()
                .insert(source.to_string());
            return;
        }
        if let Some(sources) = self.mod_sources.get_mut(name) {
            sources.remove(source);
            if sources.is_empty() {
                self.mod_sources.remove(name);
            }
        }
    }

    pub fn handle_hotkey(
        &mut self,
        key: &str,
        pressed: bool,
        source: &str,
        picker_key: &str,
        now: f64,
    ) -> Option<&'static str> {
        if key.is_empty() {
            return None;
        }
        if !pressed {
            if let Some(sources) = self.hotkey_sources.get_mut(key) {
                sources.remove(source);
                if sources.is_empty() {
                    self.hotkey_sources.remove(key);
                }
            }
            return None;
        }
        let sources = self.hotkey_sources.entry(key.to_string()).or_default();
        let was_down = !sources.is_empty();
        sources.insert(source.to_string());
        if was_down || !self.mod_sources.is_empty() {
            return None;
        }
        if !picker_key.is_empty() && key == picker_key {
            return Some(self.toggle_picker(now));
        }
        None
    }

    pub fn toggle_picker(&mut self, now: f64) -> &'static str {
        if self.picker_open {
            self.picker_open = false;
            self.picker_query.clear();
            return "picker_close";
        }
        self.picker_open = true;
        self.picker_query.clear();
        self.picker_timeout_span = PICKER_OPEN_TIMEOUT_SEC;
        self.picker_deadline = now + PICKER_OPEN_TIMEOUT_SEC;
        "picker_open"
    }

    pub fn tick(&mut self, now: f64) -> bool {
        if !self.picker_open {
            return false;
        }
        if now >= self.picker_deadline {
            self.picker_open = false;
            self.picker_query.clear();
            return true;
        }
        false
    }

    pub fn filtered_maps(&self, limit: usize) -> Vec<PickerItem> {
        let q = norm_phrase(self.picker_query.trim());
        let q_tokens: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(u8, usize, usize, PickerItem)> = Vec::new();

        for (r_idx, realm) in self.catalog.realms.iter().enumerate() {
            let r_norm = norm_phrase(&realm.name);
            let r_de = norm_phrase(&realm.de_name);
            let r_short = norm_phrase(&realm.short_name);
            let r_aliases: Vec<String> = realm.aliases.iter().map(|a| norm_phrase(a)).collect();

            for (m_idx, map_def) in realm.maps.iter().enumerate() {
                let item = PickerItem {
                    realm_idx: r_idx,
                    map_idx: m_idx,
                    map_name: map_def.name.clone(),
                    realm_short: realm.short_name.clone(),
                    slug: map_def.slug.clone(),
                };
                if q.is_empty() {
                    scored.push((0, r_idx, m_idx, item));
                    continue;
                }
                let m_norm = norm_phrase(&map_def.name);
                let m_de = norm_phrase(&map_def.de_name);
                let m_aliases: Vec<String> = map_def.aliases.iter().map(|a| norm_phrase(a)).collect();

                let mut hay_parts = vec![m_norm.as_str(), m_de.as_str(), r_norm.as_str(), r_de.as_str(), r_short.as_str()];
                for a in &m_aliases {
                    hay_parts.push(a.as_str());
                }
                for a in &r_aliases {
                    hay_parts.push(a.as_str());
                }
                let haystack = hay_parts.join(" ");

                let rank = if m_norm.starts_with(&q) || m_de.starts_with(&q) {
                    Some(0)
                } else if m_norm.split_whitespace().any(|w| w.starts_with(&q))
                    || m_de.split_whitespace().any(|w| w.starts_with(&q))
                {
                    Some(1)
                } else if m_norm.contains(&q) || m_de.contains(&q) {
                    Some(2)
                } else if m_aliases.iter().any(|a| a.starts_with(&q) || a.contains(&q)) {
                    Some(3)
                } else if r_short.starts_with(&q)
                    || r_short.contains(&q)
                    || r_norm.contains(&q)
                    || r_de.contains(&q)
                    || r_aliases.iter().any(|a| a.contains(&q))
                {
                    Some(4)
                } else if !q_tokens.is_empty() && q_tokens.iter().all(|tok| haystack.contains(tok))
                {
                    Some(5)
                } else {
                    None
                };

                if let Some(rk) = rank {
                    scored.push((rk, r_idx, m_idx, item));
                }
            }
        }

        scored.sort_by_key(|e| (e.0, e.1, e.2));
        scored
            .into_iter()
            .take(limit.max(1))
            .map(|e| e.3)
            .collect()
    }

    pub fn handle_picker_input(&mut self, token: &str, now: f64) -> bool {
        if !self.picker_open {
            return false;
        }
        let key = token.to_uppercase();
        if key == "ESC" {
            self.picker_open = false;
            self.picker_query.clear();
            return true;
        }
        if key == "ENTER" {
            let matches = self.filtered_maps(5);
            if let Some(chosen) = matches.first() {
                self.select_map(chosen.realm_idx, chosen.map_idx, 0, false);
            }
            self.picker_open = false;
            self.picker_query.clear();
            return true;
        }
        if matches!(
            key.as_str(),
            "1" | "2" | "3" | "4" | "5" | "KP1" | "KP2" | "KP3" | "KP4" | "KP5"
        ) {
            let pick_idx = (key.as_bytes()[key.len() - 1] - b'1') as usize;
            let matches = self.filtered_maps(5);
            if let Some(chosen) = matches.get(pick_idx) {
                self.select_map(chosen.realm_idx, chosen.map_idx, 0, false);
                self.picker_open = false;
                self.picker_query.clear();
                return true;
            }
            self.picker_timeout_span = PICKER_TYPE_TIMEOUT_SEC;
            self.picker_deadline = now + PICKER_TYPE_TIMEOUT_SEC;
            return false;
        }
        if key == "BACKSPACE" {
            self.picker_query.pop();
            self.picker_timeout_span = PICKER_TYPE_TIMEOUT_SEC;
            self.picker_deadline = now + PICKER_TYPE_TIMEOUT_SEC;
            return true;
        }
        if key == "SPACE" {
            if !self.picker_query.is_empty() && !self.picker_query.ends_with(' ') {
                self.picker_query.push(' ');
            }
            self.picker_timeout_span = PICKER_TYPE_TIMEOUT_SEC;
            self.picker_deadline = now + PICKER_TYPE_TIMEOUT_SEC;
            return true;
        }
        if key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase() {
            if self.picker_query.len() < 28 {
                self.picker_query.push(key.as_bytes()[0] as char);
            }
            self.picker_timeout_span = PICKER_TYPE_TIMEOUT_SEC;
            self.picker_deadline = now + PICKER_TYPE_TIMEOUT_SEC;
            return true;
        }
        false
    }

    /// Execute a named callout control action (used by user-configurable Controls hotkeys).
    pub fn trigger_action(&mut self, action: &str, now: f64) -> Option<&'static str> {
        match action {
            "picker" => Some(self.toggle_picker(now)),
            "rescan" => Some("rescan"),
            "idle" => {
                self.reset_idle();
                Some("idle")
            }
            "hide" => {
                self.hidden_in_match = !self.hidden_in_match;
                Some("hidden_toggled")
            }
            "flip" => {
                if !self.active && !self.catalog.realms.is_empty() {
                    self.select_map(self.realm_idx, self.map_idx, self.variant_idx, false);
                }
                self.flipped_180 = !self.flipped_180;
                Some("flipped")
            }
            "prev_realm" | "next_realm" => {
                if self.catalog.realms.is_empty() {
                    return None;
                }
                let n = self.catalog.realms.len();
                let next_r = if !self.active {
                    if action == "next_realm" { 0 } else { n - 1 }
                } else if action == "next_realm" {
                    (self.realm_idx + 1) % n
                } else {
                    (self.realm_idx + n - 1) % n
                };
                self.select_map(next_r, 0, 0, false);
                Some("realm_changed")
            }
            "prev_map" | "next_map" => {
                if self.catalog.realms.is_empty() {
                    return None;
                }
                let n = self.catalog.realms[self.realm_idx].maps.len();
                let next_m = if !self.active {
                    if action == "next_map" { 0 } else { n - 1 }
                } else if action == "next_map" {
                    (self.map_idx + 1) % n
                } else {
                    (self.map_idx + n - 1) % n
                };
                self.select_map(self.realm_idx, next_m, 0, false);
                Some("map_changed")
            }
            "prev_variant" | "next_variant" => {
                if self.catalog.realms.is_empty() {
                    return None;
                }
                let map_def = &self.catalog.realms[self.realm_idx].maps[self.map_idx];
                let allowed = self.allowed_variants(map_def);
                let next_v = if !self.active {
                    allowed[0]
                } else {
                    let cur_pos = allowed
                        .iter()
                        .position(|&v| v == self.variant_idx)
                        .unwrap_or(0);
                    if action == "next_variant" {
                        allowed[(cur_pos + 1) % allowed.len()]
                    } else {
                        allowed[(cur_pos + allowed.len() - 1) % allowed.len()]
                    }
                };
                self.variant_idx = next_v;
                self.active = true;
                self.realm_only = false;
                self.hidden_in_match = false;
                Some("variant_changed")
            }
            _ => None,
        }
    }

    pub fn handle_numpad(&mut self, key: &str, now: f64) -> Option<&'static str> {
        let token = key.to_uppercase();
        if self.picker_open {
            if matches!(token.as_str(), "KP1" | "KP2" | "KP3" | "KP4" | "KP5") {
                return if self.handle_picker_input(&token, now) {
                    Some("selected")
                } else {
                    None
                };
            }
            if token == "KPDOT" {
                self.toggle_picker(now);
                return Some("picker_close");
            }
            if token == "KPENTER" {
                if !self.picker_query.trim().is_empty() {
                    self.handle_picker_input("ENTER", now);
                    return Some("selected");
                }
                self.toggle_picker(now);
                return Some("picker_close");
            }
        }

        if matches!(token.as_str(), "KPDOT" | "KPENTER") {
            return Some(self.toggle_picker(now));
        }
        if token == "KP8" {
            return Some("rescan");
        }
        if token == "KP2" {
            self.reset_idle();
            return Some("idle");
        }
        if token == "KP0" {
            self.hidden_in_match = !self.hidden_in_match;
            return Some("hidden_toggled");
        }
        if token == "KP5" {
            if !self.active && !self.catalog.realms.is_empty() {
                self.select_map(self.realm_idx, self.map_idx, self.variant_idx, false);
            }
            self.flipped_180 = !self.flipped_180;
            return Some("flipped");
        }
        if self.catalog.realms.is_empty() {
            return None;
        }
        if matches!(token.as_str(), "KP7" | "KP9") {
            let n = self.catalog.realms.len();
            let next_r = if !self.active {
                if token == "KP9" { 0 } else { n - 1 }
            } else if token == "KP9" {
                (self.realm_idx + 1) % n
            } else {
                (self.realm_idx + n - 1) % n
            };
            self.select_map(next_r, 0, 0, false);
            return Some("realm_changed");
        }
        if matches!(token.as_str(), "KP4" | "KP6") {
            let n = self.catalog.realms[self.realm_idx].maps.len();
            let next_m = if !self.active {
                if token == "KP6" { 0 } else { n - 1 }
            } else if token == "KP6" {
                (self.map_idx + 1) % n
            } else {
                (self.map_idx + n - 1) % n
            };
            self.select_map(self.realm_idx, next_m, 0, false);
            return Some("map_changed");
        }
        if matches!(token.as_str(), "KP1" | "KP3") {
            let map_def = &self.catalog.realms[self.realm_idx].maps[self.map_idx];
            let allowed = self.allowed_variants(map_def);
            let next_v = if !self.active {
                allowed[0]
            } else {
                let cur_pos = allowed
                    .iter()
                    .position(|&v| v == self.variant_idx)
                    .unwrap_or(0);
                if token == "KP3" {
                    allowed[(cur_pos + 1) % allowed.len()]
                } else {
                    allowed[(cur_pos + allowed.len() - 1) % allowed.len()]
                }
            };
            self.variant_idx = next_v;
            self.active = true;
            self.realm_only = false;
            self.hidden_in_match = false;
            return Some("variant_changed");
        }
        None
    }

    pub fn snapshot(&mut self, now: f64) -> MapCalloutSnapshot {
        self.tick(now);
        let picker_rem = if self.picker_open {
            (self.picker_deadline - now).max(0.0)
        } else {
            0.0
        };
        let picker_items = if self.picker_open {
            self.filtered_maps(5)
        } else {
            Vec::new()
        };

        if self.hidden_in_match && !self.picker_open {
            return MapCalloutSnapshot {
                mode: "hidden".to_string(),
                realm: None,
                map_def: None,
                variant: None,
                variant_pos: 0,
                variant_total: 0,
                floors: Vec::new(),
                orientation: String::new(),
                flipped_180: self.flipped_180,
                hidden_in_match: true,
                realm_only: false,
                picker_open: false,
                picker_query: String::new(),
                picker_remaining: 0.0,
                picker_timeout: PICKER_OPEN_TIMEOUT_SEC,
                picker_items: Vec::new(),
            };
        }

        if !self.active || self.catalog.realms.is_empty() {
            return MapCalloutSnapshot {
                mode: "idle".to_string(),
                realm: None,
                map_def: None,
                variant: None,
                variant_pos: 0,
                variant_total: 0,
                floors: Vec::new(),
                orientation: String::new(),
                flipped_180: false,
                hidden_in_match: self.hidden_in_match,
                realm_only: false,
                picker_open: self.picker_open,
                picker_query: self.picker_query.clone(),
                picker_remaining: picker_rem,
                picker_timeout: self.picker_timeout_span,
                picker_items,
            };
        }

        let realm = self.catalog.realms[self.realm_idx].clone();
        let map_def = realm.maps[self.map_idx].clone();
        let allowed = self.allowed_variants(&map_def);
        let v_idx = if allowed.contains(&self.variant_idx) {
            self.variant_idx
        } else {
            allowed[0]
        };
        let variant = map_def.variants[v_idx].clone();
        let v_pos = allowed.iter().position(|&v| v == v_idx).unwrap_or(0) + 1;
        let floors = variant
            .floors
            .iter()
            .map(|f| transform_floor(f, self.flipped_180))
            .collect();
        let orientation = if self.flipped_180 {
            flip_orientation_180(&variant.orientation)
        } else {
            variant.orientation.clone()
        };

        MapCalloutSnapshot {
            mode: "active".to_string(),
            realm: Some(realm),
            map_def: Some(map_def),
            variant: Some(variant),
            variant_pos: v_pos,
            variant_total: allowed.len(),
            floors,
            orientation,
            flipped_180: self.flipped_180,
            hidden_in_match: self.hidden_in_match,
            realm_only: self.realm_only,
            picker_open: self.picker_open,
            picker_query: self.picker_query.clone(),
            picker_remaining: picker_rem,
            picker_timeout: self.picker_timeout_span,
            picker_items,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ocr_flip_and_picker_match_python() {
        let cat = load_embedded_catalog();
        assert_eq!(cat.realms.len(), 22);
        assert_eq!(cat.maps.len(), 46);
        let total_variants: usize = cat.maps.iter().map(|m| m.variants.len()).sum();
        assert_eq!(total_variants, 59);

        // German Autohaven realm-substring guard: Azarov must NOT be overridden by Schrottplatz!
        let m1 = match_ocr_banner("AZAROVS RUHESTAETTE | AUTOHAVEN-SCHROTTPLATZ", &cat).unwrap();
        assert_eq!(cat.realms[m1.realm_idx].maps[m1.map_idx].slug, "azarovs-resting-place");

        // False positive rejection (HUD / killer alias)
        assert!(match_ocr_banner("BACK [ESC] FPS 120 PING 34", &cat).is_none());

        // 180° clock rotation
        assert_eq!(rotate_clock_180(12), 6);
        assert_eq!(rotate_clock_180(3), 9);
        assert_eq!(flip_cardinal_180("N"), "S");
    }

    #[test]
    fn ocr_luma_exclude_rects_and_white_mask_preprocessing_work() {
        let black_png = encode_png_rgb(32, 16, &vec![0u8; 32 * 16 * 3]);
        assert!(png_average_luma(&black_png).unwrap() < 0.5);

        let mut scene = vec![30u8; 32 * 16 * 3];
        // Bright white text block inside noisy dark scene
        for y in 4..10 {
            for x in 4..12 {
                let i = (y * 32 + x) * 3;
                scene[i] = 245;
                scene[i + 1] = 245;
                scene[i + 2] = 245;
            }
        }
        let scene_png = encode_png_rgb(32, 16, &scene);
        assert!(png_average_luma(&scene_png).unwrap() > 35.0);
        let (mask_png, contrast_png) = preprocess_banner_png_for_ocr(&scene_png, &[]);
        assert!(mask_png.starts_with(b"\x89PNG"));
        assert!(contrast_png.starts_with(b"\x89PNG"));
        // Mask inverts white text to black on bright white background -> high average luma
        assert!(png_average_luma(&mask_png).unwrap() > 180.0);

        let excl = compute_banner_exclude_rects(100, 500, 800, 400, &[(50, 550, 120, 80), (950, 550, 100, 80)]);
        assert_eq!(excl, vec![(0, 50, 70, 80)]);
    }

    #[test]
    fn default_catalog_url_targets_app_subdomain_directly() {
        assert!(DEFAULT_CATALOG_URL.starts_with("https://app.entity-tracker.com/"));
    }
}

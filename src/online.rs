//! What comes from the internet besides lyrics and updates, each only once it's switched on in
//! Settings > Tabs > Home, and Start menu: the weather where you are (open-meteo.com, told a city's rough position)
//! and currency rates (frankfurter.dev, told nothing). Nothing old is shown as if it were new.

use super::*;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};

/// To the notch: there's news about the weather, or a place was found.
pub(crate) const WM_WEATHER: u32 = WM_APP + 46;
/// The weather is asked for this often, and after a failure sooner, then less and less.
const EVERY: Duration = Duration::from_secs(30 * 60);
const AGAIN: [u64; 4] = [60, 180, 600, 1800];
/// Weather older than this isn't shown.
const OLD: Duration = Duration::from_secs(2 * 3600);
/// Banks set the rates once a day.
const RATES_FOR: Duration = Duration::from_secs(12 * 3600);

/// Where you are: a city, and roughly where that is (within a kilometre).
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Place {
    pub(crate) name: String,
    pub(crate) at: (f32, f32),
}

impl Place {
    /// "Berlin|52.52|13.41", as it's kept in settings.ini.
    pub(crate) fn parse(text: &str) -> Option<Place> {
        let mut parts = text.trim().rsplitn(3, '|');
        let (lon, lat, name) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
        let there = |v: f32, most: f32| v.is_finite() && v.abs() <= most;
        (there(lat, 90.0) && there(lon, 180.0) && !name.is_empty()).then(|| Place { name: name.to_string(), at: (lat, lon) })
    }

    pub(crate) fn text(&self) -> String {
        format!("{}|{:.2}|{:.2}", self.name.replace(['|', '\n', '\r'], " "), self.at.0, self.at.1)
    }
}

/// One of the next hours. `at` is Unix time, as in `Day`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Hour {
    pub(crate) at: i64,
    pub(crate) now: f32,
    pub(crate) code: u8,
    pub(crate) day: bool,
}

/// One of the days, `at` its midnight there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Day {
    pub(crate) at: i64,
    pub(crate) code: u8,
    pub(crate) low: f32,
    pub(crate) high: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Weather {
    /// Degrees Celsius: now, and today's highest and lowest.
    pub(crate) now: f32,
    pub(crate) high: f32,
    pub(crate) low: f32,
    /// How likely rain is today, %.
    pub(crate) rain: Option<u8>,
    code: u8,
    day: bool,
    /// What's to come, from this hour and today on; and how far the time there is from Unix time.
    pub(crate) hours: Vec<Hour>,
    pub(crate) days: Vec<Day>,
    pub(crate) offset: i64,
    since: Instant,
}

/// The weather now, or why there's none.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) enum Sky {
    #[default]
    Asking,
    Here(Weather),
    Failed,
}

/// Looking for a place by name.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) enum Search {
    #[default]
    Idle,
    Asking,
    Found(Place),
    Nowhere,
    Failed,
}

#[derive(Clone, Default)]
struct State {
    sky: Sky,
    search: Search,
}

enum Say {
    /// The weather there from now on; None: no more.
    At(Option<Place>),
    Find(String),
    /// Game mode: ask nothing until it's over.
    Rest(bool),
}

pub(crate) struct Online {
    say: Sender<Say>,
    state: Arc<Mutex<State>>,
}

/// The number after `"key":`, or the first of its list.
fn number(json: &str, key: &str) -> Option<f64> {
    let from = json.split_once(&format!("\"{key}\":"))?.1.trim_start_matches([' ', '[']);
    from[..from.find([',', ']', '}']).unwrap_or(from.len())].trim().parse().ok()
}

/// The list after `"key":`; what isn't a number in it is None.
fn numbers(json: &str, key: &str) -> Vec<Option<f64>> {
    let list = json.split_once(&format!("\"{key}\":[")).and_then(|p| p.1.split_once(']')).map_or("", |p| p.0);
    list.split(',').map(|n| n.trim().parse().ok()).collect()
}

/// The lists under these names, put together one by one; one with something missing is left out.
fn together<const N: usize>(json: &str, keys: [&str; N]) -> Vec<[f64; N]> {
    let all = keys.map(|k| numbers(json, k));
    let one = |i: usize| {
        let row: Vec<f64> = all.iter().filter_map(|l| l.get(i).copied().flatten()).collect();
        row.try_into().ok()
    };
    (0..all[0].len()).filter_map(one).collect()
}

fn read_weather(json: &str) -> Option<Weather> {
    // The units come before, under the same names.
    let now = json.split_once("\"current\":")?.1;
    let day = json.split_once("\"daily\":")?.1;
    let hour = json.split_once("\"hourly\":").map_or("", |p| p.1);
    Some(Weather {
        hours: together(hour, ["time", "temperature_2m", "weather_code", "is_day"]).into_iter().map(|[at, now, code, day]| Hour { at: at as i64, now: now as f32, code: code as u8, day: day != 0.0 }).collect(),
        days: together(day, ["time", "weather_code", "temperature_2m_min", "temperature_2m_max"]).into_iter().map(|[at, code, low, high]| Day { at: at as i64, code: code as u8, low: low as f32, high: high as f32 }).collect(),
        offset: number(json, "utc_offset_seconds").unwrap_or(0.0) as i64,
        now: number(now, "temperature_2m")? as f32,
        code: number(now, "weather_code")? as u8,
        day: number(now, "is_day") != Some(0.0),
        high: number(day, "temperature_2m_max")? as f32,
        low: number(day, "temperature_2m_min")? as f32,
        rain: number(day, "precipitation_probability_max").map(|r| r.clamp(0.0, 100.0) as u8),
        since: Instant::now(),
    })
}

fn read_place(json: &str) -> Option<Place> {
    let first = json.split_once("\"results\":")?.1;
    Some(Place { name: lyrics::string_field(first, "name")?, at: (number(first, "latitude")? as f32, number(first, "longitude")? as f32) })
}

impl Online {
    pub(crate) fn start(tell: HWND) -> Online {
        let (say, said) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let (ours, tell) = (state.clone(), tell.0 as isize);
        let _ = std::thread::Builder::new().name("weather".into()).spawn(move || {
            let set = |change: &dyn Fn(&mut State)| {
                if let Ok(mut s) = ours.lock() {
                    change(&mut s);
                }
                // SAFETY: a message without anything in it.
                let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), WM_WEATHER, WPARAM(0), LPARAM(0)) };
            };
            let (mut place, mut failed, mut next): (Option<Place>, usize, Instant) = (None, 0, Instant::now());
            let mut rests = false;
            loop {
                let word = match place {
                    _ if rests => said.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    None => said.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some(_) => said.recv_timeout(next.saturating_duration_since(Instant::now())),
                };
                match word {
                    Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Say::At(to)) => {
                        if to == place {
                            continue;
                        }
                        (place, failed, next) = (to, 0, Instant::now());
                        set(&|s| s.sky = Sky::Asking);
                        continue;
                    }
                    Ok(Say::Rest(on)) => {
                        rests = on;
                        continue;
                    }
                    Ok(Say::Find(name)) => {
                        set(&|s| s.search = Search::Asking);
                        let path = format!("/v1/search?count=1&format=json&name={}", lyrics::encode(&name));
                        let found = match claude::https("GET", "geocoding-api.open-meteo.com", &path, "", "") {
                            Some((200, json)) => read_place(&json).map_or(Search::Nowhere, Search::Found),
                            _ => Search::Failed,
                        };
                        set(&|s| s.search = found.clone());
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let Some(at) = place.as_ref().map(|p| p.at) else { continue };
                let path = format!("/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,weather_code,is_day&hourly=temperature_2m,weather_code,is_day&forecast_hours=12&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&timeformat=unixtime&forecast_days=10", at.0, at.1);
                let answer = claude::https_wait("GET", "api.open-meteo.com", &path, "", "");
                let wait = answer.as_ref().and_then(|a| a.2).map_or(Duration::ZERO, |s| Duration::from_secs(s.min(86_400) as u64));
                match answer.filter(|a| a.0 == 200).and_then(|a| read_weather(&a.1)) {
                    Some(weather) => {
                        (failed, next) = (0, Instant::now() + EVERY.max(wait));
                        set(&|s| s.sky = Sky::Here(weather.clone()));
                    }
                    None => {
                        next = Instant::now() + Duration::from_secs(AGAIN[failed.min(AGAIN.len() - 1)]).max(wait);
                        failed += 1;
                        set(&|s| if !matches!(s.sky, Sky::Here(_)) { s.sky = Sky::Failed });
                    }
                }
            }
        });
        Online { say, state }
    }

    pub(crate) fn at(&self, place: Option<Place>) {
        let _ = self.say.send(Say::At(place));
    }

    pub(crate) fn rest(&self, on: bool) {
        let _ = self.say.send(Say::Rest(on));
    }

    pub(crate) fn find(&self, name: &str) {
        let _ = self.say.send(Say::Find(name.to_string()));
    }

    pub(crate) fn sky(&self) -> Sky {
        match self.state.lock().map(|s| s.sky.clone()).unwrap_or_default() {
            Sky::Here(w) if w.since.elapsed() > OLD => Sky::Failed,
            sky => sky,
        }
    }

    pub(crate) fn search(&self) -> Search {
        self.state.lock().map(|s| s.search.clone()).unwrap_or_default()
    }

    /// The place found has been taken.
    pub(crate) fn taken(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.search = Search::Idle;
        }
    }
}

impl Weather {
    pub(crate) fn words(&self) -> &'static str {
        match self.code {
            0 => "Clear",
            1 => "Mostly clear",
            2 => "Partly cloudy",
            3 => "Cloudy",
            45 | 48 => "Fog",
            51..=57 => "Drizzle",
            61..=67 => "Rain",
            71..=77 => "Snow",
            80..=82 => "Showers",
            85 | 86 => "Snow showers",
            95..=99 => "Thunderstorm",
            _ => "",
        }
    }

    pub(crate) fn icon(&self) -> (Icon, u32) {
        picture(self.code, self.day)
    }
}

/// The icon for a weather code, by day or by night, and its colour.
pub(crate) fn picture(code: u8, day: bool) -> (Icon, u32) {
    match code {
        0 | 1 if day => (Icon::Sun, BRIGHT_YELLOW),
        0 | 1 => (Icon::Moon, 0xD0D0FF),
        45 | 48 => (Icon::Fog, 0xC7C7CC),
        51..=67 | 80..=82 => (Icon::Rain, 0x64D2FF),
        71..=77 | 85 | 86 => (Icon::Snow, 0xE5F2FF),
        95..=99 => (Icon::Storm, BRIGHT_YELLOW),
        _ => (Icon::Cloud, 0xD1D1D6),
    }
}

/// Degrees as they're said where Windows is set up for.
pub(crate) fn degrees(c: f32) -> String {
    let c = if sysinfo::uses_fahrenheit() { c * 1.8 + 32.0 } else { c };
    format!("{}\u{b0}", c.round() as i32)
}

// ---- Currency rates

#[derive(Default)]
struct Rates {
    /// Against the euro, and of which day.
    of: HashMap<String, f64>,
    day: String,
    since: Option<Instant>,
    asking: bool,
    /// Not again before then.
    after: Option<Instant>,
}

static RATES: Mutex<Option<Rates>> = Mutex::new(None);

fn read_rates(json: &str) -> Option<(HashMap<String, f64>, String)> {
    let list = json.split_once("\"rates\":{")?.1.split_once('}')?.0;
    let mut of: HashMap<String, f64> = list.split(',').filter_map(|one| one.split_once(':')).filter_map(|(k, v)| Some((k.trim().trim_matches('"').to_string(), v.trim().parse().ok().filter(|v| *v > 0.0)?))).collect();
    of.insert("EUR".into(), 1.0);
    (of.len() > 5).then(|| (of, claude::field(json, "date").unwrap_or("").to_string()))
}

pub(crate) enum Rate {
    Is(answers::Answer),
    Asking,
    Failed,
    Unknown,
}

/// So much money in the other currency, by today's rate. If that isn't here yet it's asked for,
/// and `tell` gets `msg` when it is.
pub(crate) fn convert(m: &answers::Money, tell: HWND, msg: u32) -> Rate {
    let Ok(mut lock) = RATES.lock() else { return Rate::Failed };
    let rates = lock.get_or_insert_with(Rates::default);
    if rates.since.is_some_and(|s| s.elapsed() < RATES_FOR) {
        let (Some(from), Some(to)) = (rates.of.get(m.from), rates.of.get(m.to)) else { return Rate::Unknown };
        let out = (m.amount * to / from * 100.0).round() / 100.0;
        let mut answer = answers::number(out, format!("{} {}, rate of {}", answers::plain(m.amount), m.from, rates.day));
        answer.say = format!("{} {}", answer.say, m.to);
        return Rate::Is(answer);
    }
    if rates.asking {
        return Rate::Asking;
    }
    if rates.after.is_some_and(|a| a > Instant::now()) {
        return Rate::Failed;
    }
    rates.asking = true;
    let tell = tell.0 as isize;
    std::thread::spawn(move || {
        let answer = claude::https_wait("GET", "api.frankfurter.dev", "/v1/latest?base=EUR", "", "");
        let wait = answer.as_ref().and_then(|a| a.2).unwrap_or(60).clamp(60, 86_400);
        let read = answer.filter(|a| a.0 == 200).and_then(|a| read_rates(&a.1));
        if let Some(rates) = RATES.lock().ok().as_mut().and_then(|r| r.as_mut()) {
            rates.asking = false;
            match read {
                Some((of, day)) => (rates.of, rates.day, rates.since) = (of, day, Some(Instant::now())),
                None => rates.after = Some(Instant::now() + Duration::from_secs(wait as u64)),
            }
        }
        // SAFETY: a message without anything in it.
        let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0)) };
    });
    Rate::Asking
}

impl App {
    /// The weather is asked for while it's on, you've said where, and there's a page to show it.
    pub(crate) fn update_weather(&mut self) {
        let place = self.prefs.city.clone().filter(|_| self.prefs.weather && self.fancy());
        if place.is_some() && self.online.is_none() {
            self.online = Some(Online::start(self.hwnd));
        }
        if let Some(online) = &self.online {
            online.at(place);
        }
    }

    /// News: draw it, or take the place that was found.
    pub(crate) unsafe fn on_weather(&mut self) {
        let Some(online) = &self.online else { return };
        if let Search::Found(place) = online.search() {
            online.taken();
            self.prefs.city = Some(place);
            self.prefs.weather = true;
            self.prefs.save();
            self.update_weather();
        }
        self.prefs_changed();
        if self.hovered && self.page_kind() == Page::Home {
            self.set_expanded(true);
            self.redraw();
        }
    }

    /// Look for a city that was typed.
    pub(crate) unsafe fn find_city(&mut self, name: &str) {
        let hwnd = self.hwnd;
        self.online.get_or_insert_with(|| Online::start(hwnd)).find(name.trim());
    }
}

#[cfg(test)]
#[path = "tests/online.rs"]
pub(crate) mod tests;

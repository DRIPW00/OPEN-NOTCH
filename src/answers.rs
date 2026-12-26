//! Answers in Start's search: sums, percentages, units, the time elsewhere, days until a date, and
//! money if currency rates are on. All worked out here; only the rates come from the internet
//! (online.rs).

use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};

use crate::when;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Answer {
    /// As it's shown, as it's copied, and what it's the answer to.
    pub(crate) say: String,
    pub(crate) copy: String,
    pub(crate) how: String,
}

/// So much of one currency in another.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Money {
    pub(crate) amount: f64,
    pub(crate) from: &'static str,
    pub(crate) to: &'static str,
}

pub(crate) fn number(say: f64, how: String) -> Answer {
    Answer { say: grouped(&plain(say)), copy: plain(say), how }
}

/// `v` with at most ten digits that count.
pub(crate) fn plain(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let size = v.abs().log10().floor() as i32;
    if !(-7..15).contains(&size) {
        let text = format!("{v:.8e}");
        let (n, e) = text.split_once('e').unwrap_or((&text, "0"));
        return format!("{}e{e}", n.trim_end_matches('0').trim_end_matches('.'));
    }
    let text = format!("{v:.*}", (9 - size).clamp(0, 12) as usize);
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.into() }
}

/// 1234567.5 as 1,234,567.5.
fn grouped(text: &str) -> String {
    let (sign, rest) = text.strip_prefix('-').map_or(("", text), |r| ("-", r));
    let (whole, part) = rest.split_once('.').map_or((rest, None), |(w, p)| (w, Some(p)));
    if whole.contains('e') || rest.contains('e') {
        return text.into();
    }
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}{}", part.map(|p| format!(".{p}")).unwrap_or_default())
}

// ---- Sums

struct Sum<'a> {
    left: &'a [char],
    /// Something was worked out, not just a number typed.
    done: bool,
    deep: u32,
}

/// A number, and whether it's a percentage.
type Part = (f64, bool);

impl Sum<'_> {
    fn skip(&mut self) {
        while self.left.first().is_some_and(|c| c.is_whitespace()) {
            self.left = &self.left[1..];
        }
    }

    fn eat(&mut self, any: &[char]) -> Option<char> {
        self.skip();
        let c = *self.left.first().filter(|c| any.contains(c))?;
        self.left = &self.left[1..];
        Some(c)
    }

    /// The word that comes next, if it's `word`.
    fn word(&mut self, word: &str) -> bool {
        self.skip();
        let n = word.chars().count();
        let there = self.left.len() >= n && self.left[..n].iter().copied().eq(word.chars()) && !self.left.get(n).is_some_and(|c| c.is_alphanumeric());
        if there {
            self.left = &self.left[n..];
        }
        there
    }

    fn all(&mut self) -> Option<Part> {
        self.deep += 1;
        if self.deep > 60 {
            return None; // brackets without end
        }
        let mut v = self.term()?;
        while let Some(op) = self.eat(&['+', '-', '\u{2212}']) {
            let by = self.term()?;
            let much = if by.1 && !v.1 { v.0 * by.0 } else { by.0 }; // 240 + 18%
            v = (v.0 + if op == '+' { much } else { -much }, v.1 && by.1);
            self.done = true;
        }
        self.deep -= 1;
        Some(v)
    }

    fn term(&mut self) -> Option<Part> {
        let mut v = self.sign()?;
        loop {
            let (op, of) = if let Some(op) = self.eat(&['*', '/', '\u{d7}', '\u{f7}']) {
                (op, false)
            } else if self.word("x") || self.word("times") {
                ('*', false)
            } else if v.1 && self.word("of") {
                ('*', true)
            } else if v.1 && self.word("off") {
                let from = self.sign()?;
                (v, self.done) = ((from.0 * (1.0 - v.0), false), true);
                continue;
            } else if self.word("mod") {
                ('%', false)
            } else if self.left.first() == Some(&'(') {
                ('*', false) // 2(3 + 4)
            } else {
                break;
            };
            let by = self.sign()?;
            v = match op {
                '*' | '\u{d7}' => (v.0 * by.0, !of && v.1 && by.1),
                '%' => (v.0.rem_euclid(by.0), false),
                _ => (v.0 / by.0, false),
            };
            self.done = true;
        }
        Some(v)
    }

    fn sign(&mut self) -> Option<Part> {
        match self.eat(&['-', '\u{2212}', '+']) {
            Some('+') => self.sign(),
            Some(_) => self.sign().map(|v| (-v.0, v.1)),
            None => self.power(),
        }
    }

    fn power(&mut self) -> Option<Part> {
        let v = self.one()?;
        let double = self.left.starts_with(&['*', '*']);
        if double {
            self.left = &self.left[2..];
        }
        if double || self.eat(&['^']).is_some() {
            self.done = true;
            return Some((v.0.powf(self.sign()?.0), false));
        }
        Some(v)
    }

    fn one(&mut self) -> Option<Part> {
        self.skip();
        if self.eat(&['(']).is_some() {
            let v = self.all()?;
            self.eat(&[')']); // the last one may be missing while you type
            return self.after(v.0);
        }
        type Act = fn(f64) -> f64;
        let acts: [(&str, Act); 10] = [("sqrt", f64::sqrt), ("cbrt", f64::cbrt), ("sin", |v| v.to_radians().sin()), ("cos", |v| v.to_radians().cos()), ("tan", |v| v.to_radians().tan()), ("ln", f64::ln), ("log", f64::log10), ("abs", f64::abs), ("round", f64::round), ("\u{221a}", f64::sqrt)];
        for (name, act) in acts {
            if self.left.iter().copied().take(name.chars().count()).eq(name.chars()) {
                self.left = &self.left[name.chars().count()..];
                self.deep += 1;
                if self.deep > 60 {
                    return None;
                }
                self.done = true;
                let v = self.one()?;
                return Some((act(v.0), false));
            }
        }
        if self.word("pi") || self.word("\u{3c0}") {
            self.done = true;
            return self.after(std::f64::consts::PI);
        }
        let n = self.left.iter().take_while(|c| c.is_ascii_digit() || **c == '.' || **c == ',').count();
        let text: String = self.left[..n].iter().collect();
        self.left = &self.left[n..];
        self.after(amount(&text)?)
    }

    fn after(&mut self, v: f64) -> Option<Part> {
        if self.eat(&['%']).is_some() { Some((v / 100.0, true)) } else { Some((v, false)) }
    }
}

/// "1,234.5", "1234,5": a comma before three digits groups them, else it's a decimal one.
fn amount(text: &str) -> Option<f64> {
    if text.is_empty() {
        return None;
    }
    let groups = text.split(['.']).next().unwrap_or("").split(',').skip(1).all(|g| g.len() == 3);
    let text = if groups || text.contains('.') { text.replace(',', "") } else { text.replacen(',', ".", 1) };
    text.parse().ok()
}

fn sum(typed: &str) -> Option<Answer> {
    let low: Vec<char> = typed.trim().trim_end_matches('=').to_lowercase().chars().collect();
    // Dates and phone numbers aren't sums.
    let only = |sep: char| typed.split(sep).count() > 2 && typed.split(sep).all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if only('/') || only('-') {
        return None;
    }
    let mut sum = Sum { left: &low, done: false, deep: 0 };
    let v = sum.all()?;
    sum.skip();
    (sum.left.is_empty() && sum.done && v.0.is_finite()).then(|| {
        let v = if v.1 { v.0 * 100.0 } else { v.0 };
        // 0.1 + 0.2: what's left of counting in twos.
        number(if v.abs() < 1e-12 { 0.0 } else { v }, typed.trim().trim_end_matches('=').trim().to_string())
    })
}

// ---- Units

/// Names (the first is shown), and how many of the group's own unit one is.
type Unit = (&'static [&'static str], f64);

const UNITS: [&[Unit]; 10] = [
    &[(&["m", "meter", "metre"], 1.0), (&["km", "kilometer", "kilometre"], 1000.0), (&["cm", "centimeter", "centimetre"], 0.01), (&["mm", "millimeter", "millimetre"], 0.001), (&["mi", "mile"], 1609.344), (&["yd", "yard"], 0.9144), (&["ft", "foot", "feet", "'"], 0.3048), (&["in", "inch", "inches", "\""], 0.0254), (&["nmi", "nautical mile"], 1852.0)],
    &[(&["kg", "kilo", "kilogram"], 1.0), (&["g", "gram"], 0.001), (&["mg", "milligram"], 1e-6), (&["t", "tonne", "ton"], 1000.0), (&["lb", "pound"], 0.453_592_37), (&["oz", "ounce"], 0.028_349_523_125), (&["st", "stone"], 6.350_293_18)],
    &[(&["l", "liter", "litre"], 1.0), (&["ml", "milliliter", "millilitre"], 0.001), (&["cl", "centiliter", "centilitre"], 0.01), (&["gal", "gallon"], 3.785_411_784), (&["qt", "quart"], 0.946_352_946), (&["pt", "pint"], 0.473_176_473), (&["cup"], 0.236_588_236_5), (&["fl oz", "floz", "fluid ounce"], 0.029_573_529_562_5), (&["tbsp", "tablespoon"], 0.014_786_764_781), (&["tsp", "teaspoon"], 0.004_928_921_594)],
    &[(&["km/h", "kmh", "kph"], 1.0), (&["mph", "miles per hour", "mi/h"], 1.609_344), (&["m/s", "mps"], 3.6), (&["kn", "knot"], 1.852)],
    &[(&["B", "byte"], 1.0), (&["KB", "kilobyte"], 1e3), (&["MB", "megabyte"], 1e6), (&["GB", "gigabyte"], 1e9), (&["TB", "terabyte"], 1e12), (&["KiB", "kibibyte"], 1024.0), (&["MiB", "mebibyte"], 1_048_576.0), (&["GiB", "gibibyte"], 1_073_741_824.0), (&["TiB", "tebibyte"], 1_099_511_627_776.0), (&["bit"], 0.125), (&["Mbit", "megabit"], 125_000.0), (&["Gbit", "gigabit"], 125_000_000.0)],
    &[(&["m\u{b2}", "m2", "sqm", "square meter", "square metre"], 1.0), (&["km\u{b2}", "km2", "square kilometer", "square kilometre"], 1e6), (&["ft\u{b2}", "ft2", "sqft", "sq ft", "square foot", "square feet"], 0.092_903_04), (&["acre"], 4_046.856_422_4), (&["ha", "hectare"], 10_000.0), (&["mi\u{b2}", "mi2", "square mile"], 2_589_988.110_336)],
    &[(&["s", "sec", "second"], 1.0), (&["min", "minute"], 60.0), (&["h", "hr", "hour"], 3600.0), (&["day"], 86_400.0), (&["week"], 604_800.0), (&["month"], 2_629_746.0), (&["year"], 31_556_952.0), (&["ms", "millisecond"], 0.001)],
    &[(&["kcal", "calorie"], 4184.0), (&["cal"], 4.184), (&["J", "joule"], 1.0), (&["kJ", "kilojoule"], 1000.0), (&["Wh", "watt hour"], 3600.0), (&["kWh", "kilowatt hour"], 3.6e6)],
    &[(&["bar"], 100_000.0), (&["psi"], 6_894.757_293_168), (&["Pa", "pascal"], 1.0), (&["kPa", "kilopascal"], 1000.0), (&["hPa", "mbar"], 100.0), (&["atm", "atmosphere"], 101_325.0)],
    &[(&["kW", "kilowatt"], 1000.0), (&["W", "watt"], 1.0), (&["hp", "horsepower"], 745.699_871_582_27), (&["PS"], 735.498_75)],
];
const HEAT: [&[&str]; 3] = [&["\u{b0}C", "c", "celsius", "centigrade"], &["\u{b0}F", "f", "fahrenheit"], &["K", "kelvin"]];

/// Is `word` that name? Also with an s; its case counts only if another unit differs by that.
fn is_named(word: &str, names: &[&str]) -> bool {
    let low = word.to_lowercase();
    names.iter().any(|n| {
        let n = n.to_lowercase();
        low == n || n.len() > 1 && low.strip_suffix('s') == Some(&n)
    })
}

fn unit(word: &str) -> Option<(usize, &'static Unit)> {
    let find = |same: &dyn Fn(&[&str]) -> bool| UNITS.iter().enumerate().find_map(|(g, list)| list.iter().find(|u| same(u.0)).map(|u| (g, u)));
    find(&|names| names.contains(&word)).or_else(|| find(&|names| is_named(word, names)))
}

fn heat(word: &str) -> Option<usize> {
    let word = word.trim_start_matches('\u{b0}').trim();
    HEAT.iter().position(|names| is_named(word, names))
}

/// "5 miles in km" as 5, "miles", "km".
fn asked(typed: &str) -> Option<(f64, &str, &str)> {
    let typed = typed.trim();
    // The last one there is: "5 in to cm". By characters of `typed` itself: lower case can be longer.
    let (at, n) = typed.char_indices().rev().find_map(|(i, _)| {
        let word = [" in ", " to ", " as ", " = ", " into "].iter().find(|w| typed[i..].get(..w.len()).is_some_and(|t| t.eq_ignore_ascii_case(w)))?;
        Some((i, word.len()))
    })?;
    let (left, to) = (&typed[..at], &typed[at + n..]);
    let left = left.trim();
    let minus = left.starts_with(['-', '\u{2212}']);
    let left = left.trim_start_matches(['-', '\u{2212}']);
    let end = left.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(left.len());
    let v = if end == 0 { 1.0 } else { amount(&left[..end])? };
    Some((if minus { -v } else { v }, left[end..].trim(), to.trim()))
}

fn units(typed: &str) -> Option<Answer> {
    let (v, from, to) = asked(typed)?;
    if let (Some(a), Some(b)) = (heat(from), heat(to)) {
        let c = [v, (v - 32.0) / 1.8, v - 273.15][a];
        let out = [c, c * 1.8 + 32.0, c + 273.15][b];
        let answer = number((out * 100.0).round() / 100.0, format!("{} {}", plain(v), HEAT[a][0]));
        return Some(Answer { say: format!("{} {}", answer.say, HEAT[b][0]), ..answer });
    }
    // "in" is a unit and a word between two.
    let ((g, a), (h, b)) = (unit(from)?, unit(to)?);
    (g == h).then(|| {
        let out = v * a.1 / b.1;
        // Six digits that count are enough for what's measured.
        let size = if out == 0.0 { 0 } else { out.abs().log10().floor() as i32 };
        let k = 10f64.powi((5 - size).clamp(0, 12));
        let out = if size > 5 { out } else { (out * k).round() / k };
        let answer = number(out, format!("{} {}", grouped(&plain(v)), a.0[0]));
        Answer { say: format!("{} {}", answer.say, b.0[0]), ..answer }
    })
}

// ---- The time elsewhere

/// Places, and Windows' name for their time zone.
const PLACES: [(&[&str], &str); 65] = [
    (&["utc", "gmt"], "UTC"),
    (&["london", "uk", "england", "edinburgh", "manchester"], "GMT Standard Time"),
    (&["dublin", "ireland"], "GMT Standard Time"),
    (&["lisbon", "portugal"], "GMT Standard Time"),
    (&["reykjavik", "iceland"], "Greenwich Standard Time"),
    (&["paris", "france", "madrid", "spain", "brussels", "belgium", "copenhagen", "denmark", "barcelona"], "Romance Standard Time"),
    (&["berlin", "germany", "munich", "hamburg", "amsterdam", "netherlands", "rome", "italy", "milan", "vienna", "austria", "zurich", "switzerland", "geneva", "stockholm", "sweden", "oslo", "norway", "cet"], "W. Europe Standard Time"),
    (&["warsaw", "poland", "zagreb", "croatia"], "Central European Standard Time"),
    (&["prague", "budapest", "hungary", "belgrade", "serbia"], "Central Europe Standard Time"),
    (&["athens", "greece", "bucharest", "romania"], "GTB Standard Time"),
    (&["helsinki", "finland", "kyiv", "kiev", "ukraine", "riga", "tallinn", "vilnius", "sofia"], "FLE Standard Time"),
    (&["istanbul", "turkey"], "Turkey Standard Time"),
    (&["moscow", "russia"], "Russian Standard Time"),
    (&["cairo", "egypt"], "Egypt Standard Time"),
    (&["johannesburg", "south africa", "cape town"], "South Africa Standard Time"),
    (&["lagos", "nigeria"], "W. Central Africa Standard Time"),
    (&["nairobi", "kenya"], "E. Africa Standard Time"),
    (&["casablanca", "morocco"], "Morocco Standard Time"),
    (&["jerusalem", "israel", "tel aviv"], "Israel Standard Time"),
    (&["riyadh", "saudi arabia", "kuwait", "doha", "qatar"], "Arab Standard Time"),
    (&["tehran", "iran"], "Iran Standard Time"),
    (&["dubai", "abu dhabi", "uae"], "Arabian Standard Time"),
    (&["karachi", "pakistan", "lahore", "islamabad"], "Pakistan Standard Time"),
    (&["delhi", "new delhi", "mumbai", "india", "bangalore", "bengaluru", "chennai", "kolkata", "hyderabad", "pune", "ist"], "India Standard Time"),
    (&["colombo", "sri lanka"], "Sri Lanka Standard Time"),
    (&["kathmandu", "nepal"], "Nepal Standard Time"),
    (&["dhaka", "bangladesh"], "Bangladesh Standard Time"),
    (&["yangon", "myanmar"], "Myanmar Standard Time"),
    (&["bangkok", "thailand", "hanoi", "vietnam", "jakarta", "ho chi minh city"], "SE Asia Standard Time"),
    (&["beijing", "china", "shanghai", "shenzhen", "hong kong"], "China Standard Time"),
    (&["singapore", "kuala lumpur", "malaysia", "manila", "philippines", "bali"], "Singapore Standard Time"),
    (&["taipei", "taiwan"], "Taipei Standard Time"),
    (&["perth"], "W. Australia Standard Time"),
    (&["tokyo", "japan", "osaka", "kyoto", "jst"], "Tokyo Standard Time"),
    (&["seoul", "korea", "south korea", "busan"], "Korea Standard Time"),
    (&["darwin"], "AUS Central Standard Time"),
    (&["adelaide"], "Cen. Australia Standard Time"),
    (&["brisbane"], "E. Australia Standard Time"),
    (&["sydney", "melbourne", "canberra", "australia"], "AUS Eastern Standard Time"),
    (&["hobart"], "Tasmania Standard Time"),
    (&["auckland", "new zealand", "wellington"], "New Zealand Standard Time"),
    (&["fiji"], "Fiji Standard Time"),
    (&["honolulu", "hawaii"], "Hawaiian Standard Time"),
    (&["anchorage", "alaska"], "Alaskan Standard Time"),
    (&["los angeles", "la", "san francisco", "sf", "seattle", "california", "las vegas", "san diego", "portland", "pst", "pdt", "pt", "pacific"], "Pacific Standard Time"),
    (&["vancouver"], "British Columbia Standard Time"),
    (&["phoenix", "arizona"], "US Mountain Standard Time"),
    (&["denver", "colorado", "salt lake city", "mst", "mdt", "mountain"], "Mountain Standard Time"),
    (&["calgary"], "Alberta Standard Time"),
    (&["winnipeg"], "Manitoba Standard Time"),
    (&["chicago", "dallas", "houston", "austin", "texas", "minneapolis", "cst", "cdt", "central"], "Central Standard Time"),
    (&["mexico city", "mexico"], "Central Standard Time (Mexico)"),
    (&["new york", "nyc", "ny", "boston", "washington", "miami", "atlanta", "toronto", "philadelphia", "detroit", "montreal", "est", "edt", "et", "eastern"], "Eastern Standard Time"),
    (&["halifax"], "Atlantic Standard Time"),
    (&["st johns", "newfoundland"], "Newfoundland Standard Time"),
    (&["bogota", "colombia", "lima", "peru", "quito", "ecuador"], "SA Pacific Standard Time"),
    (&["caracas", "venezuela"], "Venezuela Standard Time"),
    (&["santiago", "chile"], "Pacific SA Standard Time"),
    (&["buenos aires", "argentina"], "Argentina Standard Time"),
    (&["sao paulo", "s\u{e3}o paulo", "rio", "rio de janeiro", "brazil", "brasilia"], "E. South America Standard Time"),
    (&["montevideo", "uruguay"], "Montevideo Standard Time"),
    (&["minsk", "belarus"], "Belarus Standard Time"),
    (&["tbilisi"], "Georgian Standard Time"),
    (&["baku"], "Azerbaijan Standard Time"),
    (&["tashkent", "uzbekistan"], "West Asia Standard Time"),
];

struct Place {
    name: String,
    zone: DYNAMIC_TIME_ZONE_INFORMATION,
}

fn place(text: &str) -> Option<Place> {
    let low = text.trim().trim_end_matches('?').trim().to_lowercase();
    let key = PLACES.iter().find(|p| p.0.contains(&low.as_str()))?.1;
    /// Windows reads each from the registry: once is enough.
    static ZONES: std::sync::OnceLock<Vec<(String, DYNAMIC_TIME_ZONE_INFORMATION)>> = std::sync::OnceLock::new();
    let zones = ZONES.get_or_init(|| {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // SAFETY: fills the struct it's given, one zone after another.
        (0..400).map_while(|i| (unsafe { EnumDynamicTimeZoneInformation(i, &mut zone) } == 0).then_some(zone)).map(|z| (String::from_utf16_lossy(z.TimeZoneKeyName.split(|c| *c == 0).next().unwrap_or_default()), z)).collect()
    });
    let of = |key: &str| zones.iter().find(|z| z.0 == key).map(|z| z.1);
    // Since autumn 2026 these keep summer time all year. A Windows that hasn't heard of it has others that do.
    let found = of(key).or_else(|| match key {
        "British Columbia Standard Time" => of("US Mountain Standard Time"),
        "Alberta Standard Time" => of("Canada Central Standard Time"),
        "Manitoba Standard Time" => of("SA Pacific Standard Time"),
        _ => None,
    })?;
    let name = if low.len() <= 3 { low.to_uppercase() } else { low.split(' ').map(|w| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>()).collect::<Vec<_>>().join(" ") };
    Some(Place { name, zone: found })
}

/// "8:30 PM", or " tomorrow" after it if the day isn't the same.
fn at_time(at: i64, today: i64) -> (String, String) {
    let day = match at.div_euclid(when::DAY) - today.div_euclid(when::DAY) {
        0 => "",
        1 => " tomorrow",
        -1 => " yesterday",
        _ => "",
    };
    let time = crate::sysinfo::time_of(&when::system(at));
    (format!("{time}{day}"), time)
}

/// "time in Tokyo", "3pm London" (what's that here?), "3pm London in Tokyo", "3pm to London".
fn times(typed: &str, now: i64) -> Option<Answer> {
    let low = typed.trim().trim_end_matches('?').to_lowercase();
    let here = when::local_of(now, None);
    let bare = ["what time is it in ", "what's the time in ", "time in ", "time at ", "now in ", "time "].iter().find_map(|p| low.strip_prefix(p)).or_else(|| low.strip_suffix(" time")).or_else(|| low.strip_suffix(" now"));
    if let Some(there) = bare.and_then(place) {
        let at = when::local_of(now, Some(&there.zone));
        let (say, copy) = at_time(at, here);
        return Some(Answer { say, copy, how: format!("in {} now", there.name) });
    }
    let words: Vec<&str> = low.split_whitespace().collect();
    let (secs, n) = when::clock(&words)?;
    let rest = words[n..].join(" ");
    let one = |text: &str| place(text.trim_start_matches("in ").trim_start_matches("at "));
    let day = |zone: Option<&_>| when::local_of(now, zone).div_euclid(when::DAY) * when::DAY + secs;
    let shown = |at: i64| crate::sysinfo::time_of(&when::system(at));
    if let Some(to) = rest.strip_prefix("to ") {
        // Yours, there.
        let to = place(to)?;
        let (say, copy) = at_time(when::local_of(when::unix_of(day(None), None), Some(&to.zone)), day(None));
        return Some(Answer { say, copy, how: format!("in {} at {} here", to.name, shown(day(None))) });
    }
    if let Some((a, b)) = [" in ", " to "].iter().find_map(|w| rest.trim_start_matches("in ").split_once(w)).and_then(|(a, b)| Some((one(a)?, place(b)?))) {
        let from = day(Some(&a.zone));
        let (say, copy) = at_time(when::local_of(when::unix_of(from, Some(&a.zone)), Some(&b.zone)), from);
        return Some(Answer { say, copy, how: format!("in {} at {} in {}", b.name, shown(from), a.name) });
    }
    let there = one(&rest)?;
    let from = day(Some(&there.zone));
    let (say, copy) = at_time(when::local_of(when::unix_of(from, Some(&there.zone)), None), here);
    Some(Answer { say, copy, how: format!("here at {} in {}", shown(from), there.name) })
}

/// "days until 25 dec", "days to friday".
fn days(typed: &str, now: i64) -> Option<Answer> {
    let low = typed.trim().trim_end_matches('?').to_lowercase();
    let what = ["how many days until ", "how many days to ", "days until ", "days till ", "days to "].iter().find_map(|p| low.strip_prefix(p))?;
    let what = match what.trim() {
        "christmas" | "xmas" => "25 dec",
        "new year" | "new years" | "new year's" => "1 jan",
        "halloween" => "31 oct",
        other => other,
    };
    let here = when::local_of(now, None);
    let (rest, due) = when::read(what, here);
    let due = due.filter(|_| rest == "Reminder")?;
    let n = due.div_euclid(when::DAY) - here.div_euclid(when::DAY);
    let (y, m, d) = when::date(due);
    Some(Answer { say: if n == 1 { "1 day".into() } else { format!("{n} days") }, copy: n.to_string(), how: format!("until {d} {} {y}", crate::sysinfo::month_name(y, m)) })
}

// ---- Money

const MONEY: [(&str, &[&str]); 30] = [
    ("EUR", &["euro", "\u{20ac}"]), ("USD", &["dollar", "us dollar", "bucks", "$"]), ("GBP", &["pound", "quid", "sterling", "\u{a3}"]), ("JPY", &["yen", "\u{a5}"]), ("INR", &["rupee", "rs", "\u{20b9}"]), ("CHF", &["franc"]), ("CNY", &["yuan", "rmb"]), ("AUD", &["australian dollar"]), ("CAD", &["canadian dollar"]), ("NZD", &["new zealand dollar"]),
    ("SEK", &["swedish krona"]), ("NOK", &["norwegian krone"]), ("DKK", &["danish krone"]), ("PLN", &["zloty"]), ("CZK", &["koruna"]), ("HUF", &["forint"]), ("RON", &["leu"]), ("ISK", &["icelandic krona"]), ("TRY", &["lira"]), ("ILS", &["shekel"]),
    ("BRL", &["real", "reais"]), ("MXN", &["mexican peso"]), ("ZAR", &["rand"]), ("KRW", &["won"]), ("SGD", &["singapore dollar"]), ("HKD", &["hong kong dollar"]), ("THB", &["baht"]), ("IDR", &["rupiah"]), ("MYR", &["ringgit"]), ("PHP", &["philippine peso"]),
];

fn currency(word: &str) -> Option<&'static str> {
    let low = word.trim().to_lowercase();
    MONEY.iter().find(|m| m.0.eq_ignore_ascii_case(&low) || is_named(&low, m.1)).map(|m| m.0)
}

/// "20 usd in eur", "€20 in dollars".
pub(crate) fn money(typed: &str) -> Option<Money> {
    let typed = typed.trim();
    let sign = typed.chars().next().filter(|c| "\u{20ac}$\u{a3}\u{a5}\u{20b9}".contains(*c));
    let (amount, from, to) = asked(sign.map_or(typed, |c| &typed[c.len_utf8()..]))?;
    let from = match sign {
        Some(sign) if from.is_empty() => currency(&sign.to_string())?,
        Some(_) => return None,
        None => currency(from)?,
    };
    let to = currency(to)?;
    (from != to).then_some(Money { amount, from, to })
}

/// What was typed, answered; `now` in Unix time.
pub(crate) fn answer(typed: &str, now: i64) -> Option<Answer> {
    if typed.chars().count() < 3 {
        return None;
    }
    sum(typed).or_else(|| units(typed)).or_else(|| times(typed, now)).or_else(|| days(typed, now))
}

#[cfg(test)]
#[path = "tests/answers.rs"]
mod tests;

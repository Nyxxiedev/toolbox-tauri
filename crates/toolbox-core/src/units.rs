//! Unit converter: length, mass, temperature, data, speed and time.
//!
//! Port of `toolbox/tools/units.py` (pure logic only).

use serde::Serialize;

/// One selectable unit. `id` is the original Python unit label (also what
/// [`convert_unit`] expects), `label` is the same human label and `short` is
/// the symbol extracted from the parentheses, e.g. `(km)` → `km`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnitInfo {
    pub id: String,
    pub label: String,
    pub short: String,
}

/// A conversion category (Length, Mass, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnitCategory {
    pub id: String,
    pub label: String,
    pub units: Vec<UnitInfo>,
}

struct CategoryDef {
    id: &'static str,
    label: &'static str,
    units: &'static [(&'static str, f64)],
}

const CATEGORIES: &[CategoryDef] = &[
    CategoryDef {
        id: "length",
        label: "Length",
        units: &[
            ("Millimetre (mm)", 0.001),
            ("Centimetre (cm)", 0.01),
            ("Metre (m)", 1.0),
            ("Kilometre (km)", 1000.0),
            ("Inch (in)", 0.0254),
            ("Foot (ft)", 0.3048),
            ("Yard (yd)", 0.9144),
            ("Mile (mi)", 1609.344),
            ("Nautical mile (nmi)", 1852.0),
        ],
    },
    CategoryDef {
        id: "mass",
        label: "Mass",
        units: &[
            ("Milligram (mg)", 1e-6),
            ("Gram (g)", 1e-3),
            ("Kilogram (kg)", 1.0),
            ("Tonne (t)", 1000.0),
            ("Ounce (oz)", 0.028349523125),
            ("Pound (lb)", 0.45359237),
            ("Stone (st)", 6.35029318),
        ],
    },
    CategoryDef {
        id: "temperature",
        label: "Temperature",
        units: &[
            ("Celsius (°C)", 1.0),
            ("Fahrenheit (°F)", 1.0),
            ("Kelvin (K)", 1.0),
        ],
    },
    CategoryDef {
        id: "data",
        label: "Data",
        units: &[
            ("Byte (B)", 1.0),
            ("Kilobyte (kB, 1000)", 1e3),
            ("Megabyte (MB)", 1e6),
            ("Gigabyte (GB)", 1e9),
            ("Terabyte (TB)", 1e12),
            ("Kibibyte (KiB, 1024)", 1024.0),
            ("Mebibyte (MiB)", 1024.0 * 1024.0),
            ("Gibibyte (GiB)", 1024.0 * 1024.0 * 1024.0),
            ("Tebibyte (TiB)", 1024.0 * 1024.0 * 1024.0 * 1024.0),
        ],
    },
    CategoryDef {
        id: "speed",
        label: "Speed",
        units: &[
            ("Metre/second (m/s)", 1.0),
            ("Kilometre/hour (km/h)", 1.0 / 3.6),
            ("Mile/hour (mph)", 0.44704),
            ("Knot (kn)", 0.5144444444444445),
            ("Foot/second (ft/s)", 0.3048),
        ],
    },
    CategoryDef {
        id: "time",
        label: "Time",
        units: &[
            ("Millisecond (ms)", 0.001),
            ("Second (s)", 1.0),
            ("Minute (min)", 60.0),
            ("Hour (h)", 3600.0),
            ("Day (d)", 86400.0),
            ("Week (wk)", 604800.0),
        ],
    },
];

/// Short symbol from a label such as `Kilometre (km)` → `km`.
fn short_symbol(label: &str) -> String {
    if let Some(open) = label.rfind('(') {
        if label.ends_with(')') && open < label.len() - 1 {
            return label[open + 1..label.len() - 1].to_string();
        }
    }
    label.to_string()
}

/// All categories with their units, in the same order as the original.
pub fn categories() -> Vec<UnitCategory> {
    CATEGORIES
        .iter()
        .map(|cat| UnitCategory {
            id: cat.id.to_string(),
            label: cat.label.to_string(),
            units: cat
                .units
                .iter()
                .map(|(label, _)| UnitInfo {
                    id: label.to_string(),
                    label: label.to_string(),
                    short: short_symbol(label),
                })
                .collect(),
        })
        .collect()
}

fn find_category(category: &str) -> Option<&'static CategoryDef> {
    let needle = category.trim().to_lowercase();
    CATEGORIES
        .iter()
        .find(|c| c.id == needle || c.label.eq_ignore_ascii_case(&needle))
}

/// Resolve a unit key (exact label, case-insensitive label, or short symbol).
fn find_unit<'a>(cat: &'a CategoryDef, key: &str) -> Option<&'a str> {
    let key = key.trim();
    if let Some((label, _)) = cat.units.iter().find(|(l, _)| *l == key) {
        return Some(label);
    }
    if let Some((label, _)) = cat.units.iter().find(|(l, _)| l.eq_ignore_ascii_case(key)) {
        return Some(label);
    }
    cat.units
        .iter()
        .find(|(l, _)| short_symbol(l) == key)
        .map(|(l, _)| *l)
}

fn to_celsius(value: f64, unit: &str) -> f64 {
    if unit.starts_with("Celsius") {
        value
    } else if unit.starts_with("Fahrenheit") {
        (value - 32.0) * 5.0 / 9.0
    } else {
        value - 273.15
    }
}

fn from_celsius(value: f64, unit: &str) -> f64 {
    if unit.starts_with("Celsius") {
        value
    } else if unit.starts_with("Fahrenheit") {
        value * 9.0 / 5.0 + 32.0
    } else {
        value + 273.15
    }
}

/// Convert `value` from one unit to another within `category`.
///
/// `category` accepts the id (`"length"`) or label (`"Length"`). `from`/`to`
/// accept the original unit label (e.g. `"Kilometre (km)"`) or its short
/// symbol (`"km"`).
pub fn convert_unit(category: &str, from: &str, to: &str, value: f64) -> crate::Result<f64> {
    let cat = find_category(category)
        .ok_or_else(|| format!("Unknown unit category: {category}"))?;
    let from_label = find_unit(cat, from)
        .ok_or_else(|| format!("Unknown unit for {}: {from}", cat.label))?;
    let to_label = find_unit(cat, to)
        .ok_or_else(|| format!("Unknown unit for {}: {to}", cat.label))?;
    if cat.id == "temperature" {
        return Ok(from_celsius(to_celsius(value, from_label), to_label));
    }
    let from_factor = cat
        .units
        .iter()
        .find(|(l, _)| *l == from_label)
        .map(|(_, f)| *f)
        .unwrap_or(1.0);
    let to_factor = cat
        .units
        .iter()
        .find(|(l, _)| *l == to_label)
        .map(|(_, f)| *f)
        .unwrap_or(1.0);
    Ok(value * from_factor / to_factor)
}

/// Format a float like Python `f"{value:.6g}"` (scientific notation).
fn format_g6(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    // 5 digits after the decimal point in scientific notation = 6 sig figs.
    let raw = format!("{:.5e}", value);
    let (mantissa, exp) = match raw.split_once('e') {
        Some((m, e)) => (m, e),
        None => return raw,
    };
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    let exp_num: i32 = exp.parse().unwrap_or(0);
    let exp_str = if exp_num < 0 {
        format!("-{:02}", -exp_num)
    } else {
        format!("+{:02}", exp_num)
    };
    format!("{mantissa}e{exp_str}")
}

fn group_thousands(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Human-friendly number formatting without float noise, matching the
/// original: `0` for tiny values, 6 significant digits scientific notation
/// for extremes, up to 6 decimals with thousands separators otherwise and no
/// trailing zeros.
pub fn format_result(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 || value.abs() < 1e-12 {
        return "0".to_string();
    }
    if value.abs() >= 1e12 || value.abs() < 1e-6 {
        return format_g6(value);
    }
    let mut text = format!("{:.6}", value);
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    let (sign, body) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.as_str()),
    };
    let (whole, frac) = match body.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (body, None),
    };
    let grouped = group_thousands(whole);
    match frac {
        Some(f) if !f.is_empty() => format!("{sign}{grouped}.{f}"),
        _ => format!("{sign}{grouped}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
    }

    #[test]
    fn categories_match_original() {
        let cats = categories();
        assert_eq!(cats.len(), 6);
        let ids: Vec<_> = cats.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["length", "mass", "temperature", "data", "speed", "time"]);
        let length = &cats[0];
        assert_eq!(length.label, "Length");
        assert_eq!(length.units.len(), 9);
        assert_eq!(length.units[2].short, "m");
        assert_eq!(length.units[2].label, "Metre (m)");
        assert_eq!(length.units[8].short, "nmi");
        let data = cats.iter().find(|c| c.id == "data").unwrap();
        assert_eq!(data.units[1].short, "kB, 1000");
        assert_eq!(data.units[8].label, "Tebibyte (TiB)");
        let temp = cats.iter().find(|c| c.id == "temperature").unwrap();
        assert_eq!(temp.units[0].short, "°C");
    }

    #[test]
    fn conversions() {
        approx(convert_unit("length", "Kilometre (km)", "Metre (m)", 1.5).unwrap(), 1500.0);
        approx(convert_unit("Length", "Mile (mi)", "Kilometre (km)", 1.0).unwrap(), 1.609344);
        approx(convert_unit("length", "km", "m", 2.0).unwrap(), 2000.0);
        approx(convert_unit("mass", "Pound (lb)", "Kilogram (kg)", 1.0).unwrap(), 0.45359237);
        approx(convert_unit("mass", "Tonne (t)", "Gram (g)", 1.0).unwrap(), 1e6);
        approx(convert_unit("data", "Mebibyte (MiB)", "Byte (B)", 1.0).unwrap(), 1048576.0);
        approx(convert_unit("data", "Gigabyte (GB)", "Megabyte (MB)", 2.5).unwrap(), 2500.0);
        approx(convert_unit("speed", "Kilometre/hour (km/h)", "Metre/second (m/s)", 36.0).unwrap(), 10.0);
        approx(convert_unit("speed", "Knot (kn)", "Kilometre/hour (km/h)", 1.0).unwrap(), 1.852);
        approx(convert_unit("time", "Hour (h)", "Second (s)", 2.0).unwrap(), 7200.0);
        approx(convert_unit("time", "Week (wk)", "Day (d)", 1.0).unwrap(), 7.0);
    }

    #[test]
    fn temperature_offsets() {
        approx(convert_unit("temperature", "Celsius (°C)", "Fahrenheit (°F)", 0.0).unwrap(), 32.0);
        approx(convert_unit("temperature", "Celsius (°C)", "Fahrenheit (°F)", 100.0).unwrap(), 212.0);
        approx(convert_unit("temperature", "Fahrenheit (°F)", "Celsius (°C)", 32.0).unwrap(), 0.0);
        approx(convert_unit("temperature", "Celsius (°C)", "Kelvin (K)", 0.0).unwrap(), 273.15);
        approx(convert_unit("temperature", "Kelvin (K)", "Celsius (°C)", 273.15).unwrap(), 0.0);
        approx(convert_unit("temperature", "Fahrenheit (°F)", "Kelvin (K)", 212.0).unwrap(), 373.15);
    }

    #[test]
    fn invalid_units_error() {
        assert!(convert_unit("length", "Parsec (pc)", "Metre (m)", 1.0).is_err());
        assert!(convert_unit("nope", "Metre (m)", "Foot (ft)", 1.0).is_err());
        assert!(convert_unit("length", "Metre (m)", "Kilogram (kg)", 1.0).is_err());
    }

    #[test]
    fn formatting() {
        assert_eq!(format_result(0.0), "0");
        assert_eq!(format_result(1e-13), "0");
        assert_eq!(format_result(1234.5678), "1,234.5678");
        assert_eq!(format_result(1000.0), "1,000");
        assert_eq!(format_result(0.5), "0.5");
        assert_eq!(format_result(-1234.5), "-1,234.5");
        assert_eq!(format_result(1e12), "1e+12");
        assert_eq!(format_result(1.5e12), "1.5e+12");
        assert_eq!(format_result(1e-7), "1e-07");
        assert_eq!(format_result(1.234567e-7), "1.23457e-07");
        assert_eq!(format_result(100.0), "100");
        assert_eq!(format_result(0.000001), "0.000001");
    }
}

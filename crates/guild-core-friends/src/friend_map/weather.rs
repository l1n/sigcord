//! Asking Open-Meteo for the weather, and reading its answer. Free for
//! non-commercial use (under 10,000 requests a day), without a key; its data
//! is CC BY 4.0, which asks for a link beside it wherever it's shown
//! ([`CREDIT`]).

use super::wire::Weather;
use serde::Deserialize;

const URL: &str = "https://api.open-meteo.com/v1/forecast";
/// Shown beside the weather, as a link.
/// Not translated: Open-Meteo's own words for it.
pub const CREDIT: (&str, &str) = ("Weather data by Open-Meteo.com", "https://open-meteo.com/");
/// The most of an answer taken.
pub const MAX: usize = 16 * 1024;

/// For a point already rounded to 0.1° (about 10 km), and nothing else.
// Not translated: an address.
pub fn url(lat: f64, lon: f64) -> String {
    format!("{URL}?latitude={lat:.1}&longitude={lon:.1}&current=temperature_2m,weather_code")
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f32,
    weather_code: u16,
}

#[derive(Deserialize)]
struct Forecast {
    current: Current,
}

pub fn parse(body: &[u8]) -> Option<Weather> {
    let c = serde_json::from_slice::<Forecast>(body).ok()?.current;
    c.temperature_2m.is_finite().then(|| Weather { t: (c.temperature_2m * 10.0).round() / 10.0, c: c.weather_code })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open-Meteo's answer for the Eiffel Tower's 0.1°, as it came on
    /// 2026-12-23.
    const EIFFEL_TOWER: &str = r#"{"latitude":48.897175,"longitude":2.2927868,"generationtime_ms":0.1024007797241211,"utc_offset_seconds":0,"timezone":"GMT","timezone_abbreviation":"GMT","elevation":36.0,"current_units":{"time":"iso8601","interval":"seconds","temperature_2m":"°C","weather_code":"wmo code"},"current":{"time":"2026-12-23T10:45","interval":900,"temperature_2m":8.5,"weather_code":3}}"#;

    #[test]
    fn asks_for_a_rough_spot_and_reads_the_answer() {
        assert_eq!(url(48.9, 2.3), "https://api.open-meteo.com/v1/forecast?latitude=48.9&longitude=2.3&current=temperature_2m,weather_code");
        assert_eq!(parse(EIFFEL_TOWER.as_bytes()), Some(Weather { t: 8.5, c: 3 }));
        for junk in ["", "<html>Log in to the Wi-Fi</html>", r#"{"error":true,"reason":"..."}"#, r#"{"current":{"temperature_2m":null,"weather_code":3}}"#] {
            assert_eq!(parse(junk.as_bytes()), None, "{junk}");
        }
    }
}

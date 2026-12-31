//! Weather-specific text.
use muelle_weather::Condition;
pub struct Text {
    pub conditions: [&'static str; 11],
    pub title: &'static str,
    pub loading: &'static str,
    pub location_needed: &'static str,
    pub unavailable: &'static str,
    pub current_location: &'static str,
    pub saved_location: &'static str,
    pub stale: &'static str,
    pub settings: &'static str,
    pub disable: &'static str,
}
pub static TEXT: Text = Text {
    conditions: [
        "Clear",
        "Partly cloudy",
        "Overcast",
        "Fog",
        "Drizzle",
        "Rain",
        "Freezing rain",
        "Snow",
        "Showers",
        "Thunderstorm",
        "Weather unavailable",
    ],
    title: "Weather",
    loading: "Getting weather…",
    location_needed: "Choose location",
    unavailable: "Weather unavailable",
    current_location: "Current location",
    saved_location: "Saved location",
    stale: "Earlier data",
    settings: "Location and weather…",
    disable: "Turn off weather",
};
impl Text {
    pub fn condition(&self, condition: Condition) -> &'static str {
        self.conditions[match condition {
            Condition::Clear => 0,
            Condition::PartlyCloudy => 1,
            Condition::Overcast => 2,
            Condition::Fog => 3,
            Condition::Drizzle => 4,
            Condition::Rain => 5,
            Condition::FreezingRain => 6,
            Condition::Snow => 7,
            Condition::Showers => 8,
            Condition::Thunderstorm => 9,
            Condition::Unknown => 10,
        }]
    }
}

pub struct Text {
    pub hours: &'static str,
    pub hourly: &'static str,
    pub days: &'static str,
    pub today: &'static str,
    pub now: &'static str,
    pub feels: &'static str,
    pub wind: &'static str,
    pub offline: &'static str,
    pub rain: &'static str,
}
pub static TEXT: Text = Text {
    hours: "Hourly",
    hourly: "Next hours",
    days: "Next days",
    today: "Today",
    now: "Now",
    feels: "Feels like",
    wind: "Wind",
    offline: "Offline",
    rain: "Rain",
};

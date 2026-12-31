//! The pages of Windows' settings that the search knows, by the names they
//! have in Windows 11, and by other words for what is on them.
use muelle_core::apps::{Fit, fit, fold};

#[derive(Debug)]
pub struct Setting {
    pub name: &'static str,
    /// What opens it.
    pub address: &'static str,
    /// Other words for it.
    words: &'static str,
}

const fn page(name: &'static str, address: &'static str, words: &'static str) -> Setting {
    Setting {
        name,
        address,
        words,
    }
}

pub const PAGES: &[Setting] = &[
    page(
        "Display",
        "ms-settings:display",
        "screen monitor resolution scale brightness hdr orientation refresh rate",
    ),
    page(
        "Night light",
        "ms-settings:nightlight",
        "blue light warm screen",
    ),
    page(
        "Sound",
        "ms-settings:sound",
        "audio volume speakers headphones microphone output input",
    ),
    page(
        "Volume mixer",
        "ms-settings:apps-volume",
        "sound audio app volumes",
    ),
    page(
        "Playback and recording devices",
        "mmsys.cpl",
        "sound audio microphone speakers sample rate",
    ),
    page(
        "Bluetooth",
        "ms-settings:bluetooth",
        "headphones pair wireless",
    ),
    page(
        "Devices",
        "ms-settings:connecteddevices",
        "bluetooth usb connected",
    ),
    page("Printers & scanners", "ms-settings:printers", "print scan"),
    page(
        "Mouse",
        "ms-settings:mousetouchpad",
        "pointer speed scroll buttons",
    ),
    page("Touchpad", "ms-settings:devices-touchpad", "gestures"),
    page(
        "Mouse pointer",
        "ms-settings:easeofaccess-mousepointer",
        "cursor size colour color",
    ),
    page(
        "Typing",
        "ms-settings:typing",
        "keyboard autocorrect spelling",
    ),
    page("Pen & Windows Ink", "ms-settings:pen", "tablet stylus"),
    page("Cameras", "ms-settings:camera", "webcam"),
    page("AutoPlay", "ms-settings:autoplay", "usb drive memory card"),
    page("USB", "ms-settings:usb", ""),
    page(
        "Your Phone",
        "ms-settings:mobile-devices",
        "phone link android",
    ),
    page(
        "Network & internet",
        "ms-settings:network-status",
        "connection online",
    ),
    page(
        "Wi-Fi",
        "ms-settings:network-wifi",
        "wifi wireless internet network",
    ),
    page(
        "Ethernet",
        "ms-settings:network-ethernet",
        "cable internet network ip dns",
    ),
    page("VPN", "ms-settings:network-vpn", "network"),
    page(
        "Mobile hotspot",
        "ms-settings:network-mobilehotspot",
        "share internet",
    ),
    page(
        "Airplane mode",
        "ms-settings:network-airplanemode",
        "flight wireless",
    ),
    page("Proxy", "ms-settings:network-proxy", "network"),
    page(
        "Network connections",
        "ncpa.cpl",
        "adapter ethernet wifi ip dns",
    ),
    page("Data usage", "ms-settings:datausage", "network internet"),
    page(
        "Background",
        "ms-settings:personalization-background",
        "wallpaper desktop picture personalization",
    ),
    page(
        "Colors",
        "ms-settings:colors",
        "colours dark mode light mode accent transparency personalization",
    ),
    page(
        "Themes",
        "ms-settings:themes",
        "personalization desktop icons cursor",
    ),
    page(
        "Lock screen",
        "ms-settings:lockscreen",
        "screen saver personalization",
    ),
    page("Taskbar", "ms-settings:taskbar", "personalization"),
    page(
        "Start",
        "ms-settings:personalization-start",
        "personalization start menu",
    ),
    page("Fonts", "ms-settings:fonts", "typeface personalization"),
    page(
        "Apps & features",
        "ms-settings:appsfeatures",
        "uninstall remove programs installed apps",
    ),
    page(
        "Programs and Features",
        "appwiz.cpl",
        "uninstall remove apps installed",
    ),
    page(
        "Default apps",
        "ms-settings:defaultapps",
        "browser open with file types",
    ),
    page(
        "Startup apps",
        "ms-settings:startupapps",
        "autostart sign in boot",
    ),
    page(
        "Optional features",
        "ms-settings:optionalfeatures",
        "windows features add",
    ),
    page("Video playback", "ms-settings:videoplayback", "hdr"),
    page(
        "Notifications",
        "ms-settings:notifications",
        "alerts banners messages",
    ),
    page(
        "Focus assist",
        "ms-settings:quiethours",
        "do not disturb quiet notifications",
    ),
    page(
        "Power",
        "ms-settings:powersleep",
        "sleep screen off battery turn off energy",
    ),
    page(
        "Power plans",
        "powercfg.cpl",
        "high performance sleep energy",
    ),
    page(
        "Storage",
        "ms-settings:storagesense",
        "disk space clean up drive",
    ),
    page(
        "Disk Management",
        "diskmgmt.msc",
        "partition format drive letter ssd",
    ),
    page(
        "Multitasking",
        "ms-settings:multitasking",
        "snap windows desktops alt tab",
    ),
    page("Clipboard", "ms-settings:clipboard", "copy paste history"),
    page("Remote Desktop", "ms-settings:remotedesktop", ""),
    page(
        "Projecting to this PC",
        "ms-settings:project",
        "miracast wireless display",
    ),
    page("Nearby sharing", "ms-settings:crossdevice", "share send"),
    page(
        "Graphics",
        "ms-settings:display-advancedgraphics",
        "gpu video card performance",
    ),
    page(
        "About this PC",
        "ms-settings:about",
        "system name specifications windows version memory ram processor rename",
    ),
    page("Device Manager", "devmgmt.msc", "drivers hardware"),
    page(
        "Advanced system settings",
        "SystemPropertiesAdvanced.exe",
        "environment variables performance virtual memory path",
    ),
    page(
        "Windows Update",
        "ms-settings:windowsupdate",
        "check for updates",
    ),
    page(
        "Update history",
        "ms-settings:windowsupdate-history",
        "windows updates uninstall",
    ),
    page(
        "Troubleshoot",
        "ms-settings:troubleshoot",
        "fix problems help",
    ),
    page(
        "Recovery",
        "ms-settings:recovery",
        "reset this pc go back advanced startup bios uefi",
    ),
    page(
        "Activation",
        "ms-settings:activation",
        "product key licence license",
    ),
    page("For developers", "ms-settings:developers", "developer mode"),
    page(
        "Windows Security",
        "ms-settings:windowsdefender",
        "antivirus virus defender firewall protection",
    ),
    page(
        "Camera privacy",
        "ms-settings:privacy-webcam",
        "permission webcam",
    ),
    page(
        "Microphone privacy",
        "ms-settings:privacy-microphone",
        "permission",
    ),
    page(
        "Location",
        "ms-settings:privacy-location",
        "privacy permission",
    ),
    page("Find my device", "ms-settings:findmydevice", "lost"),
    page(
        "Your info",
        "ms-settings:yourinfo",
        "account picture microsoft",
    ),
    page(
        "Email & accounts",
        "ms-settings:emailandaccounts",
        "mail calendar",
    ),
    page(
        "Sign-in options",
        "ms-settings:signinoptions",
        "password pin windows hello fingerprint face login",
    ),
    page(
        "Other users",
        "ms-settings:otherusers",
        "family accounts add",
    ),
    page("Windows backup", "ms-settings:backup", "onedrive sync"),
    page("Date & time", "ms-settings:dateandtime", "clock time zone"),
    page(
        "Language & region",
        "ms-settings:regionlanguage",
        "keyboard layout format country",
    ),
    page("Speech", "ms-settings:speech", "voice"),
    page(
        "Game Mode",
        "ms-settings:gaming-gamemode",
        "games performance",
    ),
    page(
        "Xbox Game Bar",
        "ms-settings:gaming-gamebar",
        "games controller",
    ),
    page(
        "Captures",
        "ms-settings:gaming-gamedvr",
        "screen recording clips games",
    ),
    page(
        "Text size",
        "ms-settings:easeofaccess-display",
        "accessibility larger font",
    ),
    page(
        "Visual effects",
        "ms-settings:easeofaccess-visualeffects",
        "animation transparency",
    ),
    page(
        "Magnifier",
        "ms-settings:easeofaccess-magnifier",
        "zoom accessibility",
    ),
    page(
        "Color filters",
        "ms-settings:easeofaccess-colorfilter",
        "colours blind accessibility",
    ),
    page(
        "Contrast themes",
        "ms-settings:easeofaccess-highcontrast",
        "high contrast accessibility",
    ),
    page(
        "Narrator",
        "ms-settings:easeofaccess-narrator",
        "screen reader accessibility",
    ),
    page(
        "Captions",
        "ms-settings:easeofaccess-closedcaptioning",
        "subtitles accessibility",
    ),
    page(
        "Keyboard",
        "ms-settings:easeofaccess-keyboard",
        "sticky keys print screen accessibility",
    ),
];

/// The pages that `typed` means, best first: by their names, and after those
/// by the other words, which have to begin with it.
#[cfg(test)]
fn find(typed: &str) -> Vec<&'static Setting> {
    let mut found: Vec<(u8, &Setting)> = ranked(typed).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, page)| page).collect()
}

/// The same with how well each answers, 0 being its whole name.
pub fn ranked(typed: &str) -> impl Iterator<Item = (u8, &'static Setting)> {
    let typed = fold(typed.trim());
    let rank = move |page: &'static Setting| Some((rank(page.name, page.words, &typed)?, page));
    PAGES.iter().filter_map(rank)
}

/// `typed` folded and without spaces around it, `words` folded.
pub fn rank(name: &str, words: &str, typed: &str) -> Option<u8> {
    let name = fold(name);
    let by_name = fit(&name, typed).map(|fit| match fit {
        Fit::Whole => 0,
        Fit::Beginning => 1,
        Fit::Words => 2,
        Fit::Within => 4,
    });
    let begins = |part: &str| {
        let mut all = name.split_whitespace().chain(words.split_whitespace());
        all.any(|word| word.starts_with(part))
    };
    let by_words = (!typed.is_empty() && typed.split_whitespace().all(begins)).then_some(3);
    by_name.into_iter().chain(by_words).min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn settings_should_be_found_by_name_and_by_what_is_on_them() {
        let first = |typed: &str| find(typed).first().map(|page| page.name);
        assert_eq!(first("sound"), Some("Sound"));
        assert_eq!(first("blue"), Some("Bluetooth"));
        assert_eq!(first("wallpaper"), Some("Background"));
        assert_eq!(first("dark mode"), Some("Colors"));
        assert_eq!(first("uninstall"), Some("Apps & features"));
        assert_eq!(first("wifi"), Some("Wi-Fi"));
        assert_eq!(first("drivers"), Some("Device Manager"));
        assert!(find("").is_empty() && find("zqxjk").is_empty());
        // Its own name goes before a page that only has the word on it.
        let mouse: Vec<_> = find("mouse").iter().map(|page| page.name).collect();
        assert_eq!(mouse[..2], ["Mouse", "Mouse pointer"]);
    }

    #[test]
    fn each_page_should_be_there_once() {
        let names: HashSet<_> = PAGES.iter().map(|page| page.name).collect();
        let addresses: HashSet<_> = PAGES.iter().map(|page| page.address).collect();
        assert_eq!((names.len(), addresses.len()), (PAGES.len(), PAGES.len()));
        assert!(PAGES.iter().all(|page| fold(page.words) == page.words));
    }
}

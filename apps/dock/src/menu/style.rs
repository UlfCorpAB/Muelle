//! The right-click menus by name. To give a menu one of these looks, name it
//! where the menu is opened; to change a look, change its numbers here.
use crate::gfx::menu::paint;
use windows::{UI::Color, Win32::Graphics::Direct2D::Common::D2D1_COLOR_F};

/// How a menu looks. Both are glass, light or dark as the rest of Muelle is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuStyle {
    /// The "Mac menu", after macOS: compact, with a blue highlight, and
    /// symbols before the text. For the menu bar, the tray and the desktop.
    Mac,
    /// The "Phone menu", after the one of a held app on an iPhone: tall rows
    /// with hairlines between them, and symbols at the right end. For the
    /// dock.
    Phone,
}

/// Sizes in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    pub radius: f32,
    /// Around the rows.
    pub pad: f32,
    pub row: f32,
    /// What a row may be lowered to when the display is too small for all.
    pub least_row: f32,
    pub header: f32,
    pub header_size: f32,
    /// What parts two groups, and how much of it is drawn.
    pub divider: f32,
    pub divider_line: Line,
    /// From the menu's sides to the ends of a row's contents.
    pub left: f32,
    pub right: f32,
    /// Where a tick's middle is from the menu's side, and how much further in
    /// the text starts in a menu that has any.
    pub tick: f32,
    pub ticked: f32,
    pub text: f32,
    pub weight: i32,
    pub sign: f32,
    pub sign_place: SignPlace,
    pub least_width: f32,
    /// The highlight's corners; none for one from side to side.
    pub highlight: Option<f32>,
    pub hairlines: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    /// A thin one, so far from the menu's sides.
    Thin(f32),
    /// All of the divider, from side to side.
    Whole,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SignPlace {
    /// Before the text, in the middle of a column so wide, and so far from
    /// the text.
    Before(f32, f32),
    /// At the right end, at least so far from the text.
    After(f32),
}

/// What a menu is drawn in.
#[derive(Clone, Copy)]
pub struct Inks {
    pub text: D2D1_COLOR_F,
    pub soft: D2D1_COLOR_F,
    pub off: D2D1_COLOR_F,
    pub warns: D2D1_COLOR_F,
    pub line: D2D1_COLOR_F,
    pub divider: D2D1_COLOR_F,
    pub highlight: Color,
    /// The text over the highlight, where it is not the same.
    pub over: Option<D2D1_COLOR_F>,
    pub glass: Color,
}

const WHITE: D2D1_COLOR_F = paint(255, 255, 255, 1.0);

const fn color(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

impl MenuStyle {
    #[must_use]
    pub const fn measures(self) -> Measures {
        match self {
            Self::Mac => Measures {
                radius: 17.0,
                pad: 7.0,
                row: 29.0,
                least_row: 23.0,
                header: 24.0,
                header_size: 11.5,
                divider: 11.0,
                divider_line: Line::Thin(19.0),
                left: 17.0,
                right: 20.0,
                tick: 23.0,
                ticked: 17.0,
                text: 13.0,
                weight: 500,
                sign: 15.0,
                sign_place: SignPlace::Before(26.0, 4.0),
                least_width: 204.0,
                highlight: Some(10.0),
                hairlines: false,
            },
            Self::Phone => Measures {
                radius: 16.0,
                pad: 0.0,
                row: 38.0,
                least_row: 26.0,
                header: 28.0,
                header_size: 12.0,
                divider: 3.5,
                divider_line: Line::Whole,
                left: 14.0,
                right: 14.0,
                tick: 20.0,
                ticked: 18.0,
                text: 15.0,
                weight: 400,
                sign: 18.0,
                sign_place: SignPlace::After(20.0),
                least_width: 228.0,
                highlight: None,
                hairlines: true,
            },
        }
    }

    #[must_use]
    pub const fn inks(self, light: bool) -> Inks {
        let blue = color(10, 132, 255, 255);
        let (highlight, over, glass, line) = match (self, light) {
            (Self::Mac, false) => (blue, None, color(30, 30, 34, 128), 0.14),
            (Self::Mac, true) => (blue, Some(WHITE), color(246, 246, 250, 160), 0.13),
            (Self::Phone, false) => (color(255, 255, 255, 36), None, color(44, 44, 48, 189), 0.13),
            (Self::Phone, true) => (color(0, 0, 0, 22), None, color(248, 248, 251, 196), 0.12),
        };
        if light {
            Inks {
                text: paint(23, 23, 26, 1.0),
                soft: paint(20, 20, 24, 0.55),
                off: paint(20, 20, 24, 0.32),
                warns: paint(215, 0, 21, 1.0),
                line: paint(0, 0, 0, line),
                divider: paint(0, 0, 0, 0.12),
                highlight,
                over,
                glass,
            }
        } else {
            Inks {
                text: WHITE,
                soft: paint(255, 255, 255, 0.55),
                off: paint(255, 255, 255, 0.32),
                warns: paint(255, 90, 80, 1.0),
                line: paint(255, 255, 255, line),
                divider: paint(0, 0, 0, 0.3),
                highlight,
                over,
                glass,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_menus_dividers_should_be_half_of_the_concepts() {
        assert_eq!(MenuStyle::Phone.measures().divider, 7.0 / 2.0);
        assert_eq!(MenuStyle::Phone.measures().divider_line, Line::Whole);
    }

    #[test]
    fn only_a_highlight_that_hides_the_text_should_need_it_twice() {
        for style in [MenuStyle::Mac, MenuStyle::Phone] {
            for light in [false, true] {
                let inks = style.inks(light);
                let hides = inks.highlight.A == 255 && light;
                assert_eq!(inks.over.is_some(), hides, "{style:?}, light {light}");
            }
        }
    }
}

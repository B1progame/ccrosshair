//! Keeping a light crosshair visible on a bright background: when to turn it gray.

use crate::{Animation, Style};

/// The gray that stands in for a light color; it reads well on white.
pub const GRAY: [u8; 3] = [112, 112, 112];

/// Colors at least this light disappear on white (white, yellow, cyan, light green).
const LIGHT_COLOR: u8 = 140;
/// The background turns "bright" at the first value and stops being it below the second, so a
/// picture near the limit does not make the crosshair flicker.
const BRIGHT_FROM: u8 = 200;
const BRIGHT_UNTIL: u8 = 170;

/// Perceived lightness of a color, 0 to 255.
pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000) as u8
}

/// The middle value, so a few dark or white specks do not decide.
pub fn median(values: &mut [u8]) -> Option<u8> {
    if values.is_empty() {
        return None;
    }
    let middle = values.len() / 2;
    Some(*values.select_nth_unstable(middle).1)
}

/// Whether this crosshair can get lost on white. A rainbow one passes through light colors, so it
/// counts as light the whole time instead of switching back and forth.
pub fn can_get_lost(style: &Style) -> bool {
    let [r, g, b, _] = style.color_rgba;
    style.animation == Animation::Rainbow || luma(r, g, b) >= LIGHT_COLOR
}

/// Whether the background counts as bright, remembered between samples.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrightGround {
    pub on: bool,
}

impl BrightGround {
    /// Takes the background lightness; true when the answer changed.
    pub fn sample(&mut self, lightness: u8) -> bool {
        let next = lightness >= if self.on { BRIGHT_UNTIL } else { BRIGHT_FROM };
        let changed = next != self.on;
        self.on = next;
        changed
    }
}

/// The same crosshair in gray. Opacity and outline stay as they are.
pub fn grayed(style: &Style) -> Style {
    let mut out = style.clone();
    out.color_rgba = [GRAY[0], GRAY[1], GRAY[2], style.color_rgba[3]];
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored(r: u8, g: u8, b: u8) -> Style {
        Style { color_rgba: [r, g, b, 200], ..Style::default() }
    }

    #[test]
    fn only_light_colors_can_get_lost() {
        for (r, g, b) in [(255, 255, 255), (255, 255, 0), (0, 255, 255), (0, 255, 0), (0, 255, 170)] {
            assert!(can_get_lost(&colored(r, g, b)), "{r},{g},{b}");
        }
        for (r, g, b) in [(255, 0, 0), (0, 0, 255), (255, 0, 255), (0, 0, 0), (112, 112, 112)] {
            assert!(!can_get_lost(&colored(r, g, b)), "{r},{g},{b}");
        }
        let rainbow = Style { animation: Animation::Rainbow, ..colored(255, 0, 0) };
        assert!(can_get_lost(&rainbow) && can_get_lost(&rainbow.frame_at(2000)));
    }

    #[test]
    fn brightness_has_room_between_on_and_off() {
        let mut ground = BrightGround::default();
        assert!(!ground.sample(199) && !ground.on);
        assert!(ground.sample(200) && ground.on);
        assert!(!ground.sample(180) && ground.on, "stays gray in between");
        assert!(ground.sample(169) && !ground.on);
        assert!(!ground.sample(180) && !ground.on, "and stays colored in between");
    }

    #[test]
    fn the_middle_sample_decides() {
        assert_eq!(median(&mut [255, 255, 0, 255, 10]), Some(255));
        assert_eq!(median(&mut [0, 0, 255, 0, 255]), Some(0));
        assert_eq!(median(&mut []), None);
    }

    #[test]
    fn gray_keeps_opacity_and_outline() {
        let style = Style { outline_enabled: true, ..colored(255, 255, 255) };
        let gray = grayed(&style);
        assert_eq!(gray.color_rgba, [112, 112, 112, 200]);
        assert_eq!((gray.outline_enabled, gray.outline_rgba), (true, style.outline_rgba));
    }
}

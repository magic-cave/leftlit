//! Where the popover opens: under the menu bar icon, kept inside the icon's screen.
//!
//! macOS reports the icon and every screen in pixels of that screen's own scale factor, so a 1x
//! monitor and a 2x MacBook display do not share one pixel space. Placement therefore finds the
//! icon's screen within each screen's own pixels, then works in points.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    fn to_points(self, scale: f64) -> Frame {
        Frame {
            x: self.x / scale,
            y: self.y / scale,
            width: self.width / scale,
            height: self.height / scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// In the screen's own pixels.
    pub frame: Frame,
    pub scale: f64,
}

impl Screen {
    pub fn frame_in_points(&self) -> Frame {
        self.frame.to_points(self.scale)
    }
}

/// Finds the screen whose own pixel space holds `icon_pixels`, the icon's top-left corner.
pub fn find_icon_screen(icon_pixels: (f64, f64), screens: &[Screen]) -> Option<Screen> {
    screens
        .iter()
        .find(|screen| screen.frame.contains(icon_pixels.0, icon_pixels.1))
        .copied()
}

/// Top-left corner, in points, of a popover `width` points wide centred under `icon` and kept
/// `margin` points inside `screen`.
pub fn popover_origin(icon: Frame, width: f64, screen: Option<Frame>, margin: f64) -> (f64, f64) {
    let centered_x = icon.x + icon.width / 2.0 - width / 2.0;
    let y = icon.y + icon.height;
    let x = match screen {
        Some(screen) => {
            let left = screen.x + margin;
            let right = screen.x + screen.width - width - margin;
            centered_x.clamp(left, right.max(left))
        }
        None => centered_x,
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: f64 = 8.0;
    const WIDTH: f64 = 380.0;

    fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    // A 1x external monitor as the main screen, a 2x MacBook display to its right.
    fn monitor_and_macbook() -> [Screen; 2] {
        [
            Screen {
                frame: frame(0.0, 0.0, 2560.0, 1440.0),
                scale: 1.0,
            },
            Screen {
                frame: frame(5120.0, 0.0, 3024.0, 1964.0),
                scale: 2.0,
            },
        ]
    }

    mod find_icon_screen {
        use super::*;

        #[test]
        fn picks_the_1x_monitor_for_an_icon_on_it() {
            let screens = monitor_and_macbook();

            let screen = find_icon_screen((2300.0, 0.0), &screens);

            assert_eq!(screen, Some(screens[0]));
        }

        #[test]
        fn picks_the_2x_macbook_for_an_icon_on_it() {
            let screens = monitor_and_macbook();

            let screen = find_icon_screen((7800.0, 0.0), &screens);

            assert_eq!(screen, Some(screens[1]));
        }

        #[test]
        fn finds_nothing_for_a_point_off_every_screen() {
            assert_eq!(
                find_icon_screen((4000.0, 0.0), &monitor_and_macbook()),
                None
            );
        }
    }

    mod popover_origin {
        use super::*;

        #[test]
        fn centres_under_the_icon_just_below_the_menu_bar() {
            let icon = frame(1000.0, 0.0, 30.0, 24.0);

            let origin = popover_origin(icon, WIDTH, Some(frame(0.0, 0.0, 2560.0, 1440.0)), MARGIN);

            assert_eq!(origin, (825.0, 24.0));
        }

        #[test]
        fn keeps_inside_the_right_edge_of_a_screen_right_of_the_main_one() {
            let macbook = monitor_and_macbook()[1].frame_in_points();
            let icon = frame(4040.0, 0.0, 30.0, 24.0);

            let origin = popover_origin(icon, WIDTH, Some(macbook), MARGIN);

            assert_eq!(origin, (2560.0 + 1512.0 - WIDTH - MARGIN, 24.0));
        }

        #[test]
        fn keeps_inside_the_left_edge_of_a_screen_left_of_the_main_one() {
            let left_screen = frame(-1512.0, 0.0, 1512.0, 982.0);
            let icon = frame(-1500.0, 0.0, 30.0, 24.0);

            let origin = popover_origin(icon, WIDTH, Some(left_screen), MARGIN);

            assert_eq!(origin, (-1512.0 + MARGIN, 24.0));
        }
    }
}

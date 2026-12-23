//! Where the window opens: the saved place, corrected for the screens that
//! are connected now.
//!
//! Positions are in the system's own coordinates. On Windows those are
//! physical pixels, the only ones in which screens with different scaling
//! never overlap. On macOS and Linux they are logical, and `scale` is 1.
//! Sizes are always logical, so a window looks the same size on every screen.

use crate::settings::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WindowGeometry};

/// Room for the title bar, which the saved size does not include. Logical.
const TITLE_BAR: f64 = 32.0;
/// How much of the title bar has to be on a screen to drag the window by. Logical.
const HANDLE: f64 = 96.0;
/// A window that touches the top edge may report a few pixels above it.
const SLACK: f64 = 8.0;

/// The part of a screen that windows can use: no taskbar, menu bar or dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// Coordinate units in one logical pixel.
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// `None` leaves the position to the system.
    pub at: Option<(f64, f64)>,
    pub width: f64,
    pub height: f64,
}

/// The size of the first launch, cut to the main screen: it is taller than a
/// 1080 pixel laptop at 150% has room for.
pub fn first(areas: &[Area]) -> Place {
    let size = WindowGeometry {
        x: 0,
        y: 0,
        width: 460,
        height: 760,
        maximized: false,
    };
    Place {
        at: None,
        ..place(size, areas.get(..1).unwrap_or_default())
    }
}

/// The saved place, kept to the pixel while the window can still be reached.
/// A window half off the edge was put there by the user, and a window snapped
/// to the left edge on Windows starts a few pixels outside the screen, where
/// its invisible border is. The first area is the main screen.
pub fn place(saved: WindowGeometry, areas: &[Area]) -> Place {
    let (x, y) = (f64::from(saved.x), f64::from(saved.y));
    let (width, height) = (f64::from(saved.width), f64::from(saved.height));
    let shared = |a: &Area| {
        let across = (x + width * a.scale).min(a.left + a.width) - x.max(a.left);
        let down = (y + (height + TITLE_BAR) * a.scale).min(a.top + a.height) - y.max(a.top);
        across.max(0.0) * down.max(0.0)
    };
    let home = areas
        .iter()
        .max_by(|a, b| shared(a).total_cmp(&shared(b)))
        .filter(|a| shared(a) > 0.0);
    let Some(limit) = home.or(areas.first()) else {
        return Place { at: None, width, height };
    };
    // A little over is a snapped window whose title bar or border is not
    // exactly the size assumed here.
    let within = |size: f64, room: f64| if size <= room + SLACK { size } else { room };
    let fit_width = within(width, limit.width / limit.scale).max(f64::from(MIN_WINDOW_WIDTH));
    let fit_height = within(height, limit.height / limit.scale - TITLE_BAR).max(f64::from(MIN_WINDOW_HEIGHT));
    let at = home.map(|home| {
        let reachable = areas.iter().any(|a| {
            let across = (x + width * a.scale).min(a.left + a.width) - x.max(a.left);
            across >= HANDLE * a.scale && y >= a.top - SLACK * a.scale && y <= a.top + a.height - TITLE_BAR * a.scale
        });
        if reachable && fit_width >= width && fit_height >= height {
            return (x, y);
        }
        let right = home.left + home.width - fit_width * home.scale;
        let bottom = home.top + home.height - (fit_height + TITLE_BAR) * home.scale;
        (x.min(right).max(home.left), y.min(bottom).max(home.top))
    });
    Place {
        at,
        width: fit_width,
        height: fit_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(left: f64, top: f64, width: f64, height: f64, scale: f64) -> Area {
        Area {
            left,
            top,
            width,
            height,
            scale,
        }
    }

    /// 1920 by 1080 at 150%, with the taskbar at the bottom.
    const LAPTOP: Area = area(0.0, 0.0, 1920.0, 1008.0, 1.5);
    /// 2560 by 1440 at 100%, to the left of the laptop.
    const DESK: Area = area(-2560.0, -200.0, 2560.0, 1392.0, 1.0);
    /// A 1440 by 900 MacBook under its menu bar, in points.
    const MACBOOK: Area = area(0.0, 25.0, 1440.0, 875.0, 1.0);

    fn saved(x: i32, y: i32, width: u32, height: u32) -> WindowGeometry {
        WindowGeometry {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    fn unchanged(g: WindowGeometry, areas: &[Area]) {
        let want = Place {
            at: Some((f64::from(g.x), f64::from(g.y))),
            width: f64::from(g.width),
            height: f64::from(g.height),
        };
        assert_eq!(place(g, areas), want, "{g:?}");
    }

    #[test]
    fn a_window_that_still_fits_opens_exactly_where_it_was() {
        unchanged(saved(300, 200, 460, 560), &[LAPTOP]);
        unchanged(saved(490, 70, 460, 760), &[MACBOOK]);
        // Halfway between two screens, and hanging off the right edge.
        unchanged(saved(-200, 100, 460, 560), &[LAPTOP, DESK]);
        unchanged(saved(1700, 100, 460, 500), &[LAPTOP]);
    }

    #[test]
    fn a_snapped_window_keeps_its_half_third_or_quarter() {
        // Windows reports the invisible border, 11 pixels at 150%.
        // The title bar there is a pixel less than assumed here.
        unchanged(saved(-11, 0, 641, 641), &[LAPTOP]);
        unchanged(saved(-11, 504, 640, 304), &[LAPTOP]);
        unchanged(saved(949, 504, 640, 304), &[LAPTOP]);
        unchanged(saved(-2567, -200, 1280, 1360), &[LAPTOP, DESK]);
        // macOS tiles to the half and the quarter.
        unchanged(saved(0, 25, 720, 843), &[MACBOOK]);
        unchanged(saved(720, 462, 720, 406), &[MACBOOK]);
    }

    #[test]
    fn a_window_from_a_screen_that_is_gone_is_placed_by_the_system() {
        let p = place(saved(-2400, 100, 1280, 1360), &[LAPTOP]);
        assert_eq!(p.at, None);
        // The size was for the bigger screen.
        assert_eq!((p.width, p.height), (1280.0, 640.0));
        // Some systems report a minimized window here.
        assert_eq!(place(saved(-32000, -32000, 460, 560), &[LAPTOP, DESK]).at, None);
    }

    #[test]
    fn a_window_too_big_for_its_screen_is_cut_to_it_and_moved_inside() {
        let p = place(saved(100, 100, 2000, 1300), &[LAPTOP]);
        assert_eq!(
            p,
            Place {
                at: Some((0.0, 0.0)),
                width: 1280.0,
                height: 640.0
            }
        );
    }

    #[test]
    fn a_title_bar_out_of_reach_is_brought_back() {
        // Above the screen, below the taskbar, and a sliver at the side.
        assert_eq!(place(saved(300, -90, 460, 560), &[LAPTOP]).at, Some((300.0, 0.0)));
        assert_eq!(place(saved(300, 990, 460, 560), &[LAPTOP]).at, Some((300.0, 120.0)));
        assert_eq!(place(saved(1890, 90, 460, 560), &[LAPTOP]).at, Some((1230.0, 90.0)));
    }

    #[test]
    fn the_first_window_is_no_taller_than_the_screen() {
        assert_eq!(
            first(&[LAPTOP]),
            Place {
                at: None,
                width: 460.0,
                height: 640.0
            }
        );
        assert_eq!(
            first(&[MACBOOK, LAPTOP]),
            Place {
                at: None,
                width: 460.0,
                height: 760.0
            }
        );
        assert_eq!(first(&[]).height, 760.0);
    }

    #[test]
    fn no_screens_leaves_everything_to_the_system() {
        assert_eq!(
            place(saved(5, 5, 460, 560), &[]),
            Place {
                at: None,
                width: 460.0,
                height: 560.0
            }
        );
    }

    #[test]
    fn the_result_is_never_smaller_than_the_smallest_window() {
        let p = place(saved(0, 0, 460, 560), &[area(0.0, 0.0, 320.0, 200.0, 1.0)]);
        assert_eq!((p.width, p.height), (f64::from(MIN_WINDOW_WIDTH), f64::from(MIN_WINDOW_HEIGHT)));
    }
}

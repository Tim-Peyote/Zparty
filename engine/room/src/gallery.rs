//! Geometry in logical pixels, shared by GPUI and the browser. The caller
//! supplies the space left after the channel list, chat, controls and feeds.
pub const GAP: f64 = 8.;
pub const WIDE: f64 = 16. / 9.;
#[derive(Clone, Copy, Debug, Default)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}
impl Size {
    pub fn new(w: f64, h: f64) -> Self {
        Self {
            w: w.max(1.),
            h: h.max(1.),
        }
    }
    fn area(self) -> f64 {
        self.w * self.h
    }
    fn contain(self, ratio: f64) -> Self {
        let w = self.w.min(self.h * ratio);
        Self { w, h: w / ratio }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub columns: usize,
    pub tile: Size,
}
/// Prefer the largest usable video area. Allow a little flexibility for
/// avatars. With a presentation, preserve a common 16:9 canvas for all feeds.
/// When tiles get too small to identify, add scrollable rows instead.
pub fn grid(bounds: Size, count: usize, presentation: bool) -> Grid {
    let count = count.max(1);
    let minimum = if bounds.w < 500. { 112. } else { 148. };
    let max_columns = (((bounds.w + GAP) / (minimum + GAP)).floor() as usize).clamp(1, count);
    let mut best = Grid {
        columns: 1,
        tile: bounds,
    };
    let mut score = 0.;
    let mut fallback = true;
    for columns in 1..=max_columns {
        let rows = count.div_ceil(columns);
        let cell = Size::new(
            (bounds.w + GAP) / columns as f64 - GAP,
            (bounds.h + GAP) / rows as f64 - GAP,
        );
        let aspect = if presentation {
            WIDE
        } else {
            (cell.w / cell.h).clamp(1.5, 1.95)
        };
        let tile = cell.contain(aspect);
        if tile.w < minimum && count > 1 {
            continue;
        }
        let useful = tile.contain(WIDE).area();
        let rank = useful * 0.8 + tile.area() * 0.2;
        if rank > score {
            best = Grid { columns, tile };
            score = rank;
            fallback = false;
        }
    }
    if fallback {
        let w = (bounds.w + GAP) / max_columns as f64 - GAP;
        return Grid {
            columns: max_columns,
            tile: Size::new(w, w / WIDE),
        };
    }
    best
}
#[derive(Clone, Copy, Debug)]
pub struct Focus {
    pub side: bool,
    pub main: Size,
    pub thumb: Size,
}
/// A vertical filmstrip is worthwhile only when it leaves substantially
/// more room for the pinned source. Keep a single strip, scrolling as needed.
pub fn focus(bounds: Size, count: usize, media_aspect: f64) -> Focus {
    let ratio = if media_aspect.is_finite() && media_aspect > 0. {
        media_aspect
    } else {
        WIDE
    };
    let n = count.saturating_sub(1);
    if n == 0 {
        return Focus {
            side: false,
            main: if media_aspect > 0. {
                bounds.contain(ratio)
            } else {
                grid(bounds, 1, false).tile
            },
            thumb: Size::default(),
        };
    }
    // Expose an integral number of thumbnails where space permits. A
    // single scrollable strip is preferable to a wall of unreadable names.
    let visible_bottom = (bounds.w / 112.).floor().max(1.).min(n as f64);
    let visible_side = ((bounds.h + GAP) / 63.).floor().max(1.).min(n as f64);
    let bottom_h = (bounds.h * 0.21)
        .clamp(64., 112.)
        .min(bounds.h * 0.36)
        .min(((bounds.w / visible_bottom - GAP) / WIDE).max(1.));
    let side_w = (bounds.w * 0.185)
        .clamp(132., 232.)
        .min(bounds.w * 0.32)
        .min(((bounds.h / visible_side - GAP) * WIDE).max(1.));
    let bottom = Size::new(bounds.w, bounds.h - bottom_h - GAP).contain(ratio);
    let right = Size::new(bounds.w - side_w - GAP, bounds.h).contain(ratio);
    if bounds.w >= 520. && right.area() > bottom.area() * 1.08 {
        Focus {
            side: true,
            main: right,
            thumb: Size::new(side_w, side_w / WIDE),
        }
    } else {
        Focus {
            side: false,
            main: bottom,
            thumb: Size::new(bottom_h * WIDE, bottom_h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proportional_tiles_at_chat_and_phone_sizes() {
        for (w, h) in [
            (292., 527.),
            (360., 174.),
            (488., 600.),
            (650., 540.),
            (932., 606.),
            (1366., 390.),
            (2420., 1240.),
        ] {
            for n in 1..=48 {
                let b = Size::new(w, h);
                for screen in [true, false] {
                    let g = grid(b, n, screen);
                    let ratio = g.tile.w / g.tile.h;
                    assert!((1.499..=1.951).contains(&ratio));
                    assert!(!screen || (ratio - WIDE).abs() < 0.001);
                    assert!(g.columns as f64 * (g.tile.w + GAP) - GAP <= w + 0.01);
                    assert!((1..=n).contains(&g.columns));
                }
                for ratio in [16. / 9., 21. / 9., 4. / 3., 9. / 16.] {
                    let f = focus(b, n, ratio);
                    let gap = if n > 1 { GAP } else { 0. };
                    assert!(f.main.w + if f.side { f.thumb.w + gap } else { 0. } <= w + 0.01);
                    assert!(f.main.h + if f.side { 0. } else { f.thumb.h + gap } <= h + 0.01);
                    assert!((f.main.w / f.main.h - ratio).abs() < 0.001);
                }
            }
        }
    }
    #[test]
    fn adapts_to_available_area() {
        assert_eq!(grid(Size::new(650., 543.), 2, false).columns, 1);
        assert_eq!(grid(Size::new(1400., 450.), 2, true).columns, 2);
        assert_eq!(grid(Size::new(932., 606.), 9, true).columns, 3);
        assert!(focus(Size::new(1480., 530.), 8, WIDE).side);
        assert!(!focus(Size::new(540., 690.), 8, WIDE).side);
    }
}

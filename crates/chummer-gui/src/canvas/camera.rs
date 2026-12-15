//! The view onto the plane: where it looks and how close.

use eframe::egui::{Pos2, Rect, Vec2};

/// The closest and farthest zoom (screen points per world unit).
pub const MIN_ZOOM: f64 = 1.0e-4;
pub const MAX_ZOOM: f64 = 400.0;

/// A point on the plane (world units: metres on maps, free units on boards).
pub type World = [f64; 2];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// The world point at the middle of the view.
    pub center: World,
    /// Screen points per world unit.
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { center: [0.0, 0.0], zoom: 1.0 }
    }
}

impl Camera {
    pub fn to_screen(self, view: Rect, p: World) -> Pos2 {
        let c = view.center();
        Pos2::new(c.x + ((p[0] - self.center[0]) * self.zoom) as f32, c.y + ((p[1] - self.center[1]) * self.zoom) as f32)
    }

    pub fn to_world(self, view: Rect, p: Pos2) -> World {
        let c = view.center();
        [self.center[0] + (p.x - c.x) as f64 / self.zoom, self.center[1] + (p.y - c.y) as f64 / self.zoom]
    }

    /// A world rectangle (min x, min y, max x, max y) on screen.
    pub fn rect_to_screen(&self, view: Rect, b: [f64; 4]) -> Rect {
        Rect::from_min_max(self.to_screen(view, [b[0], b[1]]), self.to_screen(view, [b[2], b[3]]))
    }

    /// The world rectangle the view shows.
    pub fn visible(&self, view: Rect) -> [f64; 4] {
        let a = self.to_world(view, view.min);
        let b = self.to_world(view, view.max);
        [a[0], a[1], b[0], b[1]]
    }

    pub fn len(&self, world: f64) -> f32 {
        (world * self.zoom) as f32
    }

    /// Move by a screen distance (a drag).
    pub fn pan(&mut self, by: Vec2) {
        self.center[0] -= by.x as f64 / self.zoom;
        self.center[1] -= by.y as f64 / self.zoom;
    }

    /// Zoom by `factor`, keeping the world point under `at` where it is.
    pub fn zoom_at(&mut self, view: Rect, at: Pos2, factor: f64) {
        let before = self.to_world(view, at);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.to_world(view, at);
        self.center[0] += before[0] - after[0];
        self.center[1] += before[1] - after[1];
    }

    /// Show `bounds` whole, with a margin, no closer than `max_zoom`.
    pub fn fit(&mut self, view: Rect, bounds: [f64; 4], max_zoom: f64) {
        let w = (bounds[2] - bounds[0]).max(1.0e-6);
        let h = (bounds[3] - bounds[1]).max(1.0e-6);
        let margin = 0.9;
        let z = ((view.width() as f64 / w).min(view.height() as f64 / h) * margin).clamp(MIN_ZOOM, max_zoom);
        self.zoom = z;
        self.center = [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let view = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0));
        let mut c = Camera { center: [10.0, -4.0], zoom: 2.0 };
        let at = Pos2::new(300.0, 120.0);
        let w = c.to_world(view, at);
        c.zoom_at(view, at, 3.0);
        let back = c.to_screen(view, w);
        assert!((back - at).length() < 1.0e-3, "{back:?}");
        assert_eq!(c.to_world(view, c.to_screen(view, [5.0, 7.0])).map(|v| (v * 1000.0).round()), [5000.0, 7000.0]);
    }
}

#![forbid(unsafe_code)]
//! The same closed, winding rounded-rectangle path for every render backend.
use crate::candidate::layout::Rect;
pub use crate::ffi::layout_bridge::generated::{Corners, PathPoint, PathSegment, RoundedPath};

const CORNER_CONTROL: f32 = 0.382;

fn point(x: f32, y: f32) -> PathPoint {
    PathPoint { x, y }
}

fn line(x: f32, y: f32) -> PathSegment {
    PathSegment {
        end: point(x, y),
        ..Default::default()
    }
}
fn cubic(a: PathPoint, b: PathPoint, end: PathPoint) -> PathSegment {
    PathSegment {
        control_a: a,
        control_b: b,
        end,
        cubic: true,
    }
}

pub fn rounded_path(rect: Rect, radius: f32, corners: Corners) -> RoundedPath {
    let (l, t, r, b) = (
        rect.left as f32,
        rect.top as f32,
        rect.right as f32,
        rect.bottom as f32,
    );
    let mut path = RoundedPath {
        start: point(l, t),
        segments: Vec::with_capacity(8),
    };
    if radius <= 0.0 {
        path.segments
            .extend([line(r, t), line(r, b), line(l, b), line(l, t)]);
        return path;
    }
    // Cap the radius after the zero-radius branch, as the original did.
    let radius = radius
        .min((rect.right - rect.left) as f32 / 2.0)
        .min((rect.bottom - rect.top) as f32 / 2.0);
    let control = CORNER_CONTROL * radius;
    if corners.top_left {
        path.start = point(l + radius, t);
    }
    path.segments.extend([
        line(r - radius, t),
        if corners.top_right {
            cubic(
                point(r - control, t),
                point(r, t + control),
                point(r, t + radius),
            )
        } else {
            line(r, t)
        },
        line(r, b - radius),
        if corners.bottom_right {
            cubic(
                point(r, b - control),
                point(r - control, b),
                point(r - radius, b),
            )
        } else {
            line(r, b)
        },
        line(l + radius, b),
        if corners.bottom_left {
            cubic(
                point(l + control, b),
                point(l, b - control),
                point(l, b - radius),
            )
        } else {
            line(l, b)
        },
        line(l, t + radius),
        if corners.top_left {
            cubic(
                point(l, t + control),
                point(l + control, t),
                point(l + radius, t),
            )
        } else {
            line(l, t)
        },
    ]);
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    const RECT: Rect = Rect {
        left: 0,
        top: 0,
        right: 20,
        bottom: 10,
    };
    #[test]
    fn zero_radius_is_closed_rect() {
        let p = rounded_path(RECT, 0.0, Corners::default());
        assert_eq!(p.start, point(0.0, 0.0));
        assert_eq!(
            p.segments,
            [
                line(20.0, 0.0),
                line(20.0, 10.0),
                line(0.0, 10.0),
                line(0.0, 0.0)
            ]
        );
    }
    #[test]
    fn negative_radius_is_rect_and_fractional_radius_is_preserved() {
        let corners = Corners {
            top_left: true,
            top_right: true,
            bottom_left: true,
            bottom_right: true,
            hemispherical: true,
        };
        assert_eq!(
            rounded_path(RECT, -0.5, corners),
            rounded_path(RECT, 0.0, corners)
        );
        let path = rounded_path(RECT, 2.5, corners);
        assert_eq!(path.start, point(2.5, 0.0));
        assert_eq!(path.segments[1].end, point(20.0, 2.5));
        assert!(path.segments[1].cubic);
    }

    #[test]
    fn radius_clamped_and_selective_corners() {
        let p = rounded_path(
            RECT,
            100.0,
            Corners {
                top_left: true,
                bottom_right: true,
                ..Default::default()
            },
        );
        assert_eq!(p.start, point(5.0, 0.0));
        assert_eq!(p.segments.len(), 8);
        assert!(!p.segments[1].cubic);
        assert!(p.segments[3].cubic);
        assert_eq!(p.segments[3].end, point(15.0, 10.0));
        assert!(!p.segments[5].cubic);
        assert!(p.segments[7].cubic);
        assert_eq!(p.segments[7].end, p.start);
    }
}

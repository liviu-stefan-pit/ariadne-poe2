//! Orbit math. PoE convention: angles are measured clockwise from "up" in a
//! y-down world, so a point on an orbit is `(gx + r*sin(a), gy - r*cos(a))`.

use std::f32::consts::{PI, TAU};

use crate::raw::Constants;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}

impl Pos {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn dist(self, o: Pos) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
}

/// Angle (radians) of slot `index` on `orbit`.
pub fn orbit_angle(constants: &Constants, orbit: u32, index: u32) -> f32 {
    let o = orbit as usize;
    if let Some(table) = constants.orbit_angles.get(o).filter(|t| !t.is_empty()) {
        return table[index as usize % table.len()];
    }
    let slots = constants
        .skills_per_orbit
        .get(o)
        .copied()
        .unwrap_or(1)
        .max(1);
    TAU * (index % slots) as f32 / slots as f32
}

/// Radius of `orbit`, 0 if unknown.
pub fn orbit_radius(constants: &Constants, orbit: u32) -> f32 {
    constants
        .orbit_radii
        .get(orbit as usize)
        .copied()
        .unwrap_or(0.0)
}

/// Point on a circle around `center` at PoE angle `angle`.
pub fn point_on_circle(center: Pos, radius: f32, angle: f32) -> Pos {
    Pos::new(
        center.x + radius * angle.sin(),
        center.y - radius * angle.cos(),
    )
}

/// Inverse of [`point_on_circle`]: PoE angle of `p` seen from `center`.
pub fn angle_of(center: Pos, p: Pos) -> f32 {
    (p.x - center.x).atan2(-(p.y - center.y))
}

/// World position of a node from its group position, orbit and slot.
pub fn node_position(constants: &Constants, group: Pos, orbit: u32, index: u32) -> Pos {
    point_on_circle(
        group,
        orbit_radius(constants, orbit),
        orbit_angle(constants, orbit, index),
    )
}

/// Signed shortest angular difference `to - from`, in `(-PI, PI]`.
pub fn shortest_sweep(from: f32, to: f32) -> f32 {
    let mut d = (to - from).rem_euclid(TAU);
    if d > PI {
        d -= TAU;
    }
    d
}

/// Geometry of one drawn connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeShape {
    Line,
    /// Arc around `center` starting at PoE angle `start` and sweeping `sweep`
    /// radians (positive = clockwise on screen).
    Arc {
        center: Pos,
        radius: f32,
        start: f32,
        sweep: f32,
    },
}

impl EdgeShape {
    /// Arc between two points on the same circle, taking the short way round.
    pub fn arc_on_circle(center: Pos, radius: f32, a: Pos, b: Pos) -> Self {
        let start = angle_of(center, a);
        let sweep = shortest_sweep(start, angle_of(center, b));
        EdgeShape::Arc {
            center,
            radius,
            start,
            sweep,
        }
    }

    /// Arc of a given radius through `a` and `b`; `side` (+1/-1) picks which
    /// side of the chord the center lies on. Falls back to a line if the radius
    /// is too small to span the chord.
    pub fn arc_through(a: Pos, b: Pos, radius: f32, side: f32) -> Self {
        let len = a.dist(b);
        let half = len / 2.0;
        if len <= f32::EPSILON || radius <= half {
            return EdgeShape::Line;
        }
        let (ux, uy) = ((b.x - a.x) / len, (b.y - a.y) / len);
        let (nx, ny) = (-uy, ux);
        let h = (radius * radius - half * half).sqrt() * side.signum();
        let center = Pos::new((a.x + b.x) / 2.0 + nx * h, (a.y + b.y) / 2.0 + ny * h);
        Self::arc_on_circle(center, radius, a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn angle_zero_is_up_and_ninety_is_right() {
        let c = Pos::new(100.0, 200.0);
        let up = point_on_circle(c, 10.0, 0.0);
        assert!(close(up.x, 100.0) && close(up.y, 190.0));
        let right = point_on_circle(c, 10.0, PI / 2.0);
        assert!(close(right.x, 110.0) && close(right.y, 200.0));
        let down = point_on_circle(c, 10.0, PI);
        assert!(close(down.x, 100.0) && close(down.y, 210.0));
    }

    #[test]
    fn angle_of_inverts_point_on_circle() {
        let c = Pos::new(-5.0, 7.0);
        for i in 0..36 {
            let a = shortest_sweep(0.0, i as f32 * 0.17);
            let p = point_on_circle(c, 42.0, a);
            assert!(close(shortest_sweep(angle_of(c, p), a), 0.0), "angle {a}");
        }
    }

    #[test]
    fn uniform_and_table_orbits() {
        let mut k = Constants::poe_style();
        // orbit 1 has 6 evenly spaced slots
        assert!(close(orbit_angle(&k, 1, 1), TAU / 6.0));
        // orbit 2 (16 slots) uses the special table: slot 1 is 30 degrees
        assert!(close(orbit_angle(&k, 2, 1), 30f32.to_radians()));
        assert!(close(orbit_angle(&k, 2, 2), 45f32.to_radians()));
        // dropping the table falls back to even spacing
        k.orbit_angles.clear();
        assert!(close(orbit_angle(&k, 2, 2), TAU * 2.0 / 16.0));
    }

    #[test]
    fn node_position_uses_radius() {
        let k = Constants::poe_style();
        let p = node_position(&k, Pos::new(1000.0, 1000.0), 3, 4); // 90 degrees
        assert!(close(p.x, 1000.0 + 335.0) && close(p.y, 1000.0));
        let center = node_position(&k, Pos::new(5.0, 6.0), 0, 0);
        assert!(close(center.x, 5.0) && close(center.y, 6.0));
    }

    #[test]
    fn sweep_takes_short_way() {
        assert!(close(shortest_sweep(0.1, TAU - 0.1), -0.2));
        assert!(close(shortest_sweep(TAU - 0.1, 0.1), 0.2));
        assert!(close(shortest_sweep(0.0, PI / 2.0), PI / 2.0));
    }

    #[test]
    fn arc_through_has_requested_radius() {
        let a = Pos::new(0.0, 0.0);
        let b = Pos::new(100.0, 0.0);
        match EdgeShape::arc_through(a, b, 80.0, 1.0) {
            EdgeShape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                assert!(close(center.dist(a), 80.0) && close(center.dist(b), 80.0));
                let end = point_on_circle(center, radius, start + sweep);
                assert!(close(end.x, b.x) && close(end.y, b.y));
            }
            EdgeShape::Line => panic!("expected arc"),
        }
        assert_eq!(EdgeShape::arc_through(a, b, 10.0, 1.0), EdgeShape::Line);
    }
}

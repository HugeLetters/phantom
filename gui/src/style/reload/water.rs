//! How the foam round an opening modal ([`super::foam`]) is drawn, in Full Moon's colors: in four layers, far and near, behind
//! the panel and in front of it, each with one shadow under all its balls; a ball that opens is cut out of its layer to a
//! ring, with the light in it. Clear bubbles are drawn one by one. All of it is worked out once for a frame, however many
//! elements show a part of it.

use rune::{Color, LineCap, Shape};

use super::foam::{Ball, Foam, Pose, Room, chance, smooth};
use super::shades;
use super::tris::{self, Tris, placed, round};

/// How opaque a shadow is under foam, under a bubble behind the panel and under one in front.
pub const SHADE: f32 = 0.68;
const SHADES: [f32; 2] = [0.62, 0.75];
/// How opaque what's in a bubble is: behind the panel, and in front of it, where the text is read through it; and what's in a
/// ball that has opened, behind and in front.
const INSIDE: [f32; 2] = [0.35, 0.2];
const OPENED: [f32; 2] = [0.32, 0.1];
/// The least there is to see.
const LEAST: f64 = 0.9;

type Outline = Vec<[f32; 2]>;

/// The foam of one opening, with every ball's shape.
pub struct Water {
    foam: Foam,
    /// Each ball, and its heart.
    balls: Vec<[Round; 2]>,
    drops: Vec<[Round; 2]>,
    trail: Vec<(Outline, Round)>,
    rings: Vec<(Outline, Round)>,
}

/// When it's drawn: the time of what's held for a moment and of what isn't, the panel's pose at each, and how far what's
/// held goes with the panel.
pub struct Moment<'a> {
    pub held: f64,
    pub now: f64,
    pub poses: [Pose; 2],
    pub carried: f64,
    /// The panel's pose at another time.
    pub pose: &'a dyn Fn(f64) -> Pose,
    /// The window, in the panel's points: from where to where.
    pub window: [f64; 4],
    pub size: [f64; 2],
}

impl Water {
    pub fn new(seed: u32, room: Room) -> Water {
        let foam = Foam::new(seed, room);
        let ball = |b: &Ball| [Round::new(b.seed, 0.06), Round::new(b.seed + 5, 0.1)];
        let bubble = |seed: u32, wild: f32| (round(8.0, i64::from(seed), wild), Round::new(seed, wild));
        let balls = foam.balls.iter().map(ball).collect();
        let drops = foam.drops.iter().map(|d| ball(&d.ball)).collect();
        let trail = foam.trail.iter().map(|b| bubble(b.seed, 0.07)).collect();
        let rings = foam.rings.iter().map(|b| bubble(b.seed, 0.06)).collect();
        Water { foam, balls, drops, trail, rings }
    }

    pub fn drawn(&self, m: &Moment, c: &shades::Foam) -> Drawn {
        let (mut drawn, foam) = (Drawn::default(), &self.foam);
        let [left, top, right, foot] = m.window;
        let seen = |x: f64, y: f64, r: f64| x + r > left && x - r < right && y + r > top && y - r < foot;
        let [held, now] = m.poses;
        let [w, h] = m.size;
        for (drop, rounds) in foam.drops.iter().zip(&self.drops) {
            let at = foam.drop_at(drop, m.now);
            if at.r >= LEAST && seen(at.x, at.y, at.r + 8.0) {
                let layer = if drop.ball.far { &mut drawn.behind_far } else { &mut drawn.behind };
                layer.add([at.x, at.y, at.r, at.open], &drop.ball, rounds, [4.0, 5.0], 0.17, c);
            }
        }
        for (ball, rounds) in foam.balls.iter().zip(&self.balls) {
            let at = foam.ball_at(ball, m.held, held, (m.pose)(ball.lets_go()));
            let (x, y, r) = (at.x, at.y + m.carried, at.r);
            // What's all behind the panel isn't seen.
            let up = at.y - held.dip;
            let hidden = m.now > 125.0 && x - r > 8.0 && x + r < w - 14.0 && up - r > 8.0 && up + r < h - 14.0;
            if r < LEAST || !seen(x, y, r + 8.0) || (hidden && !ball.front()) {
                continue;
            }
            let (layer, shade, thin) = match (ball.front(), ball.far) {
                (true, true) => (&mut drawn.front_far, [4.0, 5.0], 0.12),
                (true, false) => (&mut drawn.front, [4.0, 5.0], 0.12),
                (false, true) => (&mut drawn.behind_far, [5.0, 6.0], 0.17),
                (false, false) => (&mut drawn.behind, [5.0, 6.0], 0.17),
            };
            layer.add([x, y, r, at.open], ball, rounds, shade, thin, c);
        }
        for (b, shape) in foam.trail.iter().zip(&self.trail) {
            let at = foam.left_at(b, m.now);
            if at.r >= 1.0 && seen(at.x, at.y, at.r + 8.0) {
                drawn.bubbles.bubble([at.x, at.y, at.r].map(|v| v as f32), shape, c);
            }
        }
        for (b, shape) in foam.rings.iter().zip(&self.rings) {
            let at = foam.ring_at(b, m.now, now);
            if at.r >= 1.0 && seen(at.x, at.y, at.r + 8.0) {
                let at = [at.x, at.y, at.r].map(|v| v as f32);
                if b.front { drawn.glass.glass(at, shape, c) } else { drawn.bubbles.bubble(at, shape, c) }
            }
        }
        drawn
    }
}

/// All of a frame's foam.
#[derive(Default)]
pub struct Drawn {
    pub behind_far: Balls,
    pub behind: Balls,
    pub front_far: Balls,
    pub front: Balls,
    pub bubbles: Bubbles,
    pub glass: Bubbles,
}

/// A ball that isn't quite round, 1 in radius: how far each side is from its middle, and its corners' radii, each at most
/// half the narrower side. The less a corner has, the further it bulges. Drawn as one box, which costs a twentieth of its
/// outline in triangles.
#[derive(Clone, Copy)]
struct Round {
    sides: [f32; 4],
    corners: [f32; 4],
}

impl Round {
    fn new(seed: u32, wild: f32) -> Round {
        let chance = |i: i64| tris::chance(i64::from(seed), i);
        let sides = [0, 1, 2, 3].map(|i| 1.0 + wild * (chance(i + 10) * 2.0 - 1.0));
        let [left, top, right, foot] = sides;
        let most = (left + right).min(top + foot) / 2.0;
        Round { sides, corners: [0, 1, 2, 3].map(|i| most * (1.0 - 1.8 * wild * chance(i + 14))) }
    }
}

/// Balls, one over the other.
#[derive(Default)]
struct Discs(Vec<([f32; 4], [f32; 4], Color)>);

impl Discs {
    fn add(&mut self, at: [f64; 3], round: &Round, color: Color) {
        let [x, y, r] = at.map(|v| v as f32);
        let [left, top, right, foot] = round.sides.map(|v| v * r);
        self.0.push(([x - left, y - top, left + right, top + foot], round.corners.map(|v| v * r), color));
    }

    fn put(&self, shape: Shape) -> Shape {
        self.0.iter().fold(shape, |shape, (rect, radii, color)| shape.rounded_rect_corners(*rect, *radii, *color))
    }
}

/// One layer of balls.
#[derive(Default)]
pub struct Balls {
    shadows: Discs,
    /// Those on their way to clear, each in its own color, then the others, then the hearts of both.
    balls: [Discs; 3],
    cut: Discs,
    /// What's in those that have opened, and their glints.
    light: [Discs; 2],
}

impl Balls {
    fn add(&mut self, [x, y, r, open]: [f64; 4], ball: &Ball, &[round, heart]: &[Round; 2], shade: [f64; 2], thin: f64, c: &shades::Foam) {
        let still = 1.0 - open;
        let shadow = [x + shade[0] * still + (r * 0.17 + 0.6) * open, y + shade[1] * still + (r * 0.22 + 0.7) * open, r];
        self.shadows.add(shadow, &round, c.shadow);
        let [opening, foam, hearts] = &mut self.balls;
        let [white, bright] = if ball.far { [c.far, c.far_heart] } else { [c.near, c.near_heart] };
        if open <= 0.0 {
            foam.add([x, y, r], &round, white);
        } else {
            opening.add([x, y, r], &round, c.near.mix(c.rim, open as f32));
        }
        if open < 0.8 && ball.main && ball.r > 8.3 {
            hearts.add([x - r * 0.12, y - r * 0.2, r * 0.7 * (1.0 - open / 0.8)], &heart, bright);
        }
        if open > 0.0 && r >= 2.6 {
            let e = smooth(open);
            let inside = (r - (r * thin).max(1.1)) * (0.12 + 0.88 * e);
            let (sin, cos) = (chance(ball.seed, 0, 69) * std::f64::consts::TAU).sin_cos();
            let off = 0.3 * (1.0 - e);
            let hole = [x + r * (0.05 + off * cos), y - r * (0.06 + off * sin), inside];
            self.cut.add(hole, &round, Color::BLACK);
            let [within, glints] = &mut self.light;
            within.add(hole, &round, c.opened.alpha(OPENED[usize::from(ball.front())]));
            if open > 0.45 {
                let g = (open - 0.45) / 0.55;
                glints.add([x - r * 0.4, y - r * 0.44, (r * 0.15).max(0.8) * g], &round, c.glint);
                if r > 8.0 {
                    glints.add([x - r * 0.58, y - r * 0.12, r * 0.075 * g], &round, c.glint);
                }
            }
        }
    }

    pub fn shadows(&self, shape: Shape) -> Shape {
        self.shadows.put(shape)
    }

    pub fn balls(&self, shape: Shape) -> Shape {
        self.balls.iter().fold(shape, |shape, discs| discs.put(shape))
    }

    pub fn cut(&self, shape: Shape) -> Shape {
        self.cut.put(shape)
    }

    pub fn light(&self, shape: Shape) -> Shape {
        self.light.iter().fold(shape, |shape, discs| discs.put(shape))
    }
}

/// Clear bubbles, one over the other.
#[derive(Default)]
pub struct Bubbles(Shape);

impl Bubbles {
    fn add(&mut self, draw: impl FnOnce(Shape) -> Shape) {
        self.0 = draw(std::mem::take(&mut self.0));
    }

    fn disc(&mut self, at: [f32; 3], round: &Round, color: Color) {
        let mut disc = Discs::default();
        disc.add(at.map(f64::from), round, color);
        self.add(|shape| disc.put(shape));
    }

    /// What's between `outline` round one place and round another within it, in strokes as wide as that is there.
    fn rim(&mut self, outer: [f32; 3], inner: [f32; 3], outline: &[[f32; 2]], ink: Color) {
        let between = |i: usize| {
            let p = outline[i % outline.len()];
            let ([a, b], [c, d]) = (placed(outer, &p), placed(inner, &p));
            ([(a + c) / 2.0, (b + d) / 2.0], (a - c).hypot(b - d))
        };
        for i in 0..outline.len() {
            let ((from, one), (to, other)) = (between(i), between(i + 1));
            self.add(|shape| shape.line(from, to, (one + other) / 2.0, LineCap::Round, ink));
        }
    }

    /// One behind the panel: its shadow, what's in it, its rim and its glint.
    fn bubble(&mut self, [x, y, r]: [f32; 3], (outline, round): &(Outline, Round), c: &shades::Foam) {
        self.disc([x + r * 0.28, y + r * 0.34, r], round, c.shadow.alpha(SHADES[0]));
        if r < 4.2 {
            self.disc([x, y, r], round, c.rim);
            return;
        }
        let inside = [x + r * 0.1, y - r * 0.12, r * 0.66];
        self.disc(inside, round, c.inside.alpha(INSIDE[0]));
        self.rim([x, y, r], inside, outline, c.rim);
        self.disc([x - r * 0.3, y - r * 0.36, r * 0.17], round, c.glint);
    }

    /// One in front of it: the shadow shows only beside it, and the text through it.
    fn glass(&mut self, [x, y, r]: [f32; 3], (outline, round): &(Outline, Round), c: &shades::Foam) {
        let by = [r * 0.17 + 0.6, r * 0.22 + 0.7];
        let mut shadow = Tris::default();
        shadow.beside([x, y, r], by, outline);
        self.add(|shape| shape.triangles(shadow.points, [c.shadow.alpha(SHADES[1])]));
        if r < 3.0 {
            self.disc([x, y, r], round, c.rim);
            return;
        }
        let inside = [x + r * 0.05, y - r * 0.06, r - (r * 0.17).max(1.3)];
        self.disc(inside, round, c.inside_front.alpha(INSIDE[1]));
        self.rim([x, y, r], inside, outline, c.rim);
        self.disc([x - r * 0.4, y - r * 0.44, (r * 0.15).max(0.8)], round, c.glint);
        if r > 8.0 {
            self.disc([x - r * 0.58, y - r * 0.12, r * 0.075], round, c.glint);
        }
    }

    pub fn put(&self) -> Shape {
        self.0.clone()
    }
}

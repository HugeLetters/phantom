//! Where what floats in Full Moon's water is by a moment of the loop (`afloat.wgsl` has the rest of it). It's the same for every
//! pixel, so it's worked out here, once for a picture. In units of the scene (`shading.wgsl`).

use std::f32::consts::TAU;

use rune::Live;

use super::super::scenery::unit;
use kit::Amount;

/// How far each shape bobs where it is.
const BOB: f32 = 5.0;
/// Of each bubble: its height at the loop's start, and how many windows it climbs in the loop.
const RISING: [[f32; 2]; 11] = [
    [460.95, 4.0],
    [496.95, 4.0],
    [520.95, 4.0],
    [208.95, 4.0],
    [236.95, 4.0],
    [158.55, 4.0],
    [182.55, 4.0],
    [236.5125, 3.0],
    [721.35, 4.0],
    [805.35, 4.0],
    [831.35, 4.0],
];
/// How far each layer of bubbles sways.
const SWAY: [f32; 2] = [5.6, 4.0];
/// How high each shard hangs in a window 600 high.
const HANGS: [f32; 7] = [500.0, 556.0, 352.0, 452.0, 468.0, 573.0, 196.0];

pub const COUNT: usize = RISING.len() + SWAY.len() + HANGS.len();

/// The places of those three among the shader's values, if `before` come first.
pub fn places(before: usize) -> String {
    let [risen, sways, hangs] = [before, before + RISING.len(), before + RISING.len() + SWAY.len()];
    format!("const RISEN: u32 = {risen}u;\nconst SWAYS: u32 = {sways}u;\nconst HANGS: u32 = {hangs}u;\n")
}

/// [`at`] at every step of `turn`, for the shaders to be bound to.
pub fn live(turn: &Amount, size: [f32; 2]) -> [Live<f32>; COUNT] {
    let values = std::array::from_fn(|_| Live::new(0.0));
    let bound: [Live<f32>; COUNT] = values.clone();
    turn.follow(move |turn| {
        for (live, value) in bound.iter().zip(at(turn, size)) {
            live.set(value);
        }
    });
    values
}

/// How far down each bubble is, how far each layer sways, and how far down each shard hangs, `turn` through the loop in a window
/// of `size` points.
fn at(turn: f32, size: [f32; 2]) -> impl Iterator<Item = f32> {
    let high = size[1] / unit(size);
    let round_trip = TAU * turn;
    let bob = move |times: usize, from: f32| BOB * (round_trip * times as f32 + from).sin();
    // What leaves the window at its top comes in at its foot, out of sight.
    let span = high.max(600.0) + 240.0;
    let risen = RISING.into_iter().enumerate().map(move |(i, [start, climbs])| {
        let climbed = start - turn * span * climbs + bob(9 + 4 * i % 7, 2.1 * i as f32);
        climbed.rem_euclid(span) - 90.0
    });
    let sways = [SWAY[0] * (round_trip * 16.0).sin(), SWAY[1] * (round_trip * 30.0 + 1.0).sin()];
    // They're spread over the window's height.
    let hangs = HANGS.into_iter().enumerate().map(move |(i, down)| down * high / 600.0 + bob(8 + 3 * i % 7, 1.7 * i as f32));
    risen.chain(sways).chain(hangs)
}

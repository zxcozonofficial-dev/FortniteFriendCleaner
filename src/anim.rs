//! Tiny animation toolkit on top of egui: easing curves, eased tweens, color lerp.

use eframe::egui::{self, Color32, Id};

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Overshoots slightly, then settles — for "pop" entrances.
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Normalized progress of `now` inside the window `[start, start + dur]`.
pub fn phase(now: f32, start: f32, dur: f32) -> f32 {
    ((now - start) / dur).clamp(0.0, 1.0)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

/// Eased tween toward `target`. Retargeting mid-flight continues smoothly from the
/// current value. The first call snaps to the target (no animation on first paint).
pub fn tween(ctx: &egui::Context, id: Id, target: f32, dur: f32, ease: fn(f32) -> f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let state = ctx.data(|d| d.get_temp::<Tween>(id));
    let value_at = |tw: Tween| {
        let p = ((now - tw.start) as f32 / dur.max(1e-3)).clamp(0.0, 1.0);
        (lerp(tw.from, tw.to, ease(p)), p)
    };
    let tw = match state {
        None => Tween {
            from: target,
            to: target,
            start: now,
        },
        Some(tw) if (tw.to - target).abs() > f32::EPSILON => {
            let (cur, _) = value_at(tw);
            Tween {
                from: cur,
                to: target,
                start: now,
            }
        }
        Some(tw) => tw,
    };
    ctx.data_mut(|d| d.insert_temp(id, tw));
    let (v, p) = value_at(tw);
    if p < 1.0 {
        ctx.request_repaint();
    }
    v
}

/// Like `tween` but starts from `initial` the first time it is seen (entrance animations).
pub fn tween_from(
    ctx: &egui::Context,
    id: Id,
    initial: f32,
    target: f32,
    dur: f32,
    ease: fn(f32) -> f32,
) -> f32 {
    if ctx.data(|d| d.get_temp::<Tween>(id)).is_none() {
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                Tween {
                    from: initial,
                    to: target,
                    start: now,
                },
            )
        });
    }
    tween(ctx, id, target, dur, ease)
}

/// Seconds since `key` last changed for this `id` (for "state changed → fade in" effects).
pub fn since_change<K: std::hash::Hash>(ctx: &egui::Context, id: Id, key: K) -> f32 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    let k = h.finish();
    let now = ctx.input(|i| i.time);
    let prev = ctx.data(|d| d.get_temp::<(u64, f64)>(id));
    let start = match prev {
        Some((pk, t)) if pk == k => t,
        _ => {
            ctx.data_mut(|d| d.insert_temp(id, (k, now)));
            now
        }
    };
    (now - start) as f32
}

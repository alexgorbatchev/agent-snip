use blazediff_interpret::{BoundingBox, ChangeRegion};
use blazediff_shared::yiq::{color_delta, threshold_to_max_delta};
use image::{Rgba, RgbaImage};
use serde::Serialize;
use std::collections::HashMap;

const SEARCH_RADIUS: i64 = 64;
const PEAK_RADIUS: i64 = 4;
const MAX_REGIONS: usize = 12;
const SAMPLE_LIMIT: usize = 128;
// Allow small rendering differences on matched foreground, while requiring
// a shared, exact background before treating an endpoint as a vacated pixel.
const MATCH_DISTANCE: u16 = 135;
const OUTGOING: u8 = 1;
const INCOMING: u8 = 2;
const REPLACED_BY_BACKGROUND: u8 = 4;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Movement {
    pub from: BoundingBox,
    pub to: BoundingBox,
    pub dx: i64,
    pub dy: i64,
}

pub fn remove_matches(
    before: &RgbaImage,
    after: &RgbaImage,
    mask: &mut [[u8; 4]],
    regions: &[ChangeRegion],
    threshold: f32,
) -> Vec<Movement> {
    let mut regions: Vec<_> = regions.iter().collect();
    regions.sort_by_key(|region| std::cmp::Reverse(region.pixel_count));
    let width = before.width() as usize;
    let mut endpoints = vec![0; mask.len()];
    let mut moves = Vec::<Movement>::new();
    let max_delta = threshold_to_max_delta(threshold.into());

    for region in regions.into_iter().take(MAX_REGIONS) {
        let bounds = region.bbox;
        let coordinates = || {
            (bounds.y..bounds.y + bounds.height)
                .flat_map(move |y| (bounds.x..bounds.x + bounds.width).map(move |x| (x, y)))
        };
        let area = bounds.width as usize * bounds.height as usize;
        let step = (area / 2048).max(1);
        let index = |x: u32, y: u32| y as usize * width + x as usize;
        let mut colors = HashMap::<[u8; 4], usize>::new();
        for (x, y) in coordinates().step_by(step) {
            let pixel = before[(x, y)];
            if pixel[3] == 255 && pixel == after[(x, y)] {
                *colors.entry(pixel.0).or_default() += 1;
            }
        }
        let Some((background, _)) = colors
            .into_iter()
            .find(|&(_, count)| count > area.div_ceil(step) / 2)
        else {
            continue;
        };
        let background = Rgba(background);
        let foreground = |x: u32, y: u32| {
            let pixel = before[(x, y)];
            is_changed(mask[index(x, y)])
                && pixel[3] == 255
                && distance(pixel, background) > MATCH_DISTANCE
        };
        let samples: Vec<_> = coordinates()
            .step_by(step)
            .filter(|&(x, y)| foreground(x, y))
            .collect();
        let sample_count = samples.len().min(SAMPLE_LIMIT);
        let samples: Vec<_> = (0..sample_count)
            .map(|i| samples[i * samples.len() / sample_count])
            .collect();
        if samples.len() < 12 {
            continue;
        }
        let Some((dx, dy)) = best_translation(sample_count, |dx, dy| {
            samples
                .iter()
                .filter(|&&(x, y)| {
                    translate(x, y, dx, dy, before.dimensions()).is_some_and(|(tx, ty)| {
                        is_changed(mask[index(tx, ty)])
                            && distance(after[(tx, ty)], background) > MATCH_DISTANCE
                            && distance(before[(x, y)], after[(tx, ty)]) <= MATCH_DISTANCE
                    })
                })
                .count()
        }) else {
            continue;
        };

        let mut bounds_of_matches: Option<BoundingBox> = None;
        for (x, y) in coordinates() {
            let Some((tx, ty)) = translate(x, y, dx, dy, before.dimensions()) else {
                continue;
            };
            let (source, destination) = (index(x, y), index(tx, ty));
            let original = before[(x, y)];
            let landed = after[(tx, ty)];
            if !is_changed(mask[source])
                || !is_changed(mask[destination])
                || original == background
                || landed == background
                || original[3] != 255
                || landed[3] != 255
                || color_delta(
                    u32::from_le_bytes(original.0),
                    u32::from_le_bytes(landed.0),
                    source,
                )
                .abs()
                    > max_delta
                || endpoints[source] & OUTGOING != 0
                || endpoints[destination] & INCOMING != 0
            {
                continue;
            }
            endpoints[source] |= OUTGOING;
            endpoints[destination] |= INCOMING;
            if after[(x, y)] == background {
                endpoints[source] |= REPLACED_BY_BACKGROUND;
            }
            if before[(tx, ty)] == background {
                endpoints[destination] |= REPLACED_BY_BACKGROUND;
            }
            let point = BoundingBox {
                x,
                y,
                width: 1,
                height: 1,
            };
            bounds_of_matches =
                Some(bounds_of_matches.map_or(point, |bounds| union(bounds, point)));
        }
        if let Some(from) = bounds_of_matches {
            let to = BoundingBox {
                x: (i64::from(from.x) + dx) as u32,
                y: (i64::from(from.y) + dy) as u32,
                ..from
            };
            let duplicate = moves.iter_mut().find(|movement| {
                movement.dx == dx
                    && movement.dy == dy
                    && movement.from.x <= from.x + from.width
                    && from.x <= movement.from.x + movement.from.width
                    && movement.from.y <= from.y + from.height
                    && from.y <= movement.from.y + movement.from.height
            });
            if let Some(movement) = duplicate {
                movement.from = union(movement.from, from);
                movement.to = union(movement.to, to);
            } else {
                moves.push(Movement { from, to, dx, dy });
            }
        }
    }

    // A changed coordinate is explained only when both its old and new
    // contents are accounted for by movement or the exact background.
    for (signal, endpoint) in mask.iter_mut().zip(endpoints) {
        if endpoint & REPLACED_BY_BACKGROUND != 0 || endpoint == (OUTGOING | INCOMING) {
            *signal = [0; 4];
        }
    }
    moves
}

fn best_translation(
    samples: usize,
    matching_samples: impl Fn(i64, i64) -> usize,
) -> Option<(i64, i64)> {
    let mut candidates = Vec::new();
    for dy in -SEARCH_RADIUS..=SEARCH_RADIUS {
        for dx in -SEARCH_RADIUS..=SEARCH_RADIUS {
            if (dx, dy) == (0, 0) {
                continue;
            }
            let count = matching_samples(dx, dy);
            if count * 2 >= samples {
                candidates.push((count, dx, dy));
            }
        }
    }
    let &(count, dx, dy) = candidates.iter().max_by_key(|&&(count, _, _)| count)?;
    let ambiguous = candidates.iter().any(|&(other, ox, oy)| {
        let distinct_peak = (ox - dx).abs() > PEAK_RADIUS || (oy - dy).abs() > PEAK_RADIUS;
        (other == count && (ox, oy) != (dx, dy))
            || (distinct_peak && (count - other) * 10 < samples)
    });
    (!ambiguous).then_some((dx, dy))
}

fn translate(x: u32, y: u32, dx: i64, dy: i64, (width, height): (u32, u32)) -> Option<(u32, u32)> {
    let (x, y) = (i64::from(x) + dx, i64::from(y) + dy);
    (x >= 0 && y >= 0 && x < i64::from(width) && y < i64::from(height))
        .then_some((x as u32, y as u32))
}

pub fn is_changed(signal: [u8; 4]) -> bool {
    signal[0] != signal[1] || signal[1] != signal[2]
}

fn distance(a: Rgba<u8>, b: Rgba<u8>) -> u16 {
    if a[3] != b[3] {
        return u16::MAX;
    }
    (0..3)
        .map(|channel| u16::from(a[channel].abs_diff(b[channel])))
        .sum()
}

fn union(a: BoundingBox, b: BoundingBox) -> BoundingBox {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    BoundingBox {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

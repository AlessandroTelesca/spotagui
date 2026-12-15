//! The "Smart DJ" ordering: a pure function that chains a playlist's tracks so that tempo, key and
//! energy change smoothly, with an energy wave instead of a one-way drift. No UI, no I/O: the
//! window feeds it the cached [`TrackFeatures`] and plays the order it returns.
//!
//! Why greedy nearest-neighbour: the playlist has hundreds of tracks and the window wants an
//! answer at once; the chain is O(n^2) in distance evaluations (a few hundred thousand for a
//! playlist of 800), deterministic, and each step is explainable ("closest in key and tempo").
//! A global optimum (travelling salesman) would not sound better to a listener.

use serde::{Deserialize, Serialize};

/// What is known about one track's sound. Every field is optional: Spotify's per-track audio
/// analysis gives tempo, key, mode, loudness and time signature; energy, valence and danceability
/// only exist when an audio-features answer was reachable (see `TrackFeatures` docs in the
/// engine report: they usually are not).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackFeatures {
  /// Beats per minute.
  pub tempo: Option<f32>,
  /// Pitch class, 0 = C, 1 = C sharp/D flat ... 11 = B.
  pub key: Option<u8>,
  /// 1 = major, 0 = minor (Spotify's own coding).
  pub mode: Option<u8>,
  /// Overall loudness in dB (negative, about -60..0).
  pub loudness: Option<f32>,
  /// 0..1, only from an audio-features answer.
  pub energy: Option<f32>,
  /// 0..1, only from an audio-features answer.
  pub valence: Option<f32>,
  /// 0..1, only from an audio-features answer.
  pub danceability: Option<f32>,
  /// Beats per bar (3, 4, 5 ...).
  pub time_signature: Option<u8>,
}

impl TrackFeatures {
  /// True when at least one number that drives the ordering is present.
  pub fn is_usable(&self) -> bool {
    self.tempo.is_some() || self.key.is_some() || self.loudness.is_some() || self.energy.is_some()
  }
}

/// Weight of the tempo difference (half/double time counts as a near match).
pub const WEIGHT_TEMPO: f32 = 0.30;
/// Weight of the key distance on the Camelot wheel.
pub const WEIGHT_KEY: f32 = 0.30;
/// Weight of the loudness difference in dB.
pub const WEIGHT_LOUDNESS: f32 = 0.15;
/// Weight of the difference in intensity (energy, or a loudness+tempo estimate of it).
pub const WEIGHT_INTENSITY: f32 = 0.25;
/// Weight of the mood difference (valence and danceability), only when both tracks carry them.
pub const WEIGHT_MOOD: f32 = 0.10;
/// BPM difference that counts as "completely different" tempo.
pub const TEMPO_SPAN_BPM: f32 = 40.0;
/// Extra cost of matching tempo only through half or double time.
pub const TEMPO_OCTAVE_COST: f32 = 0.3;
/// Loudness difference in dB that counts as "completely different".
pub const LOUDNESS_SPAN_DB: f32 = 8.0;
/// Neutral key cost when either track has no key.
pub const KEY_UNKNOWN_COST: f32 = 0.5;
/// Intensity step below which a move is "flat" and does not extend a run.
pub const INTENSITY_EPSILON: f32 = 0.03;
/// How many steps in a row intensity may move the same way before the chain is pushed to turn.
pub const WAVE_MAX_RUN: usize = 4;
/// Distance added per step beyond [`WAVE_MAX_RUN`] that continues the same direction.
pub const WAVE_PENALTY: f32 = 0.35;

/// Camelot wheel position of a key: `(number 1..=12, is_major)`.
///
/// Why this formula: major keys walk the circle of fifths (`pc * 7 mod 12`); C major is 8B, and a
/// minor key shares the number of its relative major, which is three semitones up (A minor = 8A).
pub fn camelot(key: u8, mode: Option<u8>) -> (u8, bool) {
  let major = mode != Some(0);
  let pitch = if major { key % 12 } else { (key + 3) % 12 };
  let fifths = (u32::from(pitch) * 7) % 12;
  let number = ((fifths + 7) % 12 + 1) as u8;
  (number, major)
}

/// 0.0 (compatible) to 1.0 (clashing): same key 0, relative major/minor 0.1, one step round the
/// wheel 0.15, two steps 0.5, then rising to 1.0 at the far side; switching mode as well adds 0.3.
pub fn key_cost(a: (u8, bool), b: (u8, bool)) -> f32 {
  let diff = (i16::from(a.0) - i16::from(b.0)).rem_euclid(12);
  let steps = diff.min(12 - diff) as usize;
  let same_letter = [0.0, 0.15, 0.5, 0.7, 0.85, 0.95, 1.0][steps];
  if a.1 == b.1 {
    same_letter
  } else if steps == 0 {
    0.1
  } else {
    (same_letter + 0.3_f32).min(1.0)
  }
}

/// 0.0 to 1.0 tempo cost, accepting half and double time at [`TEMPO_OCTAVE_COST`].
pub fn tempo_cost(a: f32, b: f32) -> f32 {
  let direct = ((a - b).abs() / TEMPO_SPAN_BPM).min(1.0);
  let folded = [b * 2.0, b / 2.0]
    .iter()
    .map(|other| (a - other).abs() / TEMPO_SPAN_BPM + TEMPO_OCTAVE_COST)
    .fold(f32::MAX, f32::min);
  direct.min(folded.min(1.0))
}

/// 0..1 "how intense is this track": energy when known, else an estimate from loudness and tempo.
pub fn intensity(features: &TrackFeatures) -> Option<f32> {
  if let Some(energy) = features.energy {
    return Some(energy.clamp(0.0, 1.0));
  }
  match (features.loudness, features.tempo) {
    (Some(loudness), Some(tempo)) => Some(
      (((loudness + 60.0) / 60.0).clamp(0.0, 1.0) * 0.7
        + ((tempo - 60.0) / 120.0).clamp(0.0, 1.0) * 0.3)
        .clamp(0.0, 1.0),
    ),
    (Some(loudness), None) => Some(((loudness + 60.0) / 60.0).clamp(0.0, 1.0)),
    _ => None,
  }
}

fn mood(features: &TrackFeatures) -> Option<f32> {
  match (features.valence, features.danceability) {
    (Some(valence), Some(dance)) => Some((valence + dance) / 2.0),
    (Some(value), None) | (None, Some(value)) => Some(value),
    _ => None,
  }
}

/// The weighted distance between two tracks, 0.0 (seamless) to about 1.0 (jarring), without the
/// wave penalty. Components a track lacks are left out and the rest renormalised.
pub fn distance(a: &TrackFeatures, b: &TrackFeatures) -> f32 {
  let mut total = 0.0;
  let mut weight = 0.0;
  let mut add = |w: f32, cost: f32| {
    total += w * cost;
    weight += w;
  };
  if let (Some(x), Some(y)) = (a.tempo, b.tempo) {
    add(WEIGHT_TEMPO, tempo_cost(x, y));
  }
  match (a.key, b.key) {
    (Some(x), Some(y)) => add(WEIGHT_KEY, key_cost(camelot(x, a.mode), camelot(y, b.mode))),
    _ => add(WEIGHT_KEY, KEY_UNKNOWN_COST),
  }
  if let (Some(x), Some(y)) = (a.loudness, b.loudness) {
    add(WEIGHT_LOUDNESS, ((x - y).abs() / LOUDNESS_SPAN_DB).min(1.0));
  }
  if let (Some(x), Some(y)) = (intensity(a), intensity(b)) {
    add(WEIGHT_INTENSITY, (x - y).abs());
  }
  if let (Some(x), Some(y)) = (mood(a), mood(b)) {
    add(WEIGHT_MOOD, (x - y).abs());
  }
  if weight == 0.0 {
    return KEY_UNKNOWN_COST;
  }
  total / weight
}

/// How much chance enters the pick of each next track (see [`smart_order_varied`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Variety {
  /// The next track is drawn from this many cheapest candidates.
  pub pool: usize,
  /// A candidate `d` dearer than the cheapest has the weight `exp(-d / temperature)`.
  pub temperature: f32,
}

/// What the Smart DJ uses. Why these numbers: see `superdoc/features/shell/smart-dj.md`
/// ("Randomisation") and the `variety_*` tests, which print the measurements.
pub const VARIETY: Variety = Variety {
  pool: 5,
  temperature: 0.08,
};

/// Orders `tracks` (id, features) into a smooth listening chain, deterministically.
///
/// - The result holds every id once, in a new order; the same input gives the same output.
/// - `start` (when it is in the list) is first; otherwise the chain begins with the first track
///   that has features.
/// - Each next track is the not-yet-used one with the smallest [`distance`] to the last, plus a
///   [`WAVE_PENALTY`] per step once intensity has moved the same way for [`WAVE_MAX_RUN`] steps.
/// - Tracks without usable features are spread evenly through the result, not dumped at the end.
pub fn smart_order<Id: Clone + PartialEq>(
  tracks: &[(Id, Option<TrackFeatures>)],
  start: Option<&Id>,
) -> Vec<Id> {
  order_with(tracks, start, None)
}

/// [`smart_order`] with chance: each next track is drawn by weight from the cheapest few
/// candidates instead of always the cheapest, a start-less chain opens with a random track,
/// and the tracks without features are shuffled and their places jittered. The same `rng` state
/// gives the same order, so a test seeds it.
pub fn smart_order_varied<Id: Clone + PartialEq>(
  tracks: &[(Id, Option<TrackFeatures>)],
  start: Option<&Id>,
  rng: &mut dyn rand::Rng,
  variety: Variety,
) -> Vec<Id> {
  order_with(tracks, start, Some((rng, variety)))
}

type Chance<'a> = Option<(&'a mut dyn rand::Rng, Variety)>;

fn order_with<Id: Clone + PartialEq>(
  tracks: &[(Id, Option<TrackFeatures>)],
  start: Option<&Id>,
  mut chance: Chance,
) -> Vec<Id> {
  use rand::seq::SliceRandom;
  use rand::RngExt;
  let total = tracks.len();
  if total == 0 {
    return Vec::new();
  }
  let usable = |index: usize| tracks[index].1.as_ref().filter(|f| f.is_usable());
  let start_index = start.and_then(|id| tracks.iter().position(|(other, _)| other == id));

  let mut rich: Vec<usize> = (0..total).filter(|&i| usable(i).is_some()).collect();
  let mut plain: Vec<usize> = (0..total).filter(|&i| usable(i).is_none()).collect();

  // A start track without features opens the result by itself; the chain then begins anywhere.
  let mut head: Option<usize> = None;
  if let Some(index) = start_index {
    if let Some(at) = plain.iter().position(|&i| i == index) {
      plain.remove(at);
      head = Some(index);
    }
  }
  let mut first = start_index.filter(|i| usable(*i).is_some());
  if let Some((rng, _)) = chance.as_mut() {
    plain.shuffle(&mut **rng);
    if first.is_none() && !rich.is_empty() {
      first = Some(rich[rng.random_range(0..rich.len())]);
    }
  }

  let chain = chain_order(tracks, &mut rich, first, &mut chance);

  // Merge: the plain tracks go to evenly spaced slots of the rest of the result.
  let offset = usize::from(head.is_some());
  let rest = total - offset;
  let spare = plain.len();
  let mut slots: Vec<usize> = (0..spare).map(|k| ((k + 1) * rest) / (spare + 1)).collect();
  if let Some((rng, _)) = chance.as_mut() {
    // Each slot moves by up to a third of the gap to its neighbour, either way.
    let wobble = rest / (spare + 1) / 3;
    if wobble > 0 {
      for slot in &mut slots {
        let shift = rng.random_range(0..=2 * wobble);
        *slot = (*slot + shift).saturating_sub(wobble).min(rest - 1);
      }
      slots.sort_unstable();
    }
  }
  let mut order: Vec<usize> = Vec::with_capacity(total);
  order.extend(head);
  let mut chain = chain.into_iter();
  let mut plain = plain.into_iter();
  let mut next_plain = 0usize;
  for slot in 0..rest {
    // The k-th plain track (0-based) sits at the k-th slot (a slot already passed moves on).
    let due = next_plain < spare && slot >= slots[next_plain];
    let pick = if due {
      next_plain += 1;
      plain.next()
    } else {
      chain.next().or_else(|| plain.next())
    };
    order.extend(pick);
  }
  order.extend(chain);
  order.extend(plain);
  order.into_iter().map(|i| tracks[i].0.clone()).collect()
}

/// The index into `scored` (position, cost) of the candidate to take: the cheapest (the first on
/// a tie) without chance; with it, a weighted draw among the cheapest `pool`.
fn pick_candidate(scored: &mut [(usize, f32)], chance: &mut Chance) -> Option<usize> {
  use rand::RngExt;
  let (rng, variety) = match chance {
    Some((rng, variety)) if scored.len() > 1 => (rng, *variety),
    _ => {
      // Strictly smaller wins, so the earliest track in the input breaks ties.
      let mut best: Option<usize> = None;
      for (i, (_, cost)) in scored.iter().enumerate() {
        if best.is_none_or(|b| *cost < scored[b].1) {
          best = Some(i);
        }
      }
      return best;
    }
  };
  let pool = variety.pool.clamp(1, scored.len());
  // The cheapest `pool` to the front, ties by position so the draw does not depend on how the
  // sort happened to arrange equals.
  let by_cost = |a: &(usize, f32), b: &(usize, f32)| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0));
  scored.select_nth_unstable_by(pool - 1, by_cost);
  let head = &mut scored[..pool];
  head.sort_by(by_cost);
  let floor = head[0].1;
  let weights: Vec<f32> = head
    .iter()
    .map(|(_, cost)| (-(cost - floor) / variety.temperature.max(1e-3)).exp())
    .collect();
  let mut draw = rng.random_range(0.0..weights.iter().sum::<f32>());
  for (i, weight) in weights.iter().enumerate() {
    if draw < *weight {
      return Some(i);
    }
    draw -= weight;
  }
  Some(pool - 1)
}

fn chain_order<Id>(
  tracks: &[(Id, Option<TrackFeatures>)],
  rich: &mut Vec<usize>,
  start: Option<usize>,
  chance: &mut Chance,
) -> Vec<usize> {
  let features = |index: usize| tracks[index].1.unwrap_or_default();
  let mut chain = Vec::with_capacity(rich.len());
  let first = start
    .filter(|s| rich.contains(s))
    .or_else(|| rich.first().copied());
  let Some(first) = first else {
    return chain;
  };
  rich.retain(|&i| i != first);
  chain.push(first);

  let mut direction = 0i8;
  let mut run = 0usize;
  while !rich.is_empty() {
    let last = *chain.last().unwrap_or(&first);
    let last_features = features(last);
    let last_intensity = intensity(&last_features);
    let mut scored: Vec<(usize, f32)> = Vec::with_capacity(rich.len());
    for (position, &candidate) in rich.iter().enumerate() {
      let candidate_features = features(candidate);
      let mut cost = distance(&last_features, &candidate_features);
      if let (Some(from), Some(to)) = (last_intensity, intensity(&candidate_features)) {
        let step = to - from;
        let way = if step > INTENSITY_EPSILON {
          1
        } else if step < -INTENSITY_EPSILON {
          -1
        } else {
          0
        };
        if way != 0 && way == direction && run >= WAVE_MAX_RUN {
          cost += WAVE_PENALTY * (run + 1 - WAVE_MAX_RUN) as f32;
        }
      }
      scored.push((position, cost));
    }
    let Some(pick) = pick_candidate(&mut scored, chance) else {
      break;
    };
    let position = scored[pick].0;
    let picked = rich.remove(position);
    if let (Some(from), Some(to)) = (last_intensity, intensity(&features(picked))) {
      let step = to - from;
      let way = if step > INTENSITY_EPSILON {
        1
      } else if step < -INTENSITY_EPSILON {
        -1
      } else {
        0
      };
      if way == 0 {
        // A flat step keeps the run: it neither extends nor breaks the drift.
      } else if way == direction {
        run += 1;
      } else {
        direction = way;
        run = 1;
      }
    }
    chain.push(picked);
  }
  chain
}

#[cfg(test)]
mod tests {
  use super::*;

  fn f(tempo: f32, key: u8, mode: u8, loudness: f32) -> Option<TrackFeatures> {
    Some(TrackFeatures {
      tempo: Some(tempo),
      key: Some(key),
      mode: Some(mode),
      loudness: Some(loudness),
      ..TrackFeatures::default()
    })
  }

  #[test]
  fn camelot_positions_match_the_wheel() {
    assert_eq!(camelot(0, Some(1)), (8, true)); // C major 8B
    assert_eq!(camelot(9, Some(0)), (8, false)); // A minor 8A
    assert_eq!(camelot(7, Some(1)), (9, true)); // G major 9B
    assert_eq!(camelot(5, Some(1)), (7, true)); // F major 7B
    assert_eq!(camelot(11, Some(1)), (1, true)); // B major 1B
    assert_eq!(camelot(4, Some(0)), (9, false)); // E minor 9A
  }

  #[test]
  fn key_cost_ranks_same_relative_adjacent_and_far() {
    let c = camelot(0, Some(1));
    let a_minor = camelot(9, Some(0));
    let g = camelot(7, Some(1));
    let f_sharp = camelot(6, Some(1));
    assert_eq!(key_cost(c, c), 0.0);
    assert!(key_cost(c, a_minor) < key_cost(c, g));
    assert!(key_cost(c, g) < key_cost(c, f_sharp));
    assert_eq!(key_cost(c, f_sharp), key_cost(f_sharp, c));
  }

  #[test]
  fn half_and_double_time_count_as_close_tempos() {
    assert!(tempo_cost(70.0, 140.0) < tempo_cost(70.0, 100.0));
    assert!(tempo_cost(120.0, 120.0) < tempo_cost(120.0, 240.0));
    assert!(tempo_cost(120.0, 125.0) < tempo_cost(120.0, 240.0));
  }

  #[test]
  fn the_same_input_gives_the_same_order() {
    let tracks: Vec<(u32, Option<TrackFeatures>)> = (0..40)
      .map(|i| {
        (
          i,
          f(
            80.0 + (i * 7 % 50) as f32,
            (i % 12) as u8,
            (i % 2) as u8,
            -20.0 + (i % 9) as f32,
          ),
        )
      })
      .collect();
    assert_eq!(
      smart_order(&tracks, Some(&5)),
      smart_order(&tracks, Some(&5))
    );
  }

  #[test]
  fn every_id_appears_exactly_once() {
    let mut tracks: Vec<(u32, Option<TrackFeatures>)> = (0..25)
      .map(|i| (i, f(90.0 + i as f32, (i % 12) as u8, 1, -12.0)))
      .collect();
    tracks[3].1 = None;
    tracks[11].1 = None;
    let mut order = smart_order(&tracks, None);
    order.sort_unstable();
    assert_eq!(order, (0..25).collect::<Vec<u32>>());
  }

  #[test]
  fn the_obvious_neighbour_comes_next() {
    // Two slow tracks in related keys, two fast ones in another; starting slow keeps the slow pair together.
    let tracks = vec![
      (1, f(70.0, 0, 1, -14.0)),
      (2, f(172.0, 6, 1, -5.0)),
      (3, f(72.0, 7, 1, -13.0)),
      (4, f(170.0, 1, 1, -6.0)),
    ];
    let order = smart_order(&tracks, Some(&1));
    assert_eq!(order[0], 1);
    assert_eq!(order[1], 3);
    assert!(order[2] == 4 || order[2] == 2);
  }

  #[test]
  fn the_start_track_stays_first_even_without_features() {
    let tracks = vec![
      (1, f(100.0, 0, 1, -10.0)),
      (2, None),
      (3, f(101.0, 0, 1, -10.0)),
      (4, f(102.0, 0, 1, -10.0)),
    ];
    assert_eq!(smart_order(&tracks, Some(&2))[0], 2);
    assert_eq!(smart_order(&tracks, Some(&4))[0], 4);
  }

  #[test]
  fn tracks_without_features_are_spread_not_dumped_at_the_end() {
    let mut tracks: Vec<(u32, Option<TrackFeatures>)> = (0..9)
      .map(|i| (i, f(100.0 + i as f32, 0, 1, -10.0)))
      .collect();
    tracks.push((100, None));
    tracks.push((101, None));
    let order = smart_order(&tracks, Some(&0));
    let at = |id| order.iter().position(|x| *x == id).unwrap();
    assert!(at(100) < order.len() - 1 || at(101) < order.len() - 1);
    assert!(at(100) > 0 && at(101) > at(100));
    assert!(at(101) < order.len() - 1, "{order:?}");
  }

  #[test]
  fn nothing_in_nothing_out_and_all_plain_keeps_the_input() {
    assert!(smart_order::<u32>(&[], None).is_empty());
    let plain = vec![(7, None), (8, None), (9, None)];
    assert_eq!(smart_order(&plain, Some(&8)), vec![8, 7, 9]);
  }

  #[test]
  fn a_long_drift_in_one_direction_is_pushed_to_turn() {
    // Loudness steps of 3 dB per id; same key and tempo, so only the wave decides. Starting in
    // the middle, plain nearest-neighbour would walk all the way down (or up) in one run.
    let loud = |id: u32| -45.0 + 3.0 * id as f32;
    let tracks: Vec<(u32, Option<TrackFeatures>)> =
      (0..14).map(|i| (i, f(120.0, 0, 1, loud(i)))).collect();
    let order = smart_order(&tracks, Some(&7));
    let mut run = 0;
    let mut longest = 0;
    let mut last_way = 0i8;
    for pair in order.windows(2) {
      let way = if loud(pair[1]) > loud(pair[0]) { 1 } else { -1 };
      run = if way == last_way { run + 1 } else { 1 };
      last_way = way;
      longest = longest.max(run);
    }
    assert!(longest <= WAVE_MAX_RUN + 1, "{order:?}");
  }

  // --- chance ---

  use rand::rngs::StdRng;
  use rand::seq::SliceRandom;
  use rand::SeedableRng;
  use std::collections::HashSet;

  /// A playlist of `n` tracks with spread-out features, `plain` of them without any.
  fn playlist(n: u32, plain: u32) -> Vec<(u32, Option<TrackFeatures>)> {
    let mut rng = StdRng::seed_from_u64(99);
    (0..n)
      .map(|i| {
        let features = (i >= plain).then(|| {
          let r = |rng: &mut StdRng| rand::RngExt::random_range(rng, 0.0f32..1.0);
          TrackFeatures {
            tempo: Some(70.0 + 100.0 * r(&mut rng)),
            key: Some((r(&mut rng) * 12.0) as u8 % 12),
            mode: Some((r(&mut rng) * 2.0) as u8 % 2),
            loudness: Some(-24.0 + 16.0 * r(&mut rng)),
            ..TrackFeatures::default()
          }
        });
        (i, features)
      })
      .collect()
  }

  fn pairs(order: &[u32]) -> HashSet<(u32, u32)> {
    order
      .windows(2)
      .map(|w| (w[0].min(w[1]), w[0].max(w[1])))
      .collect()
  }

  fn mean_step(tracks: &[(u32, Option<TrackFeatures>)], order: &[u32]) -> f32 {
    let of = |id: &u32| tracks[*id as usize].1.unwrap_or_default();
    let sum: f32 = order
      .windows(2)
      .map(|w| distance(&of(&w[0]), &of(&w[1])))
      .sum();
    sum / (order.len() - 1) as f32
  }

  fn varied(tracks: &[(u32, Option<TrackFeatures>)], seed: u64, v: Variety) -> Vec<u32> {
    let mut rng = StdRng::seed_from_u64(seed);
    smart_order_varied(tracks, Some(&0), &mut rng, v)
  }

  /// Mean share of neighbour pairs two seeds have in common, and the mean step, for `v`.
  fn measure(v: Variety) -> (f32, f32) {
    let tracks = playlist(150, 0);
    let orders: Vec<Vec<u32>> = (1..=8).map(|seed| varied(&tracks, seed, v)).collect();
    let (mut shared, mut count) = (0.0, 0);
    for a in 0..orders.len() {
      for b in a + 1..orders.len() {
        let common = pairs(&orders[a]).intersection(&pairs(&orders[b])).count();
        shared += common as f32 / (orders[a].len() - 1) as f32;
        count += 1;
      }
    }
    let step = orders.iter().map(|o| mean_step(&tracks, o)).sum::<f32>() / orders.len() as f32;
    (shared / count as f32, step)
  }

  #[test]
  #[ignore = "prints the sweep the strength was chosen from: cargo test variety_numbers -- --ignored --nocapture"]
  fn variety_numbers_for_choosing_the_strength() {
    let tracks = playlist(150, 0);
    let greedy = smart_order(&tracks, Some(&0));
    let mut shuffled: Vec<u32> = (0..150).collect();
    shuffled.shuffle(&mut StdRng::seed_from_u64(5));
    println!(
      "greedy step {:.3}, shuffle step {:.3}",
      mean_step(&tracks, &greedy),
      mean_step(&tracks, &shuffled)
    );
    for pool in [1, 3, 4, 5, 6, 8] {
      for temperature in [0.04, 0.08, 0.12, 0.2] {
        let (shared, step) = measure(Variety { pool, temperature });
        println!("pool {pool} temp {temperature}: shared pairs {shared:.3}, step {step:.3}");
      }
    }
  }

  #[test]
  fn the_chosen_variety_differs_between_seeds_yet_stays_smooth() {
    let tracks = playlist(150, 0);
    let greedy = smart_order(&tracks, Some(&0));
    let greedy_step = mean_step(&tracks, &greedy);
    let mut shuffled: Vec<u32> = (0..150).collect();
    shuffled.shuffle(&mut StdRng::seed_from_u64(5));
    let shuffle_step = mean_step(&tracks, &shuffled);
    let (shared, step) = measure(VARIETY);
    // Two orders share well under half of their neighbour pairs ...
    assert!(shared < 0.45, "shared pairs {shared}");
    // ... the average step stays near greedy's and far below a shuffle's.
    assert!(
      step < greedy_step * 1.6,
      "step {step} vs greedy {greedy_step}"
    );
    assert!(
      step < shuffle_step * 0.6,
      "step {step} vs shuffle {shuffle_step}"
    );
  }

  #[test]
  fn the_same_seed_gives_the_same_varied_order_and_every_id_once() {
    let tracks = playlist(60, 7);
    let a = varied(&tracks, 3, VARIETY);
    assert_eq!(a, varied(&tracks, 3, VARIETY));
    assert_ne!(a, varied(&tracks, 4, VARIETY));
    assert_eq!(a[0], 0, "the start stays first");
    let mut sorted = a.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..60).collect::<Vec<u32>>());
  }

  #[test]
  fn without_a_start_the_opening_track_and_the_plain_tracks_vary_with_the_seed() {
    let tracks = playlist(60, 8);
    let open = |seed| {
      let mut rng = StdRng::seed_from_u64(seed);
      smart_order_varied(&tracks, None, &mut rng, VARIETY)
    };
    let firsts: HashSet<u32> = (1..=12).map(|seed| open(seed)[0]).collect();
    assert!(firsts.len() >= 4, "openers {firsts:?}");
    // The tracks without features (ids 0..8) land in different places, yet stay spread out:
    // none of the three quarters is without one for any seed.
    let places: HashSet<Vec<usize>> = (1..=6)
      .map(|seed| {
        let order = open(seed);
        let at: Vec<usize> = (0..60).filter(|&i| order[i] < 8).collect();
        assert!(at[0] < 20 && at[7] > 40, "{at:?}");
        at
      })
      .collect();
    assert!(places.len() >= 4);
  }

  #[test]
  fn a_pool_of_one_is_the_greedy_order() {
    let tracks = playlist(80, 0);
    let one = Variety {
      pool: 1,
      temperature: 0.08,
    };
    assert_eq!(varied(&tracks, 9, one), smart_order(&tracks, Some(&0)));
  }
}

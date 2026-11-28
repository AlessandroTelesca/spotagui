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

/// Orders `tracks` (id, features) into a smooth listening chain.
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

  let chain = chain_order(
    tracks,
    &mut rich,
    start_index.filter(|i| usable(*i).is_some()),
  );

  // Merge: the plain tracks go to evenly spaced slots of the rest of the result.
  let offset = usize::from(head.is_some());
  let rest = total - offset;
  let mut order: Vec<usize> = Vec::with_capacity(total);
  order.extend(head);
  let mut chain = chain.into_iter();
  let mut plain = plain.into_iter();
  let spare = plain.len();
  let mut next_plain = 0usize;
  for slot in 0..rest {
    // The k-th plain track (0-based) sits at slot (k+1)*rest/(spare+1).
    let due = spare > 0 && next_plain < spare && slot == ((next_plain + 1) * rest) / (spare + 1);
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

fn chain_order<Id>(
  tracks: &[(Id, Option<TrackFeatures>)],
  rich: &mut Vec<usize>,
  start: Option<usize>,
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
    let mut best: Option<(usize, f32)> = None;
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
      // Strictly smaller wins, so the earliest track in the input breaks ties.
      if best.is_none_or(|(_, best_cost)| cost < best_cost) {
        best = Some((position, cost));
      }
    }
    let Some((position, _)) = best else {
      break;
    };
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
}

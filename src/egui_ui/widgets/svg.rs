//! Paints the mock's inline SVG icons: a small path parser (M L H V C S A Z, absolute and
//! relative), curves flattened to polylines, fills triangulated by ear clipping. Strokes get
//! round caps and joins by circles at the ends, so a heavy line looks like the browser's.

use eframe::egui::{pos2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke};

/// One flattened subpath, in the 24 by 24 viewBox of the mock.
#[derive(Debug, Clone, PartialEq)]
pub struct Sub {
  pub points: Vec<Pos2>,
  pub closed: bool,
}

/// What a `Part` of an icon is drawn with.
#[derive(Debug, Clone, Copy)]
pub struct Part {
  pub d: &'static str,
  pub fill: bool,
  /// The stroke width in viewBox units, `None` for none (the mock's default is 1.8).
  pub stroke: Option<f32>,
}

/// A part, parsed and triangulated once.
pub struct Parsed {
  pub subs: Vec<Sub>,
  pub triangles: Vec<Vec<[usize; 3]>>,
  pub stroke: Option<f32>,
}

pub fn prepare(part: &Part) -> Parsed {
  let subs = parse(part.d);
  let triangles = if part.fill {
    subs.iter().map(|sub| triangulate(&sub.points)).collect()
  } else {
    Vec::new()
  };
  Parsed {
    subs,
    triangles,
    stroke: part.stroke,
  }
}

/// Paints `parsed` into the square `rect` (the viewBox scaled to it).
pub fn paint(painter: &Painter, rect: Rect, parsed: &Parsed, color: Color32) {
  let scale = rect.width() / 24.0;
  let at = |p: Pos2| rect.min + p.to_vec2() * scale;
  for (sub, triangles) in parsed.subs.iter().zip(
    parsed
      .triangles
      .iter()
      .map(Some)
      .chain(std::iter::repeat(None)),
  ) {
    let points: Vec<Pos2> = sub.points.iter().copied().map(at).collect();
    if let Some(triangles) = triangles {
      let mut mesh = Mesh::default();
      for point in &points {
        mesh.colored_vertex(*point, color);
      }
      for [a, b, c] in triangles {
        mesh.add_triangle(*a as u32, *b as u32, *c as u32);
      }
      painter.add(Shape::mesh(mesh));
    }
    if let Some(width) = parsed.stroke {
      let stroke = Stroke::new(width * scale, color);
      if sub.closed {
        painter.add(Shape::closed_line(points, stroke));
      } else {
        for end in [points.first(), points.last()].into_iter().flatten() {
          painter.circle_filled(*end, stroke.width / 2.0, color);
        }
        painter.add(Shape::line(points, stroke));
      }
    }
  }
}

/// Parses SVG path data into flattened subpaths.
pub fn parse(d: &str) -> Vec<Sub> {
  let mut tokens = Tokens::new(d);
  let mut subs: Vec<Sub> = Vec::new();
  let mut current = Pos2::ZERO;
  let mut start = Pos2::ZERO;
  let mut last_control: Option<Pos2> = None;
  let mut command = 'M';
  let mut open: Vec<Pos2> = Vec::new();
  let finish = |open: &mut Vec<Pos2>, subs: &mut Vec<Sub>, closed: bool| {
    if open.len() > 1 {
      subs.push(Sub {
        points: std::mem::take(open),
        closed,
      });
    } else {
      open.clear();
    }
  };
  while let Some(next) = tokens.command(command) {
    command = next;
    let relative = command.is_ascii_lowercase();
    let origin = if relative { current } else { Pos2::ZERO };
    let mut cubic_control = None;
    match command.to_ascii_uppercase() {
      'M' => {
        finish(&mut open, &mut subs, false);
        let Some(p) = tokens.point() else { break };
        current = origin + p.to_vec2();
        start = current;
        open.push(current);
        // Further pairs after a move are implicit lines.
        command = if relative { 'l' } else { 'L' };
      }
      'L' => {
        let Some(p) = tokens.point() else { break };
        current = origin + p.to_vec2();
        open.push(current);
      }
      'H' => {
        let Some(x) = tokens.number() else { break };
        current.x = if relative { current.x + x } else { x };
        open.push(current);
      }
      'V' => {
        let Some(y) = tokens.number() else { break };
        current.y = if relative { current.y + y } else { y };
        open.push(current);
      }
      'C' => {
        let (Some(a), Some(b), Some(c)) = (tokens.point(), tokens.point(), tokens.point()) else {
          break;
        };
        let (a, b, c) = (
          origin + a.to_vec2(),
          origin + b.to_vec2(),
          origin + c.to_vec2(),
        );
        flatten_cubic(current, a, b, c, &mut open);
        cubic_control = Some(b);
        current = c;
      }
      'S' => {
        let (Some(b), Some(c)) = (tokens.point(), tokens.point()) else {
          break;
        };
        let (b, c) = (origin + b.to_vec2(), origin + c.to_vec2());
        let a = last_control.map_or(current, |control| current + (current - control));
        flatten_cubic(current, a, b, c, &mut open);
        cubic_control = Some(b);
        current = c;
      }
      'A' => {
        let (Some(rx), Some(ry), Some(rotation), Some(large), Some(sweep), Some(p)) = (
          tokens.number(),
          tokens.number(),
          tokens.number(),
          tokens.flag(),
          tokens.flag(),
          tokens.point(),
        ) else {
          break;
        };
        let end = origin + p.to_vec2();
        flatten_arc(current, rx, ry, rotation, large, sweep, end, &mut open);
        current = end;
      }
      'Z' => {
        finish(&mut open, &mut subs, true);
        current = start;
        open.push(current);
      }
      _ => break,
    }
    last_control = cubic_control;
  }
  finish(&mut open, &mut subs, false);
  subs
}

struct Tokens<'a> {
  rest: &'a str,
}

impl<'a> Tokens<'a> {
  fn new(d: &'a str) -> Self {
    Tokens { rest: d }
  }

  fn skip(&mut self) {
    self.rest = self
      .rest
      .trim_start_matches(|c: char| c == ' ' || c == ',' || c == '\n');
  }

  /// The next command letter, or `previous` when numbers follow (an implicit repeat).
  fn command(&mut self, previous: char) -> Option<char> {
    self.skip();
    let c = self.rest.chars().next()?;
    if c.is_ascii_alphabetic() {
      self.rest = &self.rest[1..];
      Some(c)
    } else {
      Some(previous)
    }
  }

  fn number(&mut self) -> Option<f32> {
    self.skip();
    let bytes = self.rest.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'-' | b'+')) {
      end += 1;
    }
    let mut dot = false;
    while let Some(b) = bytes.get(end) {
      match b {
        b'0'..=b'9' => end += 1,
        b'.' if !dot => {
          dot = true;
          end += 1;
        }
        _ => break,
      }
    }
    let number = self.rest[..end].parse().ok()?;
    self.rest = &self.rest[end..];
    Some(number)
  }

  /// An arc flag: a single `0` or `1`, which may be glued to what follows.
  fn flag(&mut self) -> Option<bool> {
    self.skip();
    let c = self.rest.chars().next()?;
    self.rest = &self.rest[1..];
    match c {
      '0' => Some(false),
      '1' => Some(true),
      _ => None,
    }
  }

  fn point(&mut self) -> Option<Pos2> {
    Some(pos2(self.number()?, self.number()?))
  }
}

fn flatten_cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, out: &mut Vec<Pos2>) {
  const STEPS: usize = 14;
  for i in 1..=STEPS {
    let t = i as f32 / STEPS as f32;
    let u = 1.0 - t;
    let p = p0.to_vec2() * (u * u * u)
      + p1.to_vec2() * (3.0 * u * u * t)
      + p2.to_vec2() * (3.0 * u * t * t)
      + p3.to_vec2() * (t * t * t);
    out.push(p.to_pos2());
  }
}

/// The SVG arc, from its endpoint form (SVG 1.1 implementation notes F.6.5).
#[allow(clippy::too_many_arguments)]
fn flatten_arc(
  from: Pos2,
  rx: f32,
  ry: f32,
  rotation_deg: f32,
  large: bool,
  sweep: bool,
  to: Pos2,
  out: &mut Vec<Pos2>,
) {
  let (mut rx, mut ry) = (rx.abs(), ry.abs());
  if rx == 0.0 || ry == 0.0 || from == to {
    out.push(to);
    return;
  }
  let phi = rotation_deg.to_radians();
  let (sin, cos) = phi.sin_cos();
  let half = (from - to) / 2.0;
  let x1 = cos * half.x + sin * half.y;
  let y1 = -sin * half.x + cos * half.y;
  let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
  if lambda > 1.0 {
    let scale = lambda.sqrt();
    rx *= scale;
    ry *= scale;
  }
  let numerator = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
  let denominator = rx * rx * y1 * y1 + ry * ry * x1 * x1;
  let mut factor = (numerator / denominator).max(0.0).sqrt();
  if large == sweep {
    factor = -factor;
  }
  let cx1 = factor * rx * y1 / ry;
  let cy1 = -factor * ry * x1 / rx;
  let centre = pos2(
    cos * cx1 - sin * cy1 + (from.x + to.x) / 2.0,
    sin * cx1 + cos * cy1 + (from.y + to.y) / 2.0,
  );
  let angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
    let dot = ux * vx + uy * vy;
    let length = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
    let mut a = (dot / length).clamp(-1.0, 1.0).acos();
    if ux * vy - uy * vx < 0.0 {
      a = -a;
    }
    a
  };
  let theta = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
  let mut delta = angle(
    (x1 - cx1) / rx,
    (y1 - cy1) / ry,
    (-x1 - cx1) / rx,
    (-y1 - cy1) / ry,
  );
  if !sweep && delta > 0.0 {
    delta -= std::f32::consts::TAU;
  } else if sweep && delta < 0.0 {
    delta += std::f32::consts::TAU;
  }
  let steps = ((delta.abs() / (std::f32::consts::PI / 12.0)).ceil() as usize).max(2);
  for i in 1..=steps {
    let a = theta + delta * i as f32 / steps as f32;
    let (sa, ca) = a.sin_cos();
    let x = rx * ca;
    let y = ry * sa;
    out.push(pos2(
      cos * x - sin * y + centre.x,
      sin * x + cos * y + centre.y,
    ));
  }
  if let Some(last) = out.last_mut() {
    *last = to;
  }
}

/// Ear clipping of a simple polygon (counter-clockwise or clockwise); indices into `points`.
pub fn triangulate(points: &[Pos2]) -> Vec<[usize; 3]> {
  // A closed path repeats its first point at the end.
  let n = if points.len() > 1 && points.first() == points.last() {
    points.len() - 1
  } else {
    points.len()
  };
  if n < 3 {
    return Vec::new();
  }
  let area: f32 = (0..n)
    .map(|i| {
      let (a, b) = (points[i], points[(i + 1) % n]);
      a.x * b.y - b.x * a.y
    })
    .sum();
  let mut indices: Vec<usize> = if area >= 0.0 {
    (0..n).collect()
  } else {
    (0..n).rev().collect()
  };
  let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
  let inside = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
    cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
  };
  let mut out = Vec::new();
  let mut guard = 0;
  while indices.len() > 3 && guard < 10_000 {
    guard += 1;
    let m = indices.len();
    let ear = (0..m).find(|&i| {
      let (ia, ib, ic) = (indices[(i + m - 1) % m], indices[i], indices[(i + 1) % m]);
      let (a, b, c) = (points[ia], points[ib], points[ic]);
      cross(a, b, c) > 1e-6
        && !indices
          .iter()
          .filter(|&&j| j != ia && j != ib && j != ic)
          .any(|&j| inside(points[j], a, b, c))
    });
    match ear {
      Some(i) => {
        let (ia, ib, ic) = (indices[(i + m - 1) % m], indices[i], indices[(i + 1) % m]);
        out.push([ia, ib, ic]);
        indices.remove(i);
      }
      // A degenerate polygon: drop a vertex rather than loop.
      None => {
        indices.remove(0);
      }
    }
  }
  if indices.len() == 3 {
    out.push([indices[0], indices[1], indices[2]]);
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  fn bounds(sub: &Sub) -> Rect {
    Rect::from_points(&sub.points)
  }

  #[test]
  fn relative_and_absolute_lines_make_the_same_square() {
    let a = parse("M2 2h4v4h-4z");
    let b = parse("M2 2L6 2L6 6L2 6Z");
    assert_eq!(
      bounds(&a[0]),
      Rect::from_min_max(pos2(2.0, 2.0), pos2(6.0, 6.0))
    );
    assert_eq!(bounds(&b[0]), bounds(&a[0]));
    assert!(a[0].closed);
  }

  #[test]
  fn an_arc_stays_on_its_circle_and_ends_where_it_was_told() {
    let subs = parse("M4 10a6 6 0 0 1 12 0");
    let points = &subs[0].points;
    assert_eq!(*points.last().unwrap(), pos2(16.0, 10.0));
    for p in points {
      let distance = ((p.x - 10.0).powi(2) + (p.y - 10.0).powi(2)).sqrt();
      assert!(
        (distance - 6.0).abs() < 0.05,
        "{p:?} is {distance} from the centre"
      );
    }
    // Sweep 1 from left to right goes over the top (y decreases).
    assert!(points.iter().any(|p| p.y < 5.0));
  }

  #[test]
  fn numbers_glued_by_a_second_dot_are_two_numbers() {
    let subs = parse("M0 0l.6.6");
    assert_eq!(subs[0].points[1], pos2(0.6, 0.6));
  }

  #[test]
  fn a_concave_polygon_is_filled_with_its_exact_area() {
    // An arrow head: area 6 (the notch removes 2 from the 8 of its hull).
    let points = [
      pos2(0.0, 0.0),
      pos2(4.0, 2.0),
      pos2(0.0, 4.0),
      pos2(1.0, 2.0),
    ];
    let triangles = triangulate(&points);
    let area: f32 = triangles
      .iter()
      .map(|[a, b, c]| {
        let (a, b, c) = (points[*a], points[*b], points[*c]);
        ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0
      })
      .sum();
    assert!((area - 6.0).abs() < 1e-4, "area {area}");
  }
}

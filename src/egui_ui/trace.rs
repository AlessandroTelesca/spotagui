//! The startup measurement: the time from process start to the end of the first painted frame.

use std::time::{Duration, Instant};

/// How long this process has been alive, from the kernel's start time, so that loading the
/// binary counts. Falls back to the time since `fallback` when /proc cannot say.
pub fn process_age(fallback: Instant) -> Duration {
  from_proc().unwrap_or_else(|| fallback.elapsed())
}

fn from_proc() -> Option<Duration> {
  let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
  let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
  // SAFETY: sysconf only reads a constant of the running system.
  let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
  age_from(&stat, &uptime, u64::try_from(ticks).ok()?)
}

/// `stat` is /proc/self/stat, `uptime` /proc/uptime and `ticks_per_second` the clock tick rate.
fn age_from(stat: &str, uptime: &str, ticks_per_second: u64) -> Option<Duration> {
  // The command name is parenthesised and may hold spaces; the fields after it start at the third.
  let after_name = &stat[stat.rfind(')')? + 1..];
  let start_ticks: u64 = after_name.split_whitespace().nth(19)?.parse().ok()?;
  let up: f64 = uptime.split_whitespace().next()?.parse().ok()?;
  let started = start_ticks as f64 / ticks_per_second.max(1) as f64;
  (up >= started).then(|| Duration::from_secs_f64(up - started))
}

/// The one line the checks look for.
pub fn first_frame_line(age: Duration) -> String {
  format!("spotagui: first frame after {} ms", age.as_millis())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_age_is_the_uptime_minus_the_start_time_in_seconds() {
    // Fields 3 onward after the name: starttime is field 22, the 20th after the name.
    let stat = "42 (spota gui) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 12345 0 0";
    let age = age_from(stat, "130.50 99.0", 100).unwrap();
    assert_eq!(age.as_millis(), 7_050);
  }

  #[test]
  fn a_start_time_in_the_future_gives_no_age() {
    let stat = "42 (x) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 99999 0 0";
    assert_eq!(age_from(stat, "10.0 1.0", 100), None);
  }

  #[test]
  fn the_line_has_the_documented_shape() {
    assert_eq!(
      first_frame_line(Duration::from_millis(312)),
      "spotagui: first frame after 312 ms"
    );
  }
}

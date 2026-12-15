//! The Smart DJ orders that were finished, one per playlist or album, kept between starts so
//! "Continue last order" can pick one up (`djorders.json`, a page like `features.json`). At most
//! [`CAP`] contexts: an order is a few thousand bytes of uris, so 24 of them stay small, and the
//! oldest used go first.

use super::pages::{PageKey, Pages};
use serde::{Deserialize, Serialize};

/// The most contexts kept.
pub const CAP: usize = 24;

/// One finished order and how far the listener got.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoredOrder {
  /// The playlist or album uri.
  pub context: String,
  /// The order, every track once.
  pub order: Vec<String>,
  /// The last track reached in it.
  #[serde(default)]
  pub last: Option<String>,
}

pub fn load(pages: &Pages) -> Vec<StoredOrder> {
  pages.load(&PageKey::DjOrders).unwrap_or_default()
}

pub fn store(pages: &Pages, orders: &[StoredOrder]) {
  pages.store(&PageKey::DjOrders, &orders.to_vec());
}

/// Puts `order` in as the newest, replacing the same context's; only the newest `cap` stay.
pub fn put(orders: &mut Vec<StoredOrder>, order: StoredOrder, cap: usize) {
  orders.retain(|o| o.context != order.context);
  orders.push(order);
  let extra = orders.len().saturating_sub(cap);
  orders.drain(..extra);
}

/// Records that `track` was reached in `context`'s order; false when nothing changed (so the
/// caller writes nothing).
pub fn reach(orders: &mut [StoredOrder], context: &str, track: &str) -> bool {
  let Some(entry) = orders.iter_mut().find(|o| o.context == context) else {
    return false;
  };
  if entry.last.as_deref() == Some(track) || !entry.order.iter().any(|t| t == track) {
    return false;
  }
  entry.last = Some(track.to_owned());
  true
}

pub fn find<'a>(orders: &'a [StoredOrder], context: &str) -> Option<&'a StoredOrder> {
  orders.iter().find(|o| o.context == context)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn order(context: &str, tracks: &[&str]) -> StoredOrder {
    StoredOrder {
      context: context.into(),
      order: tracks.iter().map(|t| (*t).into()).collect(),
      last: None,
    }
  }

  #[test]
  fn a_new_order_for_a_context_replaces_the_old_and_goes_last() {
    let mut orders = vec![order("a", &["1"]), order("b", &["2"])];
    put(&mut orders, order("a", &["3"]), 5);
    let contexts: Vec<&str> = orders.iter().map(|o| o.context.as_str()).collect();
    assert_eq!(contexts, ["b", "a"]);
    assert_eq!(orders[1].order, ["3"]);
  }

  #[test]
  fn the_cap_drops_the_contexts_used_longest_ago() {
    let mut orders = Vec::new();
    for i in 0..30 {
      put(&mut orders, order(&format!("c{i}"), &["t"]), CAP);
    }
    assert_eq!(orders.len(), CAP);
    assert_eq!(orders[0].context, "c6");
    assert!(find(&orders, "c5").is_none());
  }

  #[test]
  fn reaching_a_track_is_recorded_once_and_only_for_a_track_of_the_order() {
    let mut orders = vec![order("a", &["1", "2"])];
    assert!(reach(&mut orders, "a", "2"));
    assert!(!reach(&mut orders, "a", "2"), "no change, no write");
    assert!(!reach(&mut orders, "a", "zzz"));
    assert!(!reach(&mut orders, "other", "1"));
    assert_eq!(orders[0].last.as_deref(), Some("2"));
  }

  #[test]
  fn a_stored_order_survives_a_json_round_trip_and_an_old_entry_without_last_loads() {
    let orders = vec![order("a", &["1", "2"])];
    let text = serde_json::to_string(&orders).unwrap();
    assert_eq!(
      serde_json::from_str::<Vec<StoredOrder>>(&text).unwrap(),
      orders
    );
    let old: Vec<StoredOrder> = serde_json::from_str(r#"[{"context":"a","order":["1"]}]"#).unwrap();
    assert_eq!(old[0].last, None);
  }

  #[test]
  fn orders_and_the_position_reached_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
      Pages::open(
        dir.path().to_path_buf(),
        8 << 20,
        std::time::Duration::from_millis(5),
      )
    };
    let mut orders = Vec::new();
    {
      let pages = open();
      put(&mut orders, order("a", &["1", "2", "3"]), CAP);
      store(&pages, &orders);
      assert!(reach(&mut orders, "a", "2"));
      store(&pages, &orders);
      // Dropping the pages (the app quitting) writes what is still pending.
    }
    let back = load(&open());
    assert_eq!(back, orders);
    assert_eq!(find(&back, "a").unwrap().last.as_deref(), Some("2"));
  }
}

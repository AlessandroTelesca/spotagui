# Wheel scroll ownership

`src/egui_ui/scroll.rs`, called once a frame from `shell::show` before anything draws.

egui smooths a mouse-wheel notch over several frames: the notch goes into a pool that drains into `InputState::smooth_scroll_delta`, and whichever scroll area the pointer is over when a share is released takes it. So a notch given in one list, followed by a move of the pointer onto another list, kept scrolling the other one (round 4, N3: "scrolling on one view and then moving the mouse to another scrollable area causes the other area to scroll").

## The rule

- A wheel event belongs to the *region* the pointer was in when it arrived: the left column, the content area, or a layer above the panels (a menu, the Preferences modal): `scroll::region_of(x, left_edge, over_panels)`. In the small layout there is no left column.
- While the pointer is in another region, the delta egui releases is zeroed (`ctx.input_mut(|i| i.smooth_scroll_delta = ZERO)`): the leftover is dropped, not handed on. Back in the original region it continues. A new wheel event starts a new scroll with the region it arrives in; a frame with no scrolling forgets the owner (`Gate::allow`, the pure part).
- *Why drop, not follow the original area:* that area is no longer under the pointer; a scroll that moves something the user is not looking at is worse than one that stops a few frames early. *Why zero the delta and not empty the pool:* the pool is egui's private state (`WheelState` is not reachable), and it drains harmlessly into nothing.
- Granularity is the region, not the individual `ScrollArea`: two scroll areas inside the content area (a page and a list in a card) still share a notch. Not needed for the reported case, which was the column against the content area.

## Tests

`scroll.rs`: a scroll belongs to the region it started in, a new notch starts a new scroll in its region, an idle frame forgets the owner, the regions split at the column's edge and a layer above is its own.

## Related

[now-column.md](now-column.md), [preferences.md](preferences.md) (the "Scroll speed" row sets the notch size, `style::sync_scroll`), [../../architecture/overview.md](../../architecture/overview.md)

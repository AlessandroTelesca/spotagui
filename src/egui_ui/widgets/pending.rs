//! Commands a deep widget (a card's menu) wants sent but cannot return: it parks them in egui
//! memory and the shell takes them once a frame.

use crate::egui_ui::link::Command;
use eframe::egui::{Context, Id};

fn id() -> Id {
  Id::unique("pending-commands")
}

/// Parks commands for the shell's next [`take`].
pub fn push(ctx: &Context, commands: Vec<Command>) {
  if commands.is_empty() {
    return;
  }
  ctx.data_mut(|data| {
    data
      .get_temp_mut_or_default::<Vec<Command>>(id())
      .extend(commands)
  });
  ctx.request_repaint();
}

/// The parked commands, emptied.
pub fn take(ctx: &Context) -> Vec<Command> {
  ctx.data_mut(|data| std::mem::take(data.get_temp_mut_or_default::<Vec<Command>>(id())))
}

//! Spare per-frame `Vec`s, kept so that building a frame reuses last frame's capacity.
//!
//! A play frame needs a few lists of tens of kilobytes. Allocations that large leave the
//! Windows heap's fast path, and searching its free lists every frame cost about a tenth of
//! the render thread. The buffers live in thread locals, so no renderer or skin type changes.

use std::cell::RefCell;

use crate::plan::DrawCommand;
use crate::skin::SkinRenderItem;

/// `behind`, `front` and `failed_overlay` of one skin pass.
const MAX_SPARE_ITEM_LISTS: usize = 3;
/// Keep an unusually large frame from pinning its memory for the rest of the session.
const MAX_SPARE_CAPACITY: usize = 16 * 1024;

thread_local! {
    static COMMANDS: RefCell<Vec<DrawCommand>> = const { RefCell::new(Vec::new()) };
    static ITEMS: RefCell<Vec<Vec<SkinRenderItem>>> = const { RefCell::new(Vec::new()) };
}

/// An empty command list with room for at least `capacity` commands.
pub(crate) fn take_commands(capacity: usize) -> Vec<DrawCommand> {
    let mut commands = COMMANDS.with(|spare| std::mem::take(&mut *spare.borrow_mut()));
    commands.reserve(capacity);
    commands
}

pub(crate) fn recycle_commands(mut commands: Vec<DrawCommand>) {
    // Dropping the elements first keeps their destructors outside the borrow.
    commands.clear();
    if commands.capacity() > MAX_SPARE_CAPACITY {
        return;
    }
    COMMANDS.with(|spare| {
        let mut spare = spare.borrow_mut();
        if commands.capacity() > spare.capacity() {
            *spare = commands;
        }
    });
}

/// An empty skin item list, with whatever capacity an earlier frame left behind.
pub(crate) fn take_items() -> Vec<SkinRenderItem> {
    ITEMS.with(|spare| spare.borrow_mut().pop()).unwrap_or_default()
}

pub(crate) fn recycle_items(mut items: Vec<SkinRenderItem>) {
    items.clear();
    if items.capacity() == 0 || items.capacity() > MAX_SPARE_CAPACITY {
        return;
    }
    ITEMS.with(|spare| {
        let mut spare = spare.borrow_mut();
        if spare.len() < MAX_SPARE_ITEM_LISTS {
            spare.push(items);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Color, Rect};

    fn command() -> DrawCommand {
        DrawCommand::Rect {
            rect: Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 },
            color: Color::rgb(1.0, 1.0, 1.0),
        }
    }

    #[test]
    fn commands_come_back_empty_with_their_capacity() {
        let mut commands = take_commands(300);
        commands.push(command());
        let (pointer, capacity) = (commands.as_ptr(), commands.capacity());
        recycle_commands(commands);

        let reused = take_commands(200);
        assert!(reused.is_empty());
        assert_eq!((reused.as_ptr(), reused.capacity()), (pointer, capacity));
        // The spare is out on loan, so a second list is a separate allocation.
        let second = take_commands(200);
        assert_ne!(second.as_ptr(), pointer);
    }

    #[test]
    fn item_lists_are_bounded_and_empty() {
        for _ in 0..MAX_SPARE_ITEM_LISTS + 2 {
            recycle_items(vec![SkinRenderItem::PopClip; 8]);
        }
        recycle_items(Vec::with_capacity(MAX_SPARE_CAPACITY + 1));
        for _ in 0..MAX_SPARE_ITEM_LISTS {
            let items = take_items();
            assert!(items.is_empty());
            assert!((8..=MAX_SPARE_CAPACITY).contains(&items.capacity()));
        }
        assert_eq!(take_items().capacity(), 0);
    }
}

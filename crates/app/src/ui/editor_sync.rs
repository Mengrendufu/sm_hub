use std::ops::Range;

use gpui_kit::base::input::{InputBaseState, InputModeKind};
use gpui_kit::*;

fn common_prefix_len(a: &str, b: &str) -> usize {
    let mut n = a
        .bytes()
        .zip(b.bytes())
        .take_while(|(x, y)| x == y)
        .count();
    while n > 0 && (!a.is_char_boundary(n) || !b.is_char_boundary(n)) {
        n -= 1;
    }
    n
}

fn common_suffix_len(a: &str, b: &str, prefix: usize) -> usize {
    let max = a.len().min(b.len()).saturating_sub(prefix);
    let mut n = 0;
    while n < max && a.as_bytes()[a.len() - 1 - n] == b.as_bytes()[b.len() - 1 - n] {
        n += 1;
    }
    while n > 0 && (!a.is_char_boundary(a.len() - n) || !b.is_char_boundary(b.len() - n)) {
        n -= 1;
    }
    n
}

/// Remap editor selections when backend text changes (e.g. app-level Undo/Redo)
/// so syncing through `set_value` does not reset the caret to 0.
pub(crate) fn remap_selections(
    selections: Vec<(Range<usize>, bool)>,
    old: &str,
    new: &str,
) -> Vec<(Range<usize>, bool)> {
    if selections.is_empty() {
        return selections;
    }
    if new.is_empty() {
        return selections
            .into_iter()
            .map(|(_, reversed)| (0..0, reversed))
            .collect();
    }
    if old.is_empty() {
        return selections
            .into_iter()
            .map(|(range, reversed)| {
                let start = range.start.min(new.len());
                let end = range.end.min(new.len());
                (start.min(end)..start.max(end), reversed)
            })
            .collect();
    }
    let prefix = common_prefix_len(old, new);
    let suffix = common_suffix_len(old, new, prefix);
    let old_end = old.len().saturating_sub(suffix);
    let new_end = new.len().saturating_sub(suffix);
    let map = |offset: usize| -> usize {
        let offset = offset.min(old.len());
        let mapped = if offset < prefix {
            offset
        } else if offset == prefix {
            if new_end > old_end {
                new_end
            } else {
                prefix
            }
        } else if offset >= old_end {
            ((offset as isize) + (new.len() as isize - old.len() as isize)).max(0) as usize
        } else if new_end > old_end {
            new_end
        } else {
            prefix
        };
        mapped.min(new.len())
    };
    selections
        .into_iter()
        .map(|(range, reversed)| {
            let start = map(range.start);
            let end = map(range.end);
            (start.min(end)..start.max(end), reversed)
        })
        .collect()
}

/// Replace an editor's text while preserving caret/selection and viewport scroll.
///
/// `set_value` resets multi-line selections to 0 and scrolls to the start. We
/// remap the previous selections across the text diff, restore them, and then
/// restore the previous scroll offset so the viewport does not jump to reveal
/// the caret at the bottom of the visible area.
pub(crate) fn sync_editor_text<M: InputModeKind>(
    state: &mut InputBaseState<M>,
    new_text: &str,
    window: &mut Window,
    cx: &mut Context<InputBaseState<M>>,
) -> bool {
    let current = state.value().to_string();
    if current == new_text {
        return false;
    }
    let selections = state.selections();
    let scroll = state.scroll_offset();
    let remapped = remap_selections(selections, &current, new_text);
    state.set_value(new_text.to_string(), window, cx);
    if !remapped.is_empty() {
        state.set_selections(remapped, cx);
    }
    state.set_scroll_offset(scroll, cx);
    true
}

#[cfg(test)]
mod tests {
    use super::remap_selections;

    #[test]
    fn remap_preserves_cursor_across_undo_and_redo() {
        // Undo removing a word typed after "hello": cursor at end stays at 5.
        assert_eq!(
            remap_selections(vec![(11..11, false)], "hello world", "hello"),
            vec![(5..5, false)]
        );
        // Redo re-inserting the word at the cursor moves caret to the end of insertion.
        assert_eq!(
            remap_selections(vec![(5..5, false)], "hello", "hello world"),
            vec![(11..11, false)]
        );
        // Cursor before the edited region is unchanged.
        assert_eq!(
            remap_selections(vec![(2..2, false)], "hello world", "hello"),
            vec![(2..2, false)]
        );
    }

    #[test]
    fn remap_clips_selection_into_new_text() {
        assert_eq!(
            remap_selections(vec![(6..11, false)], "hello world", "hello"),
            vec![(5..5, false)]
        );
    }
}

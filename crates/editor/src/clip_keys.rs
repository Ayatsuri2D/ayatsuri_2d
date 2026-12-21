//! egui-winit 0.36 reads Ctrl+C, X and V with Shift or Alt also held as
//! Copy, Cut and Paste and drops the key press, and Ctrl+Shift+V on an
//! empty clipboard comes through as nothing at all. Bindings such as Copy
//! Form (Ctrl+Shift+C), Paste Form (Ctrl+Shift+V) and Copy IDs
//! (Ctrl+Alt+C) never saw their key. Outside text fields the press is put
//! back here, before egui reads the frame's input. egui-winit 0.37 only
//! takes Ctrl alone as the clipboard, so this can go with that update.

use egui::{Event, Key, Modifiers, RawInput};

#[derive(Default)]
pub(crate) struct ClipKeys {
    /// C, X or V whose press egui-winit turned into a clipboard event,
    /// until its release comes
    down: Vec<Key>,
    /// the modifiers held, from the ModifiersChanged events egui-winit sends
    mods: Modifiers,
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
}

impl ClipKeys {
    /// `typing`: a text field has the keyboard, so the clipboard events
    /// stay what they are (Ctrl+Shift+V pastes there, as in a terminal).
    pub(crate) fn feed(&mut self, raw: &mut RawInput, typing: bool) {
        let mut out = Vec::with_capacity(raw.events.len());
        for e in raw.events.drain(..) {
            if let Event::ModifiersChanged(m) = e {
                self.mods = m;
            }
            let mods = self.mods;
            let extra = mods.command && (mods.shift || mods.alt);
            let clip = match e {
                Event::Copy => Some(Key::C),
                Event::Cut => Some(Key::X),
                Event::Paste(_) => Some(Key::V),
                _ => None,
            };
            if let Some(k) = clip {
                self.down.push(k);
                out.push(if extra && !typing { press(k, mods) } else { e });
                continue;
            }
            if let Event::Key { key, pressed: false, modifiers, .. } = e
                && matches!(key, Key::C | Key::X | Key::V)
            {
                let had = self.down.contains(&key);
                self.down.retain(|&d| d != key);
                // nothing at all came at the press (a paste on an empty
                // clipboard): the binding fires on the release instead
                if !had && modifiers.command && (modifiers.shift || modifiers.alt) && !typing {
                    out.push(press(key, modifiers));
                }
            }
            out.push(e);
        }
        raw.events = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CS: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };

    fn raw(modifiers: Modifiers, events: Vec<Event>) -> RawInput {
        let events = std::iter::once(Event::ModifiersChanged(modifiers)).chain(events).collect();
        RawInput { events, ..Default::default() }
    }

    fn release(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers }
    }

    fn pressed(r: &RawInput) -> Vec<(Key, Modifiers)> {
        r.events
            .iter()
            .filter_map(|e| match e {
                Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ctrl_shift_c_and_v_come_back_as_keys() {
        let mut k = ClipKeys::default();
        let mut r = raw(CS, vec![Event::Copy, Event::Paste("x".into())]);
        k.feed(&mut r, false);
        assert_eq!(pressed(&r), vec![(Key::C, CS), (Key::V, CS)]);
        assert!(!r.events.iter().any(|e| matches!(e, Event::Copy | Event::Paste(_))));
        // their releases add nothing
        let mut r = raw(CS, vec![release(Key::C, CS), release(Key::V, CS)]);
        k.feed(&mut r, false);
        assert!(pressed(&r).is_empty());
    }

    #[test]
    fn plain_ctrl_c_and_text_fields_keep_the_clipboard() {
        let mut k = ClipKeys::default();
        let mut r = raw(Modifiers::COMMAND, vec![Event::Copy]);
        k.feed(&mut r, false);
        assert!(matches!(r.events[..], [_, Event::Copy]));
        let mut r = raw(CS, vec![Event::Paste("x".into())]);
        k.feed(&mut r, true);
        assert!(matches!(r.events[..], [_, Event::Paste(_)]));
    }

    #[test]
    fn ctrl_shift_v_on_an_empty_clipboard_fires_on_release() {
        let mut k = ClipKeys::default();
        let mut r = raw(CS, vec![release(Key::V, CS)]);
        k.feed(&mut r, false);
        assert_eq!(pressed(&r), vec![(Key::V, CS)]);
    }

    #[test]
    fn held_repeats_leave_nothing_behind() {
        let mut k = ClipKeys::default();
        let mut r = raw(CS, vec![Event::Copy, Event::Copy, Event::Copy]);
        k.feed(&mut r, false);
        assert_eq!(pressed(&r).len(), 3);
        let mut r = raw(CS, vec![release(Key::C, CS)]);
        k.feed(&mut r, false);
        assert!(k.down.is_empty());
    }
}

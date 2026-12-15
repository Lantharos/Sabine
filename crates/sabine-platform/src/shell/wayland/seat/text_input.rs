use std::sync::Mutex;

use smithay_client_toolkit::dispatch2::Dispatch2;
use wayland_client::{Connection, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    self, ContentHint, ContentPurpose, ZwpTextInputV3,
};

use crate::shell::{Ime, ImePurpose, ImeState, WindowEvent, WindowId};

use super::super::state::State;

/// What the input method sent since its last `done`.
#[derive(Default)]
pub(in super::super) struct TextInputData(Mutex<Pending>);

#[derive(Default)]
struct Pending {
    window: Option<WindowId>,
    preedit: Option<(String, Option<(usize, usize)>)>,
    commit: Option<String>,
    delete: Option<(usize, usize)>,
}

impl Dispatch2<ZwpTextInputV3, State> for TextInputData {
    fn event(
        &self,
        state: &mut State,
        text_input: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let mut pending = self.0.lock().unwrap();
        match event {
            zwp_text_input_v3::Event::Enter { surface } => {
                let Some(id) = state.window_id(&surface) else {
                    return;
                };
                pending.window = Some(id);
                let Some(window) = state.windows.get(&id) else {
                    return;
                };
                let mut window = window.lock();
                window.text_inputs.push(text_input.clone());
                if let Some(ime) = &window.ime {
                    send_state(text_input, Some(ime), true);
                    drop(window);
                    state.push(id, WindowEvent::Ime(Ime::Enabled));
                }
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                text_input.disable();
                text_input.commit();
                let Some(id) = pending.window.take() else {
                    return;
                };
                if let Some(window) = state.windows.get(&id) {
                    window
                        .lock()
                        .text_inputs
                        .retain(|entered| entered != text_input);
                }
                state.push(id, WindowEvent::Ime(Ime::Disabled));
            }
            zwp_text_input_v3::Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                let cursor = usize::try_from(cursor_begin)
                    .ok()
                    .map(|begin| (begin, usize::try_from(cursor_end).unwrap_or(begin)));
                pending.preedit = Some((text.unwrap_or_default(), cursor));
            }
            zwp_text_input_v3::Event::CommitString { text } => pending.commit = text,
            zwp_text_input_v3::Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => pending.delete = Some((before_length as usize, after_length as usize)),
            zwp_text_input_v3::Event::Done { .. } => {
                let Some(id) = pending.window else {
                    return;
                };
                let preedit = pending.preedit.take().unwrap_or_default();
                let commit = pending.commit.take();
                let delete = pending.delete.take();
                if commit.is_some() || delete.is_some() {
                    state.push(id, WindowEvent::Ime(Ime::Preedit(String::new(), None)));
                }
                if let Some((before_bytes, after_bytes)) = delete {
                    state.push(
                        id,
                        WindowEvent::Ime(Ime::DeleteSurrounding {
                            before_bytes,
                            after_bytes,
                        }),
                    );
                }
                if let Some(text) = commit {
                    state.push(id, WindowEvent::Ime(Ime::Commit(text)));
                }
                state.push(id, WindowEvent::Ime(Ime::Preedit(preedit.0, preedit.1)));
            }
            _ => {}
        }
    }
}

/// Tells the input method about the focused field, or that there is none.
pub(in super::super) fn send_state(
    text_input: &ZwpTextInputV3,
    ime: Option<&ImeState>,
    toggled: bool,
) {
    let Some(ime) = ime else {
        text_input.disable();
        text_input.commit();
        return;
    };
    if toggled {
        text_input.enable();
    }
    let mut hint = ContentHint::None;
    if ime.hint.completion {
        hint |= ContentHint::Completion;
    }
    if ime.hint.spellcheck {
        hint |= ContentHint::Spellcheck;
    }
    text_input.set_content_type(hint, purpose(ime.purpose));
    text_input.set_cursor_rectangle(
        ime.cursor_position.x.round() as i32,
        ime.cursor_position.y.round() as i32,
        ime.cursor_size.width.round() as i32,
        ime.cursor_size.height.round() as i32,
    );
    if let Some(surrounding) = &ime.surrounding {
        text_input.set_surrounding_text(
            surrounding.text.clone(),
            surrounding.cursor as i32,
            surrounding.anchor as i32,
        );
    }
    text_input.commit();
}

fn purpose(purpose: ImePurpose) -> ContentPurpose {
    match purpose {
        ImePurpose::Normal => ContentPurpose::Normal,
        ImePurpose::Phone => ContentPurpose::Phone,
        ImePurpose::Url => ContentPurpose::Url,
        ImePurpose::Email => ContentPurpose::Email,
        ImePurpose::Number => ContentPurpose::Number,
    }
}

//! Plain-text chat alongside the screen and local browser tabs.

use crate::home::Home;
use gpui_kit::{
  component::{
    button::Button,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex, ActiveTheme as _, Sizable as _,
  },
  *,
};
use std::collections::VecDeque;
use ws_link::MAX_CHAT;

/// The number of recent messages kept in memory for each session.
const HISTORY_LIMIT: usize = 100;

/// A small, session-owned message history.
#[derive(Default)]
pub(crate) struct History(VecDeque<(SharedString, SharedString)>);

/// Keep history bounded even when a session stays open for a long time.
impl History {
  /// Append a message and discard the oldest when the history is full.
  pub(crate) fn push(&mut self, sender: SharedString, text: SharedString) {
    if self.0.len() == HISTORY_LIMIT {
      self.0.pop_front();
    }
    self.0.push_back((sender, text));
  }
}

/// The input and its retained event handler.
pub(crate) struct Composer {
  input: Entity<InputState>,
  _submit: Subscription,
}

/// Connect the input to the same send operation as the button.
impl Composer {
  /// Create the composer without taking focus away from the current tab.
  pub(crate) fn new(window: &mut Window, cx: &mut Context<Home>) -> Self {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Write a message"));
    let submit = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
      if matches!(event, InputEvent::PressEnter { .. }) {
        this.send_chat(window, cx);
      }
    });
    Self { input, _submit: submit }
  }

  /// Keep drafts from carrying over to a different peer.
  pub(crate) fn clear(&self, window: &mut Window, cx: &mut Context<Home>) {
    self.input.update(cx, |input, cx| input.set_value("", window, cx));
  }
}

/// Chat alongside an approved viewing session or on the Mac sharing its screen.
impl Home {
  /// Send the current draft and keep it available to retry on failure.
  fn send_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some(viewing) = self.viewing.as_mut().filter(|viewing| viewing.approved()) else {
      return;
    };
    let draft = self.chat.input.read(cx).value();
    let text = draft.trim();
    if text.is_empty() {
      return;
    }
    if text.len() > MAX_CHAT {
      self.error = Some("This message is too long. Shorten it and try again.".into());
    } else {
      match viewing.viewer.send_chat(text.to_owned()) {
        Ok(()) => {
          viewing.messages.push("You".into(), text.to_owned().into());
          self.chat.clear(window, cx);
        }
        Err(error) => self.error = Some(format!("Could not send message: {error}").into()),
      }
    }
    cx.notify();
  }

  /// Draw the transcript beside the content so native browser views never cover it.
  pub(crate) fn chat_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
    let outgoing = self.viewing.as_ref().filter(|viewing| viewing.approved());
    let history = match (outgoing, self.sharing.as_ref()) {
      (Some(viewing), _) => &viewing.messages,
      (None, Some(sharing)) => &sharing.messages,
      (None, None) => return None,
    };
    let log = div().id("chat-messages").flex_1().min_h_0().overflow_y_scroll().child(v_flex().gap_3().children(history.0.iter().rev().map(
      |(sender, text)| {
        v_flex()
          .gap_1()
          .child(div().text_xs().text_color(cx.theme().muted_foreground).child(sender.clone()))
          .child(div().text_sm().child(text.clone()))
      },
    )));
    let composer = outgoing.map(|_| {
      h_flex()
        .gap_2()
        .child(div().flex_1().min_w_0().child(Input::new(&self.chat.input)))
        .child(Button::new("send-chat").small().label("Send").on_click(cx.listener(|this, _, window, cx| this.send_chat(window, cx))))
    });
    Some(
      v_flex()
        .w_64()
        .flex_none()
        .min_h_0()
        .gap_3()
        .p_3()
        .border_l_1()
        .border_color(cx.theme().border)
        .child(div().text_sm().child("Chat"))
        .child(log)
        .children(composer)
        .into_any_element(),
    )
  }
}

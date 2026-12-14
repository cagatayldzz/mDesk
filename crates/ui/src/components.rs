//! The pieces the pages share: bordered cards of rows.

use crate::theme::Colors;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
  component::{h_flex, label::Label, v_flex},
  *,
};

/// A name and what it means at the left, its control at the right.
pub(crate) fn row(title: impl Into<SharedString>, description: impl Into<SharedString>, control: impl IntoElement, palette: &Colors) -> Div {
  h_flex()
    .gap_6()
    .px_4()
    .py_3()
    .items_center()
    .justify_between()
    .child(
      v_flex()
        .gap_0p5()
        .flex_1()
        .min_w_0()
        .child(Label::new(title.into()).font_weight(FontWeight::MEDIUM))
        .child(Label::new(description.into()).text_sm().text_color(palette.text_secondary)),
    )
    .child(div().flex_none().child(control))
}

/// A row that only states a value.
pub(crate) fn plain_row(title: &'static str, value: impl IntoElement, palette: &Colors) -> Div {
  h_flex().gap_6().px_4().py_3().items_center().justify_between().child(Label::new(title).text_color(palette.text_secondary)).child(value)
}

/// Rows in one bordered box, separated by lines.
pub(crate) fn card(palette: &Colors, rows: Vec<Div>) -> Div {
  let last = rows.len().saturating_sub(1);
  v_flex()
    .w_full()
    .rounded_md()
    .border_1()
    .border_color(palette.border)
    .overflow_hidden()
    .children(rows.into_iter().enumerate().map(|(index, row)| row.when(index < last, |row| row.border_b_1().border_color(palette.border))))
}

/// The small heading over a card.
pub(crate) fn heading(text: &'static str, palette: &Colors) -> Div {
  div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(palette.text_secondary).child(text)
}

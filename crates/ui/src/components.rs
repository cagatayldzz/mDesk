//! The pieces the pages share: bordered cards of rows.

use crate::theme::Colors;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
  component::{h_flex, label::Label, tooltip::Tooltip, v_flex, Icon},
  *,
};

/// A square icon button of the left rail. The chosen one is filled; the others light up under the pointer.
pub(crate) fn rail_tab(
  id: impl Into<ElementId>,
  icon: &'static str,
  tooltip: impl Into<SharedString>,
  selected: bool,
  palette: &Colors,
  on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
  let (fill, hover) = (palette.chosen, palette.hover);
  let tooltip: SharedString = tooltip.into();
  div()
    .id(id)
    .size_9()
    .rounded_md()
    .flex()
    .flex_none()
    .items_center()
    .justify_center()
    .cursor_pointer()
    .text_color(if selected { palette.text } else { palette.text_secondary })
    .when(selected, |tab| tab.bg(fill))
    .when(!selected, |tab| tab.hover(move |tab| tab.bg(hover)))
    .child(Icon::empty().path(icon).size_5())
    .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
    .on_click(on_click)
}

/// The title of a page with the sentence that says what it is for.
pub(crate) fn page_header(title: impl Into<SharedString>, description: impl Into<SharedString>, palette: &Colors) -> Div {
  v_flex()
    .gap_1()
    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(title.into()))
    .child(Label::new(description.into()).text_sm().text_color(palette.text_secondary))
}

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

/// One tab of a strip: a mark, a name and, for the caller to add, a close button. The chosen tab is filled; the others light up under
/// the pointer.
pub(crate) fn tab_chip(
  id: impl Into<ElementId>,
  icon: &'static str,
  label: impl Into<SharedString>,
  selected: bool,
  palette: &Colors,
) -> Stateful<Div> {
  h_flex()
    .id(id)
    .gap_1p5()
    .px_2()
    .h_7()
    .items_center()
    .rounded_md()
    .cursor_pointer()
    .max_w_56()
    .text_sm()
    .when(selected, |chip| chip.bg(palette.chosen))
    .when(!selected, |chip| chip.text_color(palette.text_secondary).hover(|chip| chip.bg(palette.hover)))
    .child(Icon::empty().path(icon).size_4())
    .child(div().truncate().child(label.into()))
}

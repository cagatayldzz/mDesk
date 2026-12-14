//! The Settings view: the pages in a list on the left and the chosen page, as cards of rows, on the right.

use crate::{
  components::{card, heading, plain_row, row},
  home::Home,
  preferences::{Preferences, ThemeChoice},
  theme::{self, colors},
  updates::APP_VERSION,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
  component::{
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    h_flex,
    label::Label,
    switch::Switch,
    v_flex, Icon, Sizable as _,
  },
  *,
};

/// The pages of Settings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
  General,
  About,
}

/// What each page shows about itself.
impl Page {
  /// All pages in the order of the list.
  const ALL: [Self; 2] = [Self::General, Self::About];

  /// The name in the list and over the page.
  fn label(self) -> &'static str {
    match self {
      Self::General => "General",
      Self::About => "About",
    }
  }

  /// The icon in the list.
  fn icon(self) -> &'static str {
    match self {
      Self::General => "icons/sliders-horizontal.svg",
      Self::About => "icons/info.svg",
    }
  }

  /// The sentence under the title.
  fn description(self) -> String {
    match self {
      Self::General => "How the app looks and what it does when it opens.".into(),
      Self::About => format!("The version of {}, its updates and where it keeps its files.", ws_product::NAME),
    }
  }
}

/// The Settings view.
impl Home {
  /// Shows a page of Settings.
  pub(crate) fn open_settings(&mut self, page: Page, cx: &mut Context<Self>) {
    self.settings = Some(page);
    cx.notify();
  }

  /// Returns to the computers.
  pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
    self.settings = None;
    cx.notify();
  }

  /// Changes a choice and stores it. A failure to store is shown: the choice would be lost at the next launch.
  fn change(&mut self, change: impl FnOnce(&mut Preferences), cx: &mut Context<Self>) {
    change(&mut self.preferences);
    if let Err(error) = self.preferences.save(&self.data_dir) {
      self.error = Some(format!("Could not save the settings: {error}").into());
    }
    cx.notify();
  }

  /// The three appearances side by side.
  fn theme_control(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let current = self.preferences.theme;
    let palette = colors(cx);
    let options = [("System", ThemeChoice::System), ("Light", ThemeChoice::Light), ("Dark", ThemeChoice::Dark)];
    h_flex().gap_1().children(options.map(|(label, choice)| {
      Button::new(SharedString::from(format!("theme-{label}")))
        .label(label)
        .small()
        .when(current == choice, |button| {
          // The kit paints a custom button's own background faintly, so the fill is set apart.
          button
            .custom(
              ButtonCustomVariant::new(cx)
                .color(palette.accent)
                .foreground(palette.on_accent)
                .hover(palette.accent_hover)
                .active(palette.accent_hover),
            )
            .bg(palette.accent)
        })
        .when(current != choice, |button| button.outline())
        .on_click(cx.listener(move |this, _, window, cx| {
          this.change(|preferences| preferences.theme = choice, cx);
          theme::apply(choice, window, cx);
        }))
    }))
  }

  /// The General page.
  fn general(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let share = Switch::new("share-on-launch").checked(self.preferences.share_on_launch).on_click(cx.listener(|this, value: &bool, _, cx| {
      let value = *value;
      this.change(|preferences| preferences.share_on_launch = value, cx)
    }));
    card(
      &palette,
      vec![
        row("Theme", "System follows the macOS appearance.", self.theme_control(cx), &palette),
        row("Share when the app opens", "Switches sharing on at launch. You still allow every viewer by hand.", share, &palette),
      ],
    )
    .into_any_element()
  }

  /// The About page: the version and its updates.
  fn about(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let value = |text: String| div().max_w_80().truncate().text_color(palette.text_secondary).child(text);
    let check = Switch::new("check-updates").checked(self.preferences.check_updates).on_click(cx.listener(|this, value: &bool, _, cx| {
      let value = *value;
      this.change(|preferences| preferences.check_updates = value, cx)
    }));
    let releases = ws_updater::repository_slug().map(|slug| format!("https://github.com/{slug}/releases"));
    v_flex()
      .gap_4()
      .child(card(&palette, vec![div().px_4().py_3().child(self.update_panel(cx))]))
      .child(card(
        &palette,
        vec![row(
          "Check for updates on launch",
          "Asks GitHub for the latest release. Nothing about you or this Mac is sent, and nothing is downloaded until you choose to.",
          check,
          &palette,
        )],
      ))
      .child(card(
        &palette,
        vec![
          plain_row("Version", value(APP_VERSION.into()), &palette),
          plain_row("Data folder", value(self.data_dir.display().to_string()), &palette),
        ],
      ))
      .children(releases.map(|address| {
        card(
          &palette,
          vec![plain_row(
            "Releases",
            Button::new("link-releases").label("Open on GitHub").small().ghost().on_click(move |_, _, cx| cx.open_url(&address)),
            &palette,
          )],
        )
      }))
      .into_any_element()
  }

  /// One entry of the list on the left.
  fn settings_item(&self, page: Page, current: Page, cx: &mut Context<Self>) -> impl IntoElement {
    let palette = colors(cx);
    let chosen = page == current;
    h_flex()
      .id(SharedString::from(format!("settings-page-{}", page.label())))
      .gap_2()
      .mx_2()
      .px_2()
      .py_1p5()
      .items_center()
      .rounded_md()
      .cursor_pointer()
      .when(chosen, |row| row.bg(palette.chosen))
      .when(!chosen, |row| row.hover(|row| row.bg(palette.hover)))
      .child(Icon::empty().path(page.icon()).size_4().text_color(if chosen { palette.text } else { palette.text_secondary }))
      .child(Label::new(page.label()))
      .on_click(cx.listener(move |this, _, _, cx| this.open_settings(page, cx)))
  }

  /// The list of pages and the chosen one.
  pub(crate) fn settings_page(&self, page: Page, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let content = match page {
      Page::General => self.general(cx),
      Page::About => self.about(cx),
    };
    let menu = v_flex()
      .w_56()
      .flex_none()
      .gap_0p5()
      .py_3()
      .bg(palette.rail)
      .border_r_1()
      .border_color(palette.border)
      .child(
        div().px_2().pb_2().child(
          Button::new("settings-back")
            .ghost()
            .small()
            .icon(Icon::empty().path("icons/arrow-left.svg"))
            .label("Back")
            .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx))),
        ),
      )
      .child(div().px_4().pb_1().child(heading("SETTINGS", &palette)))
      .children(Page::ALL.map(|entry| self.settings_item(entry, page, cx)));
    let body = div().id("settings-body").flex_1().min_w_0().h_full().overflow_y_scroll().child(
      v_flex()
        .w_full()
        .gap_4()
        .px_8()
        .py_6()
        .child(
          v_flex()
            .gap_1()
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(page.label()))
            .child(Label::new(page.description()).text_sm().text_color(palette.text_secondary)),
        )
        .child(content),
    );
    h_flex().flex_1().min_h_0().items_stretch().child(menu).child(body).into_any_element()
  }
}

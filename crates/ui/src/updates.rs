//! The app's own updates: looking for a release, downloading it and restarting into it, and the panel that shows it.

use crate::{home::Home, theme::colors};
use futures::{channel::mpsc, StreamExt as _};
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
    scroll::ScrollableElement as _,
    spinner::Spinner,
    v_flex, ActiveTheme as _, Sizable as _,
  },
  *,
};
use std::{
  thread,
  time::{Duration, SystemTime},
};
use ws_updater::{Release, Stage, Staged};

/// The version of the running application.
pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Development builds never check for or install published releases.
pub(crate) const UPDATES_ENABLED: bool = !cfg!(debug_assertions);

/// How often a running app asks GitHub again, so that a release published while the app stays open is found without a restart.
const RECHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// How tall the release notes get before they scroll.
const NOTES_MAX_HEIGHT: Pixels = px(160.);

/// Where the update is.
pub(crate) enum AppUpdate {
  Idle,
  Checking,
  UpToDate,
  Available(Release),
  /// Downloading and verifying, with the step it is at.
  Working(Release, Stage),
  /// Verified; restarting installs it.
  Ready(Release, Staged),
  /// What went wrong, and the release to try again with.
  Failed(SharedString, Option<Release>),
}

/// What a background update task reports.
enum Message<T> {
  /// A step of preparing the update.
  Stage(Stage),
  /// The result; the last message.
  Done(T),
}

/// Network and disk work gets its own thread, so that a slow download never holds up other background work. Steps and the result come
/// back through one channel, in order.
fn in_background<T: Send + 'static>(work: impl FnOnce(&dyn Fn(Stage)) -> T + Send + 'static) -> mpsc::UnboundedReceiver<Message<T>> {
  let (sender, receiver) = mpsc::unbounded();
  thread::spawn(move || {
    let stages = sender.clone();
    let result = work(&|stage| {
      let _ = stages.unbounded_send(Message::Stage(stage));
    });
    let _ = sender.unbounded_send(Message::Done(result));
  });
  receiver
}

/// `just now`, `5 minutes ago` or `3 hours ago`, for the time of the last check.
fn ago(time: SystemTime) -> String {
  let seconds = time.elapsed().map_or(0, |elapsed| elapsed.as_secs());
  match seconds {
    0..=59 => "just now".to_string(),
    60..=3599 => format!("{} minutes ago", seconds / 60),
    _ => format!("{} hours ago", seconds / 3600),
  }
}

/// Updating the app.
impl Home {
  /// What restarting costs right now: shells end and sharing stops. The person is told before choosing it.
  fn restart_warning(&self) -> &'static str {
    if self.sharing.is_some() || self.viewing.is_some() || self.terminals.has_session() {
      "Restarting installs it and ends the open shells, sharing and connections."
    } else {
      "Restarting installs it."
    }
  }

  /// Looks for a newer release, on the person's request: the result is shown whatever it is.
  pub(crate) fn check_update(&mut self, cx: &mut Context<Self>) {
    self.look_for_update(false, cx);
  }

  /// Looks again every few hours while the app is open, when the person allows checks. A check that fails is not shown: nobody asked.
  pub(crate) fn watch_for_updates(&mut self, cx: &mut Context<Self>) {
    if !UPDATES_ENABLED {
      return;
    }
    self._rechecking = Some(cx.spawn(async move |this, cx| loop {
      cx.background_executor().timer(RECHECK_EVERY).await;
      let alive = this.update(cx, |this, cx| {
        if this.preferences.check_updates {
          this.look_for_update(true, cx);
        }
      });
      if alive.is_err() {
        break;
      }
    }));
  }

  /// The check itself. A quiet one leaves the state as it was when the lookup fails.
  fn look_for_update(&mut self, quiet: bool, cx: &mut Context<Self>) {
    if !UPDATES_ENABLED || matches!(self.update, AppUpdate::Checking | AppUpdate::Working(..) | AppUpdate::Ready(..)) {
      return;
    }
    let before = std::mem::replace(&mut self.update, AppUpdate::Checking);
    cx.notify();
    let mut found = in_background(|_| {
      // Leftovers of downloads that were never installed hold a whole copy of the app each.
      if let Ok(app) = ws_updater::current_app_bundle() {
        ws_updater::remove_stale_staging(&app, ws_updater::STALE_AFTER);
      }
      // A release that was installed before and did not start is not offered again.
      let failed = ws_updater::failed_version(&ws_updater::launch_marker());
      ws_updater::check(APP_VERSION).map(|found| found.filter(|release| failed.as_deref() != Some(release.version.as_str())))
    });
    self._updating = Some(cx.spawn(async move |this, cx| {
      while let Some(message) = found.next().await {
        let Message::Done(found) = message else { continue };
        let _ = this.update(cx, |this, cx| {
          this.update_checked = Some(SystemTime::now());
          this.update = match found {
            Ok(Some(release)) => AppUpdate::Available(release),
            Ok(None) => AppUpdate::UpToDate,
            // The earlier answer still stands when nobody was waiting for this one.
            Err(_) if quiet => before,
            Err(error) => AppUpdate::Failed(error.to_string().into(), None),
          };
          cx.notify();
        });
        break;
      }
    }));
  }

  /// Downloads and verifies the release that was found.
  pub(crate) fn download_update(&mut self, cx: &mut Context<Self>) {
    let release = match &self.update {
      AppUpdate::Available(release) | AppUpdate::Failed(_, Some(release)) => release.clone(),
      _ => return,
    };
    let current = match ws_updater::current_app_bundle() {
      Ok(current) => current,
      Err(error) => {
        self.update = AppUpdate::Failed(error.to_string().into(), Some(release));
        cx.notify();
        return;
      }
    };
    self.update = AppUpdate::Working(release.clone(), Stage::Downloading);
    cx.notify();
    let wanted = release.clone();
    let mut prepared = in_background(move |report| ws_updater::prepare(&wanted, &current, report));
    self._updating = Some(cx.spawn(async move |this, cx| {
      while let Some(message) = prepared.next().await {
        let alive = this.update(cx, |this, cx| {
          match message {
            Message::Stage(stage) => this.update = AppUpdate::Working(release.clone(), stage),
            Message::Done(Ok(staged)) => this.update = AppUpdate::Ready(release.clone(), staged),
            Message::Done(Err(error)) => this.update = AppUpdate::Failed(error.to_string().into(), Some(release.clone())),
          }
          cx.notify();
        });
        if alive.is_err() {
          break;
        }
      }
    }));
  }

  /// Hands the verified app to the installer and quits.
  pub(crate) fn restart_to_update(&mut self, cx: &mut Context<Self>) {
    let AppUpdate::Ready(release, staged) = &self.update else {
      return;
    };
    let installed = ws_updater::current_app_bundle().and_then(|current| ws_updater::install(staged, &current, &ws_updater::launch_marker()));
    match installed {
      Ok(()) => {
        // A deliberate restart is not a failed launch.
        ws_updater::finish_launch();
        cx.quit();
      }
      Err(error) => {
        ws_updater::discard(staged);
        self.update = AppUpdate::Failed(error.to_string().into(), Some(release.clone()));
        cx.notify();
      }
    }
  }

  /// The state of the update with what can be done about it.
  pub(crate) fn update_panel(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let muted = cx.theme().muted_foreground;
    let caption = |text: String| Label::new(text).text_sm().text_color(muted);
    let title = |text: String| Label::new(text).font_weight(FontWeight::SEMIBOLD);
    let line = || h_flex().gap_3().items_center().flex_wrap();
    if !UPDATES_ENABLED {
      return caption("Updates are available in release builds, not in development builds.".into()).into_any_element();
    }
    let check = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
      Button::new(id).label(label).small().outline().on_click(cx.listener(|this, _, _, cx| this.check_update(cx)))
    };
    let download = |label: &'static str, cx: &mut Context<Self>| {
      Button::new("download-update").label(label).small().primary().on_click(cx.listener(|this, _, _, cx| this.download_update(cx)))
    };
    match &self.update {
      AppUpdate::Idle => {
        line().child(caption(format!("Version {APP_VERSION}."))).child(check("check-update", "Check for updates", cx)).into_any_element()
      }
      AppUpdate::Checking => line().child(Spinner::new().small()).child("Checking for updates…").into_any_element(),
      AppUpdate::UpToDate => line()
        .child(title(format!("{} is up to date", ws_product::NAME)))
        .child(caption(match self.update_checked {
          Some(time) => format!("Version {APP_VERSION}, checked {}.", ago(time)),
          None => format!("Version {APP_VERSION}."),
        }))
        .child(check("check-update", "Check again", cx))
        .into_any_element(),
      AppUpdate::Available(release) => {
        let notes = release.plain_notes();
        let page = release.page_url.clone();
        v_flex()
          .gap_2()
          .child(
            line()
              .child(title(format!("{} {} is available", ws_product::NAME, release.version)))
              .child(caption(format!("You have {APP_VERSION}.")))
              .children(
                (!page.is_empty())
                  .then(|| Button::new("release-page").ghost().small().label("View on GitHub").on_click(move |_, _, cx| cx.open_url(&page))),
              )
              .child(download("Download & Install", cx)),
          )
          // Long notes scroll inside their own box instead of pushing the page down.
          .children((!notes.is_empty()).then(|| {
            v_flex()
              .id("release-notes")
              .max_h(NOTES_MAX_HEIGHT)
              .overflow_y_scrollbar()
              .p_2()
              .rounded_md()
              .bg(palette.surface_alt)
              .child(Label::new(notes).text_sm())
          }))
          .into_any_element()
      }
      AppUpdate::Working(release, stage) => line()
        .child(Spinner::new().small())
        .child(match stage {
          Stage::Downloading => format!("Downloading {} {}…", ws_product::NAME, release.version),
          Stage::Verifying => "Verifying the download…".to_string(),
        })
        .into_any_element(),
      AppUpdate::Ready(release, _) => line()
        .child(title(format!("{} {} is ready", ws_product::NAME, release.version)))
        .child(caption(format!("Verified: checksum, code signature and developer. {}", self.restart_warning())))
        .child(
          Button::new("restart-update")
            .label("Restart to Update")
            .small()
            .primary()
            .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx))),
        )
        .into_any_element(),
      AppUpdate::Failed(message, release) => v_flex()
        .gap_2()
        .child(Label::new(message.clone()).text_color(cx.theme().danger))
        .child(line().child(match release {
          Some(_) => download("Try again", cx),
          None => check("check-update", "Try again", cx),
        }))
        .into_any_element(),
    }
  }
}

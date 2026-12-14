//! The app's own updates: looking for a release, downloading it and restarting into it, and the panel that shows it.

use crate::home::Home;
use futures::channel::oneshot;
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
    spinner::Spinner,
    v_flex, ActiveTheme as _, Sizable as _,
  },
  *,
};
use std::thread;
use ws_updater::{Release, Staged};

/// The version of the running application.
pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Development builds never check for or install published releases.
pub(crate) const UPDATES_ENABLED: bool = !cfg!(debug_assertions);

/// Where the update is.
pub(crate) enum AppUpdate {
  Idle,
  Checking,
  UpToDate,
  Available(Release),
  /// Downloading and verifying.
  Working(Release),
  /// Verified; restarting installs it.
  Ready(Release, Staged),
  /// What went wrong, and the release to try again with.
  Failed(SharedString, Option<Release>),
}

/// Network and disk work gets its own thread, so that a slow download never holds up other background work.
fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> oneshot::Receiver<T> {
  let (sender, receiver) = oneshot::channel();
  thread::spawn(move || {
    let _ = sender.send(work());
  });
  receiver
}

/// Updating the app.
impl Home {
  /// Looks for a newer release.
  pub(crate) fn check_update(&mut self, cx: &mut Context<Self>) {
    if !UPDATES_ENABLED || matches!(self.update, AppUpdate::Checking | AppUpdate::Working(_) | AppUpdate::Ready(..)) {
      return;
    }
    self.update = AppUpdate::Checking;
    cx.notify();
    let found = in_background(|| {
      // Leftovers of downloads that were never installed hold a whole copy of the app each.
      if let Ok(app) = ws_updater::current_app_bundle() {
        ws_updater::remove_stale_staging(&app, ws_updater::STALE_AFTER);
      }
      // A release that was installed before and did not start is not offered again.
      let failed = ws_updater::failed_version(&ws_updater::launch_marker());
      ws_updater::check(APP_VERSION).map(|found| found.filter(|release| failed.as_deref() != Some(release.version.as_str())))
    });
    self._updating = Some(cx.spawn(async move |this, cx| {
      let Ok(found) = found.await else { return };
      let _ = this.update(cx, |this, cx| {
        this.update = match found {
          Ok(Some(release)) => AppUpdate::Available(release),
          Ok(None) => AppUpdate::UpToDate,
          Err(error) => AppUpdate::Failed(error.to_string().into(), None),
        };
        cx.notify();
      });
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
    self.update = AppUpdate::Working(release.clone());
    cx.notify();
    let wanted = release.clone();
    let prepared = in_background(move || ws_updater::prepare(&wanted, &current, |_| {}));
    self._updating = Some(cx.spawn(async move |this, cx| {
      let Ok(prepared) = prepared.await else { return };
      let _ = this.update(cx, |this, cx| {
        this.update = match prepared {
          Ok(staged) => AppUpdate::Ready(release, staged),
          Err(error) => AppUpdate::Failed(error.to_string().into(), Some(release)),
        };
        cx.notify();
      });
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
        .child(caption(format!("Version {APP_VERSION}.")))
        .child(check("check-update", "Check again", cx))
        .into_any_element(),
      AppUpdate::Available(release) => {
        let notes = release.plain_notes();
        v_flex()
          .gap_2()
          .child(
            line()
              .child(title(format!("{} {} is available", ws_product::NAME, release.version)))
              .child(caption(format!("You have {APP_VERSION}.")))
              .child(download("Download & Install", cx)),
          )
          .children((!notes.is_empty()).then(|| Label::new(notes).text_sm()))
          .into_any_element()
      }
      AppUpdate::Working(release) => {
        line().child(Spinner::new().small()).child(format!("Downloading and verifying {} {}…", ws_product::NAME, release.version)).into_any_element()
      }
      AppUpdate::Ready(release, _) => line()
        .child(title(format!("{} {} is ready", ws_product::NAME, release.version)))
        .child(caption("Verified: checksum, code signature and developer. Restarting installs it.".into()))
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

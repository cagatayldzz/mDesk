//! The browser surfaces: tabs next to the other screen, each a web view of this Mac with an address bar.

use crate::{
  components::{rail_tab, tab_chip},
  home::Home,
  theme::colors,
};
use futures::{channel::mpsc, StreamExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex, Disableable as _, Icon, Sizable as _,
  },
  *,
};
use std::{cell::Cell, rc::Rc};
use wry::{dpi, PageLoadEvent, Rect, WebView, WebViewBuilder};

/// Where the person searches when the address bar holds words instead of an address.
const SEARCH_URL: &str = "https://duckduckgo.com/?q=";

/// The tab of a viewing session that is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
  /// The other computer's screen.
  Screen,
  /// A browser surface, by its id.
  Browser(u64),
}

/// Tabs that belong to one local screen-sharing workspace.
pub(crate) struct Workspace {
  pub(crate) tab: Tab,
  surfaces: Vec<Surface>,
}

/// Starting on the screen tab.
impl Default for Workspace {
  fn default() -> Self {
    Self { tab: Tab::Screen, surfaces: Vec::new() }
  }
}

/// What a web view reports back to the window.
pub(crate) enum WebEvent {
  /// The page's title changed.
  Title(u64, String),
  /// The page's address changed.
  Address(u64, String),
}

/// The channel and task through which web views report back; the views live on the interface thread but call from their own callbacks.
pub(crate) struct Browsers {
  /// Cloned into every web view's callbacks.
  events: mpsc::UnboundedSender<WebEvent>,
  /// The next surface id.
  next_id: u64,
  /// Follows what the views report.
  _task: Task<()>,
  /// Keeps the native views in step with what the window shows, after every change of the window.
  _sync: Subscription,
}

/// One browser tab.
pub(crate) struct Surface {
  /// Stable identity of the tab.
  id: u64,
  /// The page title, or "New tab" before a page is open.
  title: SharedString,
  /// The address bar.
  address: Entity<InputState>,
  /// The native view; created when the first address is opened, so that an empty tab costs nothing.
  view: Option<Rc<WebView>>,
  /// Where the page area was last painted, in window coordinates, shared with the paint pass.
  bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
  /// Whether the native view is showing now, to skip repeated calls.
  shown: Cell<bool>,
  /// The Enter key in the address bar.
  _submit: Subscription,
}

/// Turn what was typed into an address the web view may load: a web address as it is, a bare host name with `https://`, anything else
/// as a search. Other schemes (`file:`, `javascript:`) are refused.
pub fn normalize_address(input: &str) -> Option<String> {
  let text = input.trim();
  if text.is_empty() {
    return None;
  }
  let lower = text.to_ascii_lowercase();
  if lower.starts_with("http://") || lower.starts_with("https://") {
    return (!text.contains(char::is_whitespace)).then(|| text.to_string());
  }
  // Any other scheme is not a page the browser opens.
  if lower.contains("://") || lower.starts_with("javascript:") || lower.starts_with("data:") || lower.starts_with("file:") {
    return None;
  }
  let host_like = !text.contains(char::is_whitespace) && (text.contains('.') || lower.starts_with("localhost"));
  if host_like {
    return Some(format!("https://{text}"));
  }
  // Percent-encode the words so that they stay one query value.
  let encoded: String = text
    .bytes()
    .map(|byte| if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") })
    .collect();
  Some(format!("{SEARCH_URL}{encoded}"))
}

/// Whether a web view may go to this address by itself, such as by following a link.
fn allowed(url: &str) -> bool {
  let lower = url.to_ascii_lowercase();
  lower.starts_with("https://") || lower.starts_with("http://") || lower == "about:blank"
}

/// The web view's rectangle for a region of the window.
fn rect(bounds: Bounds<Pixels>) -> Rect {
  Rect {
    position: dpi::LogicalPosition::new(f64::from(f32::from(bounds.origin.x)), f64::from(f32::from(bounds.origin.y))).into(),
    size: dpi::LogicalSize::new(f64::from(f32::from(bounds.size.width)), f64::from(f32::from(bounds.size.height))).into(),
  }
}

/// Creating the browser state of the window.
impl Browsers {
  /// The channel is read for as long as the window lives.
  pub(crate) fn new(window: &mut Window, cx: &mut Context<Home>) -> Self {
    let (events, mut incoming) = mpsc::unbounded();
    let task = cx.spawn_in(window, async move |this, cx| {
      while let Some(event) = incoming.next().await {
        let updated = this.update_in(cx, |this, window, cx| this.web_event(event, window, cx));
        if updated.is_err() {
          break;
        }
      }
    });
    // Showing and hiding the native views is not part of drawing; it follows every change of the window.
    let me = cx.entity();
    let sync = cx.observe(&me, |this, _, _| this.sync_web_views());
    Self { events, next_id: 1, _task: task, _sync: sync }
  }
}

/// Local browser tabs on either side of a screen-sharing session.
impl Home {
  /// Select the local browser workspace for the current role.
  fn browser_workspace(&self) -> &Workspace {
    self.viewing.as_ref().map_or(&self.local_browser, |viewing| &viewing.browser)
  }

  /// Modify the active workspace without mixing tabs from different roles.
  fn browser_workspace_mut(&mut self) -> &mut Workspace {
    self.viewing.as_mut().map_or(&mut self.local_browser, |viewing| &mut viewing.browser)
  }

  /// Opens an empty browser tab and puts the cursor in its address bar.
  pub(crate) fn add_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let id = self.browsers.next_id;
    let address = cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter URL"));
    let submit = cx.subscribe_in(&address, window, move |this, input, event: &InputEvent, window, cx| {
      if matches!(event, InputEvent::PressEnter { .. }) {
        let text = input.read(cx).value();
        this.open_address(id, &text, window, cx);
      }
    });
    self.browsers.next_id += 1;
    address.update(cx, |input, cx| input.focus(window, cx));
    let viewing = self.browser_workspace_mut();
    viewing.surfaces.push(Surface {
      id,
      title: "New tab".into(),
      address,
      view: None,
      bounds: Rc::new(Cell::new(None)),
      shown: Cell::new(false),
      _submit: submit,
    });
    viewing.tab = Tab::Browser(id);
    cx.notify();
  }

  /// Closes a browser tab; its native view goes with it.
  pub(crate) fn close_browser(&mut self, id: u64, cx: &mut Context<Self>) {
    let viewing = self.browser_workspace_mut();
    viewing.surfaces.retain(|surface| surface.id != id);
    if viewing.tab == Tab::Browser(id) {
      viewing.tab = Tab::Screen;
    }
    cx.notify();
  }

  /// Goes to what was typed. The first address creates the native view.
  fn open_address(&mut self, id: u64, text: &str, window: &mut Window, cx: &mut Context<Self>) {
    let Some(url) = normalize_address(text) else {
      self.error = Some("That is not an address the browser can open. Use a web address or words to search for.".into());
      cx.notify();
      return;
    };
    let events = self.browsers.events.clone();
    let Some(surface) = self.browser_workspace_mut().surfaces.iter_mut().find(|surface| surface.id == id) else {
      return;
    };
    // A page that is already open is steered; no second view is made.
    if let Some(view) = &surface.view {
      if let Err(error) = view.load_url(&url) {
        self.error = Some(format!("Could not open the page: {error}").into());
      }
      cx.notify();
      return;
    }
    let area = surface.bounds.get().unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(800.), px(500.))));
    let (titles, addresses) = (events.clone(), events);
    let built = WebViewBuilder::new()
      .with_bounds(rect(area))
      .with_url(url)
      // Links may only lead to web pages; the paint pass keeps the view over its area.
      .with_navigation_handler(|target| allowed(&target))
      .with_document_title_changed_handler(move |title| {
        let _ = titles.unbounded_send(WebEvent::Title(id, title));
      })
      .with_on_page_load_handler(move |event, address| {
        if matches!(event, PageLoadEvent::Started | PageLoadEvent::Finished) {
          let _ = addresses.unbounded_send(WebEvent::Address(id, address));
        }
      })
      .build_as_child(&*window);
    match built {
      Ok(view) => surface.view = Some(Rc::new(view)),
      Err(error) => self.error = Some(format!("Could not start the browser: {error}").into()),
    }
    cx.notify();
  }

  /// Applies what a page reported to its tab.
  fn web_event(&mut self, event: WebEvent, window: &mut Window, cx: &mut Context<Self>) {
    // Hidden tabs can still finish loading. Route their events by stable identity.
    let mut surfaces = self.local_browser.surfaces.iter_mut().chain(self.viewing.iter_mut().flat_map(|viewing| &mut viewing.browser.surfaces));
    match event {
      WebEvent::Title(id, title) => {
        if let Some(surface) = surfaces.find(|surface| surface.id == id) {
          surface.title = if title.is_empty() { "New tab".into() } else { title.into() };
        }
      }
      WebEvent::Address(id, address) => {
        if let Some(surface) = surfaces.find(|surface| surface.id == id) {
          // The bar follows the page, unless the person is typing in it.
          let input = surface.address.clone();
          if !input.read(cx).focus_handle(cx).is_focused(window) && allowed(&address) && address != "about:blank" {
            input.update(cx, |input, cx| input.set_value(address, window, cx));
          }
        }
      }
    }
    cx.notify();
  }

  /// Shows the native view of the tab that is on screen and hides all others, such as while Settings or the Terminal covers the window.
  pub(crate) fn sync_web_views(&self) {
    let active = self.browser_workspace();
    let showing = self.settings.is_none() && self.area == crate::home::Area::ScreenSharing;
    // Native views from the inactive role must also be hidden.
    for surface in self.local_browser.surfaces.iter().chain(self.viewing.iter().flat_map(|viewing| &viewing.browser.surfaces)) {
      let visible = showing && (self.viewing.is_some() || self.sharing.is_some()) && active.tab == Tab::Browser(surface.id);
      if let Some(view) = surface.view.as_ref().filter(|_| surface.shown.get() != visible) {
        let _ = view.set_visible(visible);
        surface.shown.set(visible);
      }
    }
  }

  /// The tab strip of a viewing session: the other screen, the browser tabs and the button that adds one.
  pub(crate) fn tab_strip(&self, name: SharedString, cx: &mut Context<Self>) -> impl IntoElement {
    let palette = colors(cx);
    let viewing = self.browser_workspace();
    let chip = |id: SharedString, icon: &'static str, label: SharedString, selected: bool| tab_chip(id, icon, label, selected, &palette);
    h_flex()
      .flex_1()
      .min_w_0()
      .gap_1()
      .items_center()
      .child(chip("tab-screen".into(), "icons/monitor.svg", name, viewing.tab == Tab::Screen).on_click(cx.listener(|this, _, _, cx| {
        this.browser_workspace_mut().tab = Tab::Screen;
        cx.notify();
      })))
      .children(viewing.surfaces.iter().map(|surface| {
        let id = surface.id;
        chip(format!("tab-browser-{id}").into(), "icons/globe.svg", surface.title.clone(), viewing.tab == Tab::Browser(id))
          .on_click(cx.listener(move |this, _, _, cx| {
            this.browser_workspace_mut().tab = Tab::Browser(id);
            cx.notify();
          }))
          .child(
            Button::new(SharedString::from(format!("close-browser-{id}")))
              .ghost()
              .xsmall()
              .icon(Icon::empty().path("icons/x.svg"))
              .tooltip("Close tab")
              .on_click(cx.listener(move |this, _, _, cx| this.close_browser(id, cx))),
          )
      }))
      .child(rail_tab(
        "add-surface",
        "icons/plus.svg",
        "Add browser tab",
        false,
        &palette,
        cx.listener(|this, _, window, cx| this.add_browser(window, cx)),
      ))
  }

  /// The host can browse locally while keeping sharing controls on the screen tab.
  pub(crate) fn sharing_page(&self, cx: &mut Context<Self>) -> AnyElement {
    let content = match self.local_browser.tab {
      Tab::Screen => self.start_page(cx),
      Tab::Browser(id) => self.browser_page(id, cx),
    };
    let strip = h_flex().flex_none().px_3().py_1p5().border_b_1().border_color(colors(cx).border).child(self.tab_strip("This screen".into(), cx));
    v_flex().flex_1().min_h_0().child(strip).child(content).into_any_element()
  }

  /// The page of a browser tab: the toolbar and, under it, the area the native view is kept over.
  pub(crate) fn browser_page(&self, id: u64, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let Some(surface) = self.browser_workspace().surfaces.iter().find(|surface| surface.id == id) else {
      return div().into_any_element();
    };
    // Back, forward and reload are scripts of the page's own history.
    let script = |button: &'static str, icon: &'static str, tooltip: &'static str, js: &'static str| {
      let view = surface.view.clone();
      Button::new(button).ghost().small().icon(Icon::empty().path(icon)).tooltip(tooltip).disabled(view.is_none()).on_click(move |_, _, _| {
        if let Some(view) = &view {
          let _ = view.evaluate_script(js);
        }
      })
    };
    let toolbar = h_flex()
      .flex_none()
      .gap_1()
      .px_3()
      .py_2()
      .items_center()
      .border_b_1()
      .border_color(palette.border)
      .child(script("browser-back", "icons/arrow-left.svg", "Back", "history.back()"))
      .child(script("browser-forward", "icons/arrow-right.svg", "Forward", "history.forward()"))
      .child(script("browser-reload", "icons/rotate-cw.svg", "Reload", "location.reload()"))
      .child(div().flex_1().child(Input::new(&surface.address)));
    // The paint pass hands the area to the native view, which sits over the window and so cannot be a child element.
    let (bounds, view) = (surface.bounds.clone(), surface.view.clone());
    let area = div()
      .flex_1()
      .min_h_0()
      .relative()
      .when(surface.view.is_none(), |area| {
        area.child(
          Empty::new().size_full().header(
            EmptyHeader::new()
              .title(EmptyTitle::new().child("Open a page"))
              .description(EmptyDescription::new().child("Type a web address or words to search for, then press Enter.")),
          ),
        )
      })
      .child(
        canvas(
          move |area, _, _| {
            if bounds.get() != Some(area) {
              bounds.set(Some(area));
              if let Some(view) = &view {
                let _ = view.set_bounds(rect(area));
              }
            }
          },
          |_, _, _, _| {},
        )
        .absolute()
        .size_full(),
      );
    v_flex().flex_1().min_h_0().child(toolbar).child(area).into_any_element()
  }
}

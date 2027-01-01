//! An optional, edge-sized composition target, independent of the bar and its pill.
mod island;
use crate::app::App;
use crate::state::{Act, State};
use crate::ui::g;
use crate::uia::Ask;
use crate::views::{bar, topic, widgets};
use crate::win::{self, Button, Ev, Touch};
use smooth_compose::{Align, Gfx, Glass, Layer, Painter, Shape, TextStyle};
use smooth_core::addons::Tab;
use smooth_core::color::Palette;
use smooth_core::config::Edge;
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::tr;
use smooth_core::wheel::Steps;
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::media::Cmd;
use smooth_platform::{util, wins};
use std::rc::Rc;
use std::time::Instant;
use windows::core::{Interface, Result};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::Vector3;

#[derive(PartialEq)]
struct Card {
    tab: Tab,
    id: String,
    name: String,
    summary: String,
    detail: String,
    percent: Option<u8>,
}

fn provider(st: &State, id: &str) -> Option<Card> {
    let (manifest, widget) = st.catalog.items.get(id)?;
    let (mut summary, detail) = st.provider_text(id, widget.as_ref());
    let percent = widget.as_ref().and_then(|w| w.percent);
    if let Some(p) = percent {
        summary.push_str(&format!(" · {}", smooth_core::i18n::percent(p)));
    }
    Some(Card { tab: Tab::Widgets, id: id.into(), name: manifest.name().into(), summary, detail, percent })
}

fn cards(st: &State) -> Vec<Card> {
    let Some((m, p)) = st.catalog.island(&st.addons) else { return Vec::new() };
    let mut list = vec![Card { tab: Tab::Clock, id: "builtin:clock".into(), name: tr("Clock").into(), summary: st.clock(minutes(st.now)), detail: st.long_date(Date::of(st.now)), percent: None }];
    let track = st.track.as_ref();
    list.push(Card {
        tab: Tab::Music,
        id: "builtin:music".into(),
        name: tr("Music").into(),
        summary: track.map_or_else(|| tr("Nothing is playing").into(), |t| t.title.clone()),
        detail: track.map_or_else(String::new, |t| t.artist.clone()),
        percent: None,
    });
    if let Some(w) = &st.weather {
        list.push(Card { tab: Tab::Weather, id: "builtin:weather".into(), name: tr("Weather").into(), summary: bar::degrees(st, w.temp), detail: widgets::sky_name(w.sky).into(), percent: None });
    }
    for (id, (manifest, _)) in &st.catalog.items {
        if manifest.provides_card() && st.addons.items.get(id).is_some_and(|p| p.enabled) {
            list.extend(provider(st, id));
        }
    }
    island::compose(st, &mut list, &m.island, p);
    list
}

fn visual_bounds((x, y, w, h): (i32, i32, i32, i32), screen: (i32, i32), pad: i32, floating: bool) -> (i32, i32, i32, i32) {
    let left = (x - pad).max(0);
    // An attached notch has a square top, made by clipping the top of the glass.
    let top = if floating { (y - pad).max(0) } else { y };
    (left, top, (x + w + pad).min(screen.0) - left, (y + h + pad).min(screen.1) - top)
}

fn card_palette(st: &State, id: &str) -> Palette {
    let profile = st.catalog.island(&st.addons);
    let provider = st.catalog.items.get(id).and_then(|(m, _)| st.addons.items.get(id).map(|p| (m, p)));
    provider.or(profile).map_or(st.pal, |(m, p)| m.palette(st.pal, p.custom_style))
}

pub struct Notch {
    pub input: isize,
    show: isize,
    _target: DesktopWindowTarget,
    layer: Layer,
    glass: Glass,
    styled: Option<Palette>,
    pub bounds: (i32, i32, i32, i32),
    expanded: bool,
    mode: island::Mode,
    hovering: bool,
    pinned: bool,
    controls: Vec<(String, Act)>,
    pub command: Option<Act>,
    swipe: Option<(i32, i32)>,
    steps: Steps,
    index: usize,
    list: Vec<Card>,
    painted: Option<(usize, bool, Palette, f32)>,
}

impl Drop for Notch {
    fn drop(&mut self) {
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

impl Notch {
    fn new(gfx: &Rc<Gfx>, mode: island::Mode) -> Result<Self> {
        let layer = gfx.layer()?;
        let glass = Glass::new(gfx, (1.0, 1.0))?;
        glass.set_anchor(0.5, 0.0)?;
        glass.content.Children()?.InsertAtTop(&layer.visual)?;
        glass.show()?;
        let (show, input) = win::pair(0, 0, 1, 1)?;
        let target = (|| {
            let t = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(util::hwnd(show), false)? };
            t.SetRoot(&glass.root)?;
            Ok::<_, windows::core::Error>(t)
        })()
        .inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })?;
        Ok(Self {
            show,
            input,
            layer,
            glass,
            styled: None,
            _target: target,
            bounds: (0, 0, 0, 0),
            expanded: false,
            mode,
            hovering: false,
            pinned: false,
            controls: vec![],
            command: None,
            swipe: None,
            steps: Steps::default(),
            index: 0,
            list: vec![],
            painted: None,
        })
    }

    pub fn metering(&self) -> bool {
        self.bounds.2 > 0 && matches!(self.list[self.index].tab, Tab::System | Tab::Network)
    }
    pub fn playing(&self) -> bool {
        self.bounds.2 > 0 && self.expanded && self.list[self.index].tab == Tab::Music
    }
    fn turn(&mut self, step: i32) {
        self.index = (self.index as i32 + step).rem_euclid(self.list.len() as i32) as usize;
    }

    pub fn buttons(&self) -> Vec<(String, Rect)> {
        let (_, _, w, h) = self.bounds;
        let (w, h) = (w as f32, h as f32);
        let card = &self.list[self.index];
        let label = format!("{} · {} {}", card.name, card.summary, if self.expanded { &card.detail } else { "" });
        let mut buttons = vec![(label, rect(0.0, 0.0, w, h))];
        if self.expanded {
            buttons[0].1.w = w * 0.90;
            for i in island::dots(self.index, self.list.len()) {
                buttons.push((self.list[i].name.clone(), island::dot_rect(w, h, self.index, self.list.len(), i)));
            }
            for (i, (name, _)) in self.controls.iter().enumerate() {
                let area = if card.tab == Tab::Music { island::key_rect } else { island::action_rect };
                buttons.push((name.clone(), area(w, h, i, self.controls.len())));
            }
            if !self.controls.is_empty() {
                buttons[0].1.h = h * 0.55;
            }
        }
        buttons
    }

    fn press(&mut self, button: usize) {
        match button {
            0 => {
                if self.mode.hover && self.hovering {
                    self.pinned = !self.pinned;
                    self.expanded = self.pinned;
                } else {
                    self.expanded = !self.expanded;
                    self.pinned = self.expanded;
                }
                self.painted = None;
            }
            i if self.expanded => {
                let dots = island::dots(self.index, self.list.len());
                if i <= dots.len() {
                    self.index = dots.start + i - 1;
                } else {
                    self.command = self.controls.get(i - 1 - dots.len()).map(|key| key.1.clone());
                }
            }
            _ => {}
        }
    }

    pub fn input(&mut self, event: &Ev) -> bool {
        if self.bounds.2 == 0 {
            return false;
        }
        let click = |x, y| {
            let (dx, dy) = ((x - self.bounds.0) as f32, (y - self.bounds.1) as f32);
            self.buttons().iter().position(|(_, r)| r.contains(dx, dy))
        };
        match *event {
            Ev::Move(h, ..) if h == self.input => {
                if self.hovering {
                    return false;
                }
                self.hovering = true;
                self.expanded |= self.mode.hover;
            }
            Ev::Leave(h) if h == self.input => {
                self.hovering = false;
                if self.mode.hover && !self.pinned {
                    self.expanded = false;
                }
            }
            Ev::Wheel(h, d, ..) if h == self.input => {
                let step = self.steps.turn(d.delta, d.fine, Instant::now());
                self.turn(-step);
            }
            Ev::Release(h, Button::Left, x, y) if h == self.input => {
                if let Some(i) = click(x, y) {
                    self.press(i);
                }
            }
            Ev::Touch(h, Touch::Down, x, y) if h == self.input => self.swipe = Some((x, y)),
            Ev::Touch(h, Touch::Lost, ..) if h == self.input => self.swipe = None,
            Ev::Touch(h, Touch::Up, x, y) if h == self.input => {
                let (sx, sy) = self.swipe.unwrap_or((x, y));
                let (dx, dy) = (x - sx, y - sy);
                if dy.abs() > dx.abs() && dy.abs() > 24 {
                    self.turn(-dy.signum());
                } else if dx.abs() > self.bounds.2 / 8 {
                    self.turn(-dx.signum());
                } else if let Some(i) = click(x, y) {
                    self.press(i);
                }
                self.swipe = None;
            }
            Ev::Ask(h, id, Ask::Press) if h == self.input && id > 0 => self.press(id - 1),
            Ev::Ask(h, _, Ask::Focus) if h == self.input => win::focus(h),
            Ev::Key(key) if wins::foreground() == self.input => match VIRTUAL_KEY(key) {
                VK_LEFT | VK_UP => self.turn(-1),
                VK_RIGHT | VK_DOWN => self.turn(1),
                VK_ESCAPE => {
                    self.expanded = false;
                    self.pinned = false;
                }
                VK_RETURN | VK_SPACE => self.press(0),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    fn refresh(&mut self, st: &State, s: &crate::overlay::Overlay, dirty: u32, motion: Motion, id: &str, occupied: &[(i32, i32, i32, i32, i32)]) -> Result<()> {
        let m = &s.m;
        let Some(mode) = window_mode(st, id) else { return Ok(()) };
        if self.mode != mode {
            self.mode = mode;
            self.expanded = false;
            self.pinned = false;
            self.hovering = false;
            self.painted = None;
        }
        let was = self.painted;
        let meters = self.metering() && dirty & topic::STATS != 0;
        if meters || dirty & topic::WEATHER != 0 {
            self.painted = None;
        }
        if self.list.is_empty() || meters || dirty & (topic::CLOCK | topic::MEDIA | topic::VIEW | topic::WEATHER | topic::AGENDA | topic::POWER | topic::NOTES) != 0 {
            let list = if id.is_empty() { cards(st) } else { provider(st, id).into_iter().collect() };
            if list != self.list {
                self.index = self.list.get(self.index).and_then(|active| list.iter().position(|c| c.id == active.id)).unwrap_or_default();
                self.list = list;
                self.painted = None;
            }
        }
        if mode.auto && !self.expanded && !self.hovering {
            self.index = island::activity(&self.list, st.track.as_ref().is_some_and(|t| t.playing));
        }
        if self.expanded && self.list[self.index].tab == Tab::Music {
            self.controls = island::controls(st).into_iter().map(|(cmd, label, _)| (label.into(), Act::Media(cmd))).collect();
            if dirty & topic::MEDIA != 0 {
                self.painted = None;
            }
        } else if self.expanded && self.list[self.index].tab == Tab::Widgets {
            let controls = st.window_buttons(&self.list[self.index].id);
            if !self.controls.iter().map(|c| &c.0).eq(controls.iter().map(|c| &c.0)) {
                self.painted = None;
            }
            self.controls = controls;
        } else {
            self.controls.clear();
        }
        let pal = card_palette(st, &self.list[self.index].id);
        let restyle = self.styled != Some(pal) || dirty == topic::ALL;
        if restyle {
            self.glass.resize_overlay(m.w as f32, m.h as f32)?;
            self.glass.style(&s.style, &pal)?;
            self.styled = Some(pal);
        }
        let floating = mode.floating;
        let size = island::size(self.expanded);
        let scale = s.scale.min(m.w as f32 / size.0);
        let (w, h) = ((size.0 * scale).ceil() as i32, (size.1 * scale).ceil() as i32);
        let gap = (4.0 * s.scale).ceil() as i32;
        let top = if s.edge == Edge::Top { (crate::layout::strip(st) * s.scale).ceil() as i32 + gap } else { 0 };
        let top = top + if floating { gap * 2 } else { 0 };
        let Some((x, y)) = smooth_core::layout::notch_position((m.w, m.h), (w, h), top, gap, occupied) else {
            if self.bounds.2 > 0 {
                win::visible(self.show, false);
                win::visible(self.input, false);
                self.bounds = (0, 0, 0, 0);
                self.swipe = None;
                self.pinned = false;
                self.hovering = false;
                self.expanded = false;
            }
            return Ok(());
        };
        let bounds = (m.x + x, m.y + y, w, h);
        let resizing = self.bounds.2 > 0 && self.bounds.2 != w;
        let key = (self.index, self.expanded, pal, scale);
        if self.painted != Some(key) || dirty == topic::ALL || self.layer.stale() {
            self.layer.paint(size.0, size.1, scale, |p| {
                island::draw(p, pal, st, (&self.list, self.index), self.expanded, self.pinned, mode);
            })?;
            if resizing || was.is_some_and(|k| k.0 != self.index) {
                smooth_compose::glass::fade(&self.layer.visual, Some(0.0), 1.0, motion.content_in(), std::time::Duration::ZERO)?;
            } else if motion.reduced && dirty == topic::ALL {
                smooth_compose::glass::fade(&self.layer.visual, None, 1.0, std::time::Duration::ZERO, std::time::Duration::ZERO)?;
            }
            self.painted = Some(key);
        }
        if self.bounds != bounds || restyle {
            let radius = ((size.1.min(size.0) * 0.5).min(24.0) * scale * st.cfg.look.corners / 100.0).round() as i32;
            // Keep enough transparent space for the panel to shrink on the compositor.
            let centered = (self.bounds.0 + self.bounds.2 / 2 - bounds.0 - w / 2).abs() <= 1;
            let spring = if !resizing || !centered || bounds.1 != self.bounds.1 {
                None
            } else if self.expanded {
                motion.panel()
            } else {
                motion.retreat()
            };
            let extent = if spring.is_some() && !self.expanded { (self.bounds.0 - m.x, y, self.bounds.2, self.bounds.3) } else { (x, y, w, h) };
            let (left, top, width, height) = visual_bounds(extent, (m.w, m.h), s.style.shadow_margin(), floating);
            // The wallpaper follows monitor coordinates. The content follows the input window.
            self.glass.root.SetOffset(Vector3 { X: -left as f32, Y: -top as f32, Z: 0.0 })?;
            self.layer.visual.SetOffset(Vector3 { X: x as f32, Y: y as f32, Z: 0.0 })?;
            let over = if floating { 0 } else { radius };
            self.glass.move_to(Shape { rect: rect(x as f32, (y - over) as f32, w as f32, (h + over) as f32), radius: radius as f32 }, spring)?;
            win::place(self.show, m.x + left, m.y + top, width, height);
            win::place(self.input, bounds.0, bounds.1, w, h);
            let mask = [(0, 0, w, h, radius), (0, 0, w, radius, 0)];
            win::region(self.input, (0, 0), &mask[..if floating { 1 } else { 2 }]);
            if self.bounds.2 == 0 {
                win::visible(self.show, true);
                win::visible(self.input, true);
            }
            self.bounds = bounds;
        }
        Ok(())
    }
}

pub fn preview_window(p: &Painter, st: &State, id: &str) {
    let Some(card) = provider(st, id) else { return };
    preview(p, st, &[card], 0, island::Mode::WINDOW);
}

pub fn preview_island(p: &Painter, st: &State, tab: &str) {
    let list = cards(st);
    let index = list.iter().position(|c| c.id.strip_prefix("builtin:") == Some(tab)).unwrap_or_default();
    let (_, prefs) = st.catalog.island(&st.addons).unwrap();
    preview(p, st, &list, index, island::Mode::new(prefs));
}

fn preview(p: &Painter, st: &State, list: &[Card], index: usize, mode: island::Mode) {
    let pal = card_palette(st, &list[index].id);
    p.fill(p.area(), 26.0, pal.solid);
    p.stroke(p.area().inset(0.75, 0.75), 25.25, 1.0, pal.edge.unwrap_or(pal.line));
    island::draw(p, pal, st, (list, index), true, false, mode);
}

// The empty key belongs to the shared layout. Provider ids cannot be empty.
fn window_mode(st: &State, id: &str) -> Option<island::Mode> {
    if id.is_empty() {
        return st.catalog.island(&st.addons).map(|(_, p)| island::Mode::new(p));
    }
    let prefs = st.addons.items.get(id)?;
    let (m, _) = st.catalog.items.get(id)?;
    (prefs.enabled && prefs.window && m.provides_card()).then_some(island::Mode::WINDOW)
}

impl App {
    pub fn refresh_addon_windows(&mut self, dirty: u32) {
        let Some(s) = self.screens.first().filter(|_| !self.covered.contains(&self.st.main) && !self.game) else {
            self.addon_windows.clear();
            return;
        };
        let st = &self.st;
        if dirty & topic::VIEW != 0 || self.addon_windows.is_empty() {
            self.addon_windows.retain(|id, _| window_mode(st, id).is_some());
            for id in std::iter::once("").chain(st.catalog.items.keys().map(String::as_str)) {
                if self.addon_windows.contains_key(id) {
                    continue;
                }
                if let Some(mode) = window_mode(st, id) {
                    if let Ok(window) = Notch::new(&self.gfx, mode) {
                        self.addon_windows.insert(id.to_owned(), window);
                    }
                }
            }
        }
        if self.addon_windows.is_empty() {
            return;
        }
        let mut occupied = s.region.clone();
        self.addon_windows.retain(|id, n| {
            if n.refresh(st, s, dirty, self.motion, id, &occupied).is_err() {
                return false;
            }
            let (x, y, w, h) = n.bounds;
            if w > 0 {
                let (x, y) = (x - s.m.x, y - s.m.y);
                occupied.push((x, y, x + w, y + h, 0));
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::addons::{manifest, widget};

    #[test]
    fn visual_has_room_for_the_shadow_without_enlarging_input() {
        let r = (100, 8, 396, 164);
        assert_eq!(visual_bounds(r, (800, 600), 40, true), (60, 0, 476, 212));
        assert_eq!(visual_bounds(r, (800, 600), 40, false), (60, 8, 476, 204));
        assert_eq!(visual_bounds(r, (800, 600), 0, true), r);
        assert_eq!(visual_bounds((600, 0, 200, 40), (800, 600), 40, true), (560, 0, 240, 80));
    }

    #[test]
    fn profile_owns_the_layout_and_widgets_can_drive_the_compact_view() {
        let mut st = State::new(Default::default(), util::SystemLook { dark: true, transparency: true, animations: false, h24: true, language: "en", accent: None });
        let layout = manifest("name='Layout'\nversion='1.0.0'\nrepository='example/layout'\nisland=['clock','music','calendar','system','network','widgets']").unwrap();
        let data = manifest("name='Download'\nversion='1.0.0'\nrepository='example/data'").unwrap();
        st.catalog.items.insert("profile".into(), (layout, None));
        st.catalog.items.insert("file".into(), (data, widget(r#"{"summary":"file","percent":42}"#)));
        st.addons.items.entry("file".into()).or_default().enabled = true;
        assert!(cards(&st).is_empty());
        assert!(window_mode(&st, "file").is_none());
        st.addons.items.get_mut("file").unwrap().window = true;
        assert!(window_mode(&st, "file").unwrap().floating);
        assert!(window_mode(&st, "").is_none());
        assert_eq!(provider(&st, "file").unwrap().percent, Some(42));
        assert!(st.catalog.pill(&st.addons).is_none());
        let first = island::action_rect(396.0, 164.0, 0, 2);
        let second = island::action_rect(396.0, 164.0, 1, 2);
        assert!(first.right() < second.x && second.right() < 356.0);
        let three = [0, 1, 2].map(|i| island::action_rect(396., 164., i, 3));
        assert!(three[0].x > 0. && three.windows(2).all(|pair| pair[0].right() < pair[1].x) && three[2].right() < 356.);
        st.addons.items.entry("profile".into()).or_default().enabled = true;
        st.pal = Palette::new(false, smooth_core::color::rgb(0x115577), 0.63);
        assert_eq!(card_palette(&st, "builtin:clock"), st.pal);
        assert_eq!(card_palette(&st, "file"), st.pal);
        let standalone = manifest("name='Panel'\nversion='1.0.0'\nrepository='example/panel'\nstandalone=true").unwrap();
        st.catalog.items.insert("panel".into(), (standalone, None));
        let p = st.addons.items.entry("panel".into()).or_default();
        p.enabled = true;
        p.window = true;
        assert!(window_mode(&st, "panel").is_none());
        let list = cards(&st);
        assert!(!list.iter().any(|c| c.id == "panel"));
        assert_eq!(list.len(), 6);
        assert_eq!(list[island::activity(&list, true)].id, "file");
        let prefs = st.addons.items.get_mut("profile").unwrap();
        for key in ["hide_widgets", "hide_calendar", "hide_stats", "open"] {
            prefs.options.insert(key.into(), 1);
        }
        assert!(!island::Mode::new(prefs).hover);
        let list = cards(&st);
        assert_eq!(list.len(), 2);
        assert_eq!(list[island::activity(&list, true)].id, "builtin:music");
        assert_eq!(list[island::activity(&list, false)].id, "builtin:clock");
        let r = island::key_rect(396.0, 164.0, 1, 3);
        assert!(r.contains(198.0, 116.0));
    }
}

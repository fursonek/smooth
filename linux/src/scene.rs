//! The same layout and paint pass supplies pixels, input, AT-SPI, and the
//! identifiers of actors that persist across interruptions.
use crate::{
    bounds, layout,
    state::*,
    ui::{self, Ctx, Out, Role},
    views, Painter, Shared,
};
use serde_json::{json, Value};
use smooth_core::{
    config::{Glass, Hide, Island, MotionSpeed, MotionStyle, StartAt, SwitcherAt},
    rect, Rect,
};
use smooth_motion::{Motion, Speed, Spring, Style};
use std::collections::HashMap;

pub fn theme(st: &State, sh: &Shared) -> Value {
    let c = st.pal;
    let m = Motion {
        style: if st.saving() || st.cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
        speed: match st.cfg.look.speed {
            MotionSpeed::Normal => Speed::Normal,
            MotionSpeed::Snappy => Speed::Snappy,
            MotionSpeed::Relaxed => Speed::Relaxed,
        },
        reduced: !st.moves(),
    };
    let pair = |s: Option<Spring>| s.map(|v| [v.omega, v.zeta]);
    let glass = if !st.look.transparency || st.contrast.is_some() {
        Glass::Solid
    } else if st.saving() && st.cfg.look.glass == Glass::Live {
        Glass::Wallpaper
    } else {
        st.cfg.look.glass
    };
    json!({"glass":glass,"solid":c.solid,"rim":c.rim.0,"tint":c.tint,"accent":c.accent,"text":c.text,"glow":c.glow,
        "shadows":st.cfg.look.shadows/100.,"saving":st.saving(),"rtl":st.rtl,"density":sh.scale,"dark":c.dark,"family":sh.family,"language":smooth_core::i18n::tag(),
        "motion":{"panel":pair(m.panel()), "retreat":pair(m.retreat()),"follow":pair(m.follow()),"press":pair(m.feedback()),
        "sink":pair(m.sink()),"far":pair(m.emerge(0.)),"near":pair(m.emerge(1.)),"wave":m.wave(960.).as_millis(),
        "bounce":pair(m.bounce()),"swing":pair(m.swing()),"hop":m.hop().as_millis(),"bloom":m.bloom().as_millis(),
        "flight":m.flight().as_millis(),"enter":m.content_in().as_millis(),"leave":m.content_out().as_millis()}})
}

#[derive(Default)]
pub struct Scene {
    pub screens: Vec<(isize, f32, f32)>,
    pub panel_focus_transfer: bool,
    pub drag_focus_transfer: bool,
    pub panel: Option<What>,
    pub menu: Option<Menu>,
    pub preview: Option<What>,
    pub point: (f32, f32),
    pub scroll: HashMap<String, f32>,
    pub hits: HashMap<String, Vec<ui::Spot>>,
    // Send changed lists only. Stable actors keep keyboard focus, IME state
    // and uninterrupted springs even when another island changes size.
    last: HashMap<String, Value>,
}

fn paint(st: &State, sh: &Shared, ctx: Ctx, what: &What, area: Rect, visible: Rect, body: bool) -> (Out, Vec<Value>) {
    let mut p = Painter::new(sh, area.w, area.h, visible);
    let mut ui = ui::Ui::new(&mut p, st, ctx);
    if body {
        views::body(&mut ui, what)
    } else {
        views::draw(&mut ui, what)
    }
    (ui.done(), p.finish())
}

fn describe(st: &State, sh: &Shared, mut out: Out, ops: Vec<Value>, hits: &mut Vec<ui::Spot>, visible: Rect) -> Value {
    let k = sh.scale;
    let px = |r| bounds(r, k);
    let mut spots = vec![];
    for s in out.spots.drain(..) {
        if s.r.bottom() < visible.y || s.r.y > visible.bottom() {
            continue;
        }
        let (role, checked) = match s.role {
            Role::Progress => ("progress", false),
            Role::Button => ("button", false),
            Role::Radio(v) => ("radio", v),
            Role::Toggle(v) => ("toggle", v),
            Role::Field => ("field", false),
            Role::Slider => ("slider", false),
        };
        let app = match &s.act {
            Act::App(id) | Act::One(id, _) => Some(id),
            _ => None,
        };
        let win = match &s.act {
            Act::Window(h) | Act::One(_, h) => Some(*h),
            _ => None,
        };
        let tray = match &s.act {
            Act::Tray(i) => Some(*i),
            _ => None,
        };
        let field = match &s.act {
            Act::Field(f) => Some(format!("{f:?}")),
            _ => None,
        };
        let label = if s.label.is_empty() { s.tip.as_deref().unwrap_or(&s.detail) } else { &s.label };
        spots.push(json!({"id":hits.len(),"r":px(s.r),"label":label,"detail":s.detail,"role":role,"on":checked,"value":s.value,
            "tile":matches!(s.act,Act::StartTile(_)),"tip":s.tip,"glow":s.glow.map(|r| r * k),"drag":s.drag,"take":s.take,"pic":s.pic,"app":app,"window":win,"tray":tray,"field":field,
            "menu":!matches!(s.alt,Act::None)}));
        hits.push(s);
    }
    let sprites: Vec<_> = out
        .sprites
        .iter()
        .map(|s| {
            let a = rect(0., 0., s.r.w, s.r.h);
            let p = Painter::new(sh, a.w, a.h, a);
            ui::draw_sprite(&p, &st.pal, &s.draw, a);
            json!({"key":s.key,"r":px(s.r),"grow":s.magnify,"ops":p.finish()})
        })
        .collect();
    let edits: Vec<_> = out
        .edits
        .iter()
        .map(|(f, r, size)| {
            let spot = hits.iter().rev().find(|s| matches!(s.act,Act::Field(k) if k==*f));
            json!({"name":format!("{f:?}"),"r":px(*r),"size":size * k,"focus":st.field==Some(*f),
            "hint":spot.map(|s|s.label.as_str()).unwrap_or_default(),"text":if *f==Field::WifiPassword{""}else{st.draft(*f)}})
        })
        .collect();
    let thumbs: Vec<_> = out.thumbs.iter().map(|(id, r)| (*id, px(*r))).collect();
    json!({"ops":ops,"spots":spots,"sprites":sprites,"edits":edits,"thumbs":thumbs,
        "ring":out.ring.map(|(r,q)|(px(r),q * k)),"wave":out.wave.map(|(r,c)|(px(r),c)),
        "marquee":out.marquee.map(|(r,s,t)|(px(r),s,t.size * k,t.weight,t.color))})
}

impl Scene {
    pub fn reset(&mut self) {
        self.last.clear();
    }
    pub fn open(&mut self, st: &mut State, w: What) {
        if let What::Menu(m) = w {
            self.menu = Some(m);
            return;
        }
        self.preview = None;
        self.menu = None;
        if self.panel.as_ref() != Some(&w) {
            self.scroll.clear()
        }
        if matches!(w, What::Settings(_)) {
            st.drafts.remove(&Field::Find);
        }
        st.field = match w {
            What::Start => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            What::Switcher => Some(Field::Filter),
            _ => None,
        };
        if let Some(f) = st.field {
            st.drafts.remove(&f);
        }
        st.selected = 0;
        if w == What::Clips {
            st.clips = st.stash.find("", st.sort);
            st.selected = st.newest()
        }
        if w == What::Start {
            st.results.clear()
        }
        if w == What::Switcher {
            st.switch = st.wins.iter().filter(|w| !st.cfg.switcher.this_screen || w.monitor == st.monitor).map(|w| w.hwnd).collect();
            st.selected = usize::from(st.switch.len() > 1)
        }
        self.panel = Some(w)
    }
    pub fn close(&mut self, st: &mut State) {
        self.menu = None;
        self.preview = None;
        self.panel = None;
        self.scroll.clear();
        st.field = None;
        st.wifi_ask = None;
        st.drafts.remove(&Field::WifiPassword);
    }
    fn layout(&self, st: &State, sh: &Shared, mut ctx: Ctx) -> Vec<(String, What, Rect, Ctx)> {
        let mut list = vec![];
        let main = st.monitor == ctx.monitor;
        let panel = self.panel.as_ref().filter(|_| main);
        let owner = panel.and_then(|w| match w {
            What::Start | What::StartFolder(_) if st.cfg.search.start_at == StartAt::Button => Some(Island::Apps),
            What::Home | What::Player | What::StartFolder(_) | What::Start | What::Clips | What::Shot | What::Code | What::Update => Some(Island::Pill),
            What::Quick(_) | What::Calendar => Some(Island::Status),
            _ => None,
        });
        let size = |w: &What, ctx: Ctx| views::size(st, sh, ctx, w);
        let expand = owner
            .filter(|i| !st.cfg.bar.floats() && st.islands_on(ctx.monitor).any(|a| a == *i) && !(matches!(panel, Some(What::Start | What::StartFolder(_))) && st.cfg.search.start_at != StartAt::Pill));
        let grown = expand.zip(panel.map(|w| size(w, ctx)));
        let islands = layout::islands(st, sh, &mut ctx, grown);
        for &(i, r) in &islands {
            let w = panel.filter(|_| expand == Some(i)).cloned().unwrap_or(What::Island(i));
            list.push((format!("{i:?}"), w, r, ctx));
        }
        let anchor = |i: Island| islands.iter().find(|(k, _)| *k == i).map(|(_, r)| *r).unwrap_or(rect(ctx.w / 2., 0., 0., 0.));
        if let Some(w) = panel.filter(|_| expand.is_none()) {
            let s = size(w, ctx);
            let r = match w {
                What::Start | What::StartFolder(_) if st.cfg.search.start_at == StartAt::Middle => views::start::middle(st, ctx, s),
                What::Switcher if st.cfg.switcher.place == SwitcherAt::Bar => layout::popover(st, ctx, anchor(Island::Apps), s),
                What::Switcher | What::Settings(_) | What::Welcome(_) => layout::middle(ctx, s),
                What::Widget(i) => layout::popover(st, ctx, anchor(*i), s),
                What::Weather => layout::popover(st, ctx, anchor(Island::Status), s),
                _ => layout::popover(st, ctx, anchor(owner.unwrap_or(Island::Pill)), s),
            };
            list.push(("Panel".into(), w.clone(), r, ctx));
        }
        if let Some(c) = st.card(ctx.monitor) {
            list.push(("Note".into(), What::Note, layout::corner(st, ctx, c, size(&What::Note, ctx)), ctx))
        }
        let (x, y) = self.point;
        if let Some(w) = self.preview.as_ref().filter(|_| main) {
            list.push(("Preview".into(), w.clone(), layout::popover(st, ctx, rect(x, y, 0., 0.), size(w, ctx)), ctx))
        }
        if let Some(m) = self.menu.as_ref().filter(|_| main) {
            let w = What::Menu(m.clone());
            let r = layout::at(st, ctx, x, y, size(&w, ctx));
            list.push(("Menu".into(), w, r, ctx));
        }
        list
    }
    pub fn draw(&mut self, st: &State, sh: &Shared) -> Value {
        let mut layers = vec![];
        let mut keys = vec![];
        let k = sh.scale;
        let mut dirty_icons = false;
        for &(monitor, w, h) in &self.screens {
            if !st.bars.is_empty() && !st.bars.contains(&monitor) {
                continue;
            }
            let ctx = Ctx { apps: 0, monitor, w: w / k, h: h / k };
            for (slot, what, r, ctx) in self.layout(st, sh, ctx) {
                let key = format!("{monitor}/{slot}");
                keys.push(key.clone());
                let mut hits = vec![];
                let area = rect(0., 0., r.w, r.h);
                let (out, ops) = paint(st, sh, ctx, &what, area, area, false);
                let body = out.body;
                let content = describe(st, sh, out, ops, &mut hits, area);
                let body = body.map(|(frame, total)| {
                    let at = self.scroll.entry(key.clone()).or_default();
                    *at = at.clamp(0., (total - frame.h).max(0.));
                    let visible = rect(0., *at, frame.w, frame.h);
                    let (mut out, ops) = paint(st, sh, ctx, &what, rect(0., 0., frame.w, total), visible, true);
                    // Shell caches old JS until logout. Keep Home rows clickable
                    // without starting a focus-stealing helper on old frontends.
                    if !self.drag_focus_transfer && what == What::Home {
                        for spot in &mut out.spots {
                            spot.take = None;
                        }
                    }
                    json!({"frame":bounds(frame, k).map(f32::round),"total":total * k,"at":(*at * k).round(),"content":describe(st,sh,out,ops,&mut hits,visible)})
                });
                let view = match &what {
                    What::Island(Island::Pill) => format!("Pill/{:?}", std::mem::discriminant(&st.pill(monitor))),
                    _ => format!("{what:?}"),
                };
                let layer = json!({"key":key,"slot":slot,"monitor":monitor,"view":view,"title":views::title(st,&what),
                    "island":matches!(what,What::Island(_)),"r":bounds(r, k).map(f32::round),"radius":views::radius(st,&what,(r.w,r.h)) * k,"content":content,"body":body});
                self.hits.insert(key.clone(), hits);
                if self.last.get(&key) != Some(&layer) {
                    self.last.insert(key, layer.clone());
                    layers.push(layer)
                }
            }
        }
        // A file image can be requested by an arbitrary view. Defer decoding
        // to the Shell texture cache. Only the name and aspect ratio go over IPC.
        for key in st.wanted.borrow_mut().drain() {
            let path = key.split_once(':').map_or(key.as_str(), |(_, p)| p);
            let picture = st.stash.items.iter().find(|i| i.face() == Some(path)).and_then(|i| i.picture);
            let (w, h) = picture.map_or((1, 1), |p| (p.w, p.h));
            let icon = st.cfg.bar.icons.get(&key).unwrap_or(&key);
            st.icons.borrow_mut().insert(key.clone(), Some(crate::Bitmap::named(icon, w, h)));
            dirty_icons = true;
        }
        if dirty_icons {
            self.reset();
            return self.draw(st, sh);
        }
        self.last.retain(|k, _| keys.contains(k));
        self.hits.retain(|k, _| keys.contains(k));
        // The always-hidden dock must wait for an edge reveal even when the
        // pill has new information. Its content is still updated off-screen.
        let transient = st.cfg.bar.hide != Hide::Always
            && (matches!(st.pill(st.monitor), Pill::Code | Pill::Shot | Pill::Toast | Pill::Volume | Pill::Light | Pill::Keyboard | Pill::Hint)
                || st.song_until.is_some_and(|t| t > std::time::Instant::now()));
        // Shell keeps existing extension modules in memory until sign-out.
        // Older frontends reserve the Settings(...) prefix for sticky panels.
        let panel = self.panel.as_ref().map(|w| match w {
            What::Settings(page) => format!("Preferences({page:?})"),
            _ => format!("{w:?}"),
        });
        // A running v8 Shell keeps its old JS until sign-out. Replace the
        // retiring controls synchronously on Settings transitions there so
        // their focus loss occurs during render, before the new panel takes focus.
        let mut theme = theme(st, sh);
        if !self.panel_focus_transfer && matches!(self.panel, Some(What::Settings(_))) {
            theme["motion"]["enter"] = json!(0);
        }
        json!({"keys":keys,"layers":layers,"theme":theme,"scale":1,"strip":layout::strip(st) * k,
            "transient":transient,"panel":panel,"menu":self.menu.is_some(),"preview":self.preview.is_some(),
            "sources":{"downloads":st.cfg.alerts.downloads,"weather":st.cfg.weather.town.is_some(),"calendar":!st.cfg.feeds.calendars.is_empty(),"github":!st.cfg.feeds.github.is_empty(),
            "limits":st.cfg.bar.zone(Island::Ai).is_some()||self.panel==Some(What::Settings(Page::Ai))||self.panel==Some(What::Widget(Island::Ai)),
            "agents":st.cfg.alerts.agents!=smooth_core::config::Agents::Off,"update":st.cfg.general.updates},
            "media":st.cfg.home.media,"quiet":st.cfg.hides_banners()||st.cfg.alerts.do_not_disturb||st.timer.as_ref().is_some_and(|t|t.focus&&t.paused.is_none()),
            "hides":st.bars.iter().map(|&m|(m.to_string(),st.hide_on(m))).collect::<HashMap<_,_>>(),
            "quick":st.cfg.quick,"status":st.cfg.status,"switcher":st.cfg.switcher,"search":st.cfg.search,"home":st.cfg.home,
            "general":st.cfg.general,"bar":st.cfg.bar,"clipboard":st.cfg.feeds.clipboard,"notifications":st.cfg.reads_notifications(),
            "timer":st.cfg.status.seconds||st.timer.as_ref().is_some_and(|t|t.paused.is_none()),"playing":st.track.as_ref().is_some_and(|t|t.playing)})
    }
}

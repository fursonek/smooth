//! Run separately with an empty, disposable SMOOTH_HOME on a Windows desktop.
//! Invoke the real OLE target and use a shell data object without moving the user's pointer.
use super::*;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Ole::{OleInitialize, DROPEFFECT_COPY};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

#[test]
#[ignore = "requires a Windows desktop and a new SMOOTH_HOME"]
fn pin_shell_items() -> Result<()> {
    let home = PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("set a new SMOOTH_HOME"));
    assert!(home.is_absolute());
    std::fs::create_dir(&home).unwrap();
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        OleInitialize(None)?;
    }
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    let folder = home.join("新建文件夹.1");
    let doc = home.join("Example.txt");
    let link = home.join("Shortcut.lnk");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&doc, "test").unwrap();
    os::apps::write_link(&link, &std::env::current_exe().unwrap().to_string_lossy(), "--version", "Test link")?;
    let mut cfg = Config::default();
    cfg.general.welcomed = true;
    cfg.general.updates = false;
    cfg.bar.edge = Edge::Top;
    cfg.bar.pins = Some(vec!["first".into(), "last".into()]);
    cfg.save(&file("config.toml")).unwrap();
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 1 })?;
    app.settle();
    let s = &app.screens[0];
    let bar = s.island(Island::Apps).unwrap();
    let center = |s: &Overlay, id: &str| s.surface(Slot::Bar(Island::Apps)).unwrap().page.out.spots.iter().find(|p| p.drag.as_deref() == Some(id)).unwrap().r.cx();
    let distance = center(s, "last") - center(s, "first");
    let x = bar.x + center(s, "first") + distance / 2.;
    let pt = POINTL { x: s.m.x + (x * s.scale).round() as i32, y: s.m.y + (bar.cy() * s.scale).round() as i32 };
    let items = [&doc, &folder, &link].map(|p| p.to_string_lossy().to_string());
    let data = unsafe { crate::take::files(&items)? };
    let target = crate::drop::target(s.input);
    let drain = |app: &mut App| {
        while let Some(ev) = win::next() {
            if matches!(ev, Ev::Drag(..) | Ev::Drop(..)) {
                app.event(ev);
            }
        }
        app.settle();
    };
    for cancel in [true, false] {
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&data, MODIFIERKEYS_FLAGS(1), pt, &mut effect)?;
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        drain(&mut app);
        assert_eq!(app.st.pin_gap.map(|g| g.1), Some(1));
        let s = &app.screens[0];
        assert_eq!(center(s, "last") - center(s, "first"), 2. * distance);
        unsafe {
            target.DragOver(MODIFIERKEYS_FLAGS(1), pt, &mut effect)?;
        }
        drain(&mut app);
        if cancel {
            unsafe {
                target.DragLeave()?;
            }
            drain(&mut app);
            assert_eq!(app.st.pins(), ["first", "last"]);
            assert_eq!(app.st.pin_gap, None);
        } else {
            unsafe {
                target.Drop(&data, MODIFIERKEYS_FLAGS(0), pt, &mut effect)?;
            }
            drain(&mut app);
        }
    }
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let msg = app.rx.recv_timeout(end.saturating_duration_since(Instant::now())).expect("pin worker did not respond");
        if matches!(msg, Msg::FilePins(..)) {
            app.message(msg);
            break;
        }
    }
    app.settle();
    app.save();
    let pins = Config::load(&file("config.toml")).bar.pins.unwrap();
    assert_eq!(pins, ["first".to_string(), items[0].clone(), format!("{}\\", items[1]), items[2].clone(), "last".to_string()]);
    assert!(app.st.stash.items.is_empty());
    assert!(folder.is_dir() && doc.is_file() && link.is_file());
    assert!(app.st.pin_gap.is_none());
    // A screen-space pointer drag must preserve the saved list until release.
    let drag = |app: &mut App, id: &str| {
        let s = &app.screens[0];
        let r = s.island(Island::Apps).unwrap();
        let h = s.input;
        let x = s.m.x + ((r.x + center(s, id)) * s.scale).round() as i32;
        let y = s.m.y + (r.cy() * s.scale).round() as i32;
        app.input(Ev::Press(h, win::Button::Left, x, y));
        app.input(Ev::Move(h, x, y + 120));
        assert!(matches!(app.grab, crate::input::Grab::App { detached: true, .. }));
        (h, x, y)
    };
    let (h, x, y) = drag(&mut app, &pins[2]);
    app.input(Ev::Release(h, win::Button::Left, x, y));
    app.settle();
    assert_eq!(app.st.pins(), pins);
    drag(&mut app, &pins[2]);
    win::capture(None);
    app.input(Ev::Lost);
    app.settle();
    assert_eq!(app.st.pins(), pins);
    assert!(matches!(app.grab, crate::input::Grab::None));
    for id in [&pins[2], &pins[1], &pins[3]] {
        let (h, x, y) = drag(&mut app, id);
        assert!(app.st.pins().contains(id));
        app.input(Ev::Release(h, win::Button::Left, x, y + 140));
        app.settle();
        assert!(!app.st.pins().contains(id));
    }
    app.save();
    assert_eq!(Config::load(&file("config.toml")).bar.pins.unwrap(), ["first", "last"]);
    assert_eq!(center(&app.screens[0], "last") - center(&app.screens[0], "first"), distance);
    assert!(folder.is_dir() && doc.is_file() && link.is_file());
    app.leave();
    Ok(())
}

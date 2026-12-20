//! Curated context menus using Lumo's sleek Direct2D layered popup (`native_menu`).
use crate::{
    icons::Icon,
    native_menu::{Item, Menu},
};
use lumo_core::search::{Entry, Target};
use windows::Win32::{
    Foundation::*,
    Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath},
    System::Com::CoTaskMemFree,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub enum Action {
    None,
    Execute,
    Invoked(bool),
    Copy(String),
    Reveal(String),
    Pin(bool),
    Service(bool),
    OpenWebAppInBrowser(String),
    UninstallWebApp(String),
    Error(String),
}

pub enum BrowserAction {
    Forward,
    External,
    Keep,
    Resume,
    Filters,
    Close,
}

const OPEN: u32 = 1;
const PIN: u32 = 2;
const ADMIN: u32 = 3;
const COPY: u32 = 4;
const REVEAL: u32 = 5;
const BROWSER: u32 = 6;
const START_SERVICE: u32 = 7;
const STOP_SERVICE: u32 = 8;
const OPEN_IN_LUMO_BROWSER: u32 = 9;
const UNINSTALL_WEB_APP: u32 = 10;

pub fn message(_msg: u32, _wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> {
    None
}

unsafe fn take(value: windows::core::PWSTR) -> String {
    let text = value.to_string().unwrap_or_default();
    CoTaskMemFree(Some(value.0.cast()));
    text
}

pub fn application_location(app: &lumo_core::search::Application) -> Option<(String, bool)> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromIDList(app.id_list().as_ptr().cast()).ok()?;
        if let Ok(value) = item.GetString(&PKEY_Link_TargetParsingPath) {
            let path = take(value);
            if std::path::Path::new(&path).is_absolute() {
                return Some((path, true));
            }
        }
        if let Ok(value) = item.GetDisplayName(SIGDN_FILESYSPATH) {
            let path = take(value);
            if std::path::Path::new(&path).is_absolute() {
                return Some((path, true));
            }
        }
        if let Ok(value) = item.GetString(&PKEY_AppUserModel_ID) {
            let id = take(value);
            if !id.is_empty() {
                return Some((format!("shell:AppsFolder\\{id}"), false));
            }
        }
        item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok().map(|p| (take(p), false))
    }
}

unsafe fn verb_id(menu: HMENU, context: &IContextMenu, verb: &str) -> Option<u32> {
    for i in 0..GetMenuItemCount(menu) {
        let id = GetMenuItemID(menu, i);
        if id == u32::MAX || id == 0 {
            continue;
        }
        let mut text = [0u8; 128];
        if context
            .GetCommandString(
                (id - 1) as usize,
                GCS_VERBA,
                None,
                windows::core::PSTR(text.as_mut_ptr()),
                text.len() as u32,
            )
            .is_ok()
        {
            let n = text.iter().position(|b| *b == 0).unwrap_or(text.len());
            if String::from_utf8_lossy(&text[..n]).eq_ignore_ascii_case(verb) {
                return Some(id - 1);
            }
        }
    }
    None
}

fn items(entry: &Entry, _frequent: bool, pinned: bool, copy: Option<&(String, String)>, is_file: bool, has_admin: bool) -> Vec<Item> {
    match &entry.target {
        Target::WebApp { .. } => {
            vec![
                Item::new(OPEN, "Open", Icon::Open).primary(),
                Item::new(OPEN_IN_LUMO_BROWSER, "Open in Browser", Icon::Globe),
                Item::new(BROWSER, "Open in default browser", Icon::ExternalLink),
                Item::separator(),
                Item::new(PIN, if pinned { "Unpin from Search" } else { "Pin to Search" }, if pinned { Icon::PinFill } else { Icon::Pin }),
                Item::new(COPY, "Copy link", Icon::Copy),
                Item::separator(),
                Item::new(UNINSTALL_WEB_APP, "Uninstall web app", Icon::Trash).destructive(),
            ]
        }
        _ if entry.is_browser() => {
            vec![
                Item::new(OPEN, "Open Browser", Icon::Globe).primary(),
                Item::new(PIN, if pinned { "Unpin from Search" } else { "Pin to Search" }, if pinned { Icon::PinFill } else { Icon::Pin }),
            ]
        }
        Target::App(_) => {
            let mut out = vec![Item::new(OPEN, "Open", Icon::Open).primary()];
            if has_admin {
                out.push(Item::new(ADMIN, "Run as administrator", Icon::Bolt));
            }
            out.push(Item::new(
                PIN,
                if pinned { "Unpin from Search" } else { "Pin to Search" },
                if pinned { Icon::PinFill } else { Icon::Pin },
            ));
            if is_file || copy.is_some() {
                out.push(Item::separator());
            }
            if is_file {
                out.push(Item::new(REVEAL, "Open file location", Icon::Folder));
            }
            if let Some((label, _)) = copy {
                out.push(Item::new(COPY, label, Icon::Copy));
            }
            out
        }
        Target::Service(service) => {
            let mut out = vec![Item::new(OPEN, "Open Windows Services", Icon::Open).primary()];
            if service.can_start() {
                out.push(Item::new(START_SERVICE, "Start service", Icon::Play));
            }
            if service.can_stop() {
                out.push(Item::new(STOP_SERVICE, "Stop service", Icon::Stop));
            }
            if let Some((label, _)) = copy {
                out.push(Item::separator());
                out.push(Item::new(COPY, label, Icon::Copy));
            }
            out
        }
        _ => {
            let label = match entry.target {
                Target::AppCommand { .. } => "Run command",
                Target::PowerToy { .. } => "Open tool",
                Target::Launch { .. } => "Open settings",
                _ => "Open",
            };
            let mut out = vec![Item::new(OPEN, label, Icon::Open).primary()];
            if let Some((copy_label, _)) = copy {
                out.push(Item::separator());
                out.push(Item::new(COPY, copy_label, Icon::Copy));
            }
            if matches!(entry.target, Target::Web { .. }) {
                out.push(Item::new(BROWSER, "Open in default browser", Icon::ExternalLink));
            }
            out
        }
    }
}

pub fn show(owner: HWND, entry: &Entry, point: POINT, frequent: bool, pinned: bool) -> Action {
    unsafe {
        let hidden = if matches!(entry.target, Target::App(_)) { CreatePopupMenu().ok() } else { None };
        let context = hidden.and_then(|menu| build_shell(owner, &entry.target, menu).ok());
        let admin = hidden.zip(context.as_ref()).and_then(|(m, c)| verb_id(m, c, "runas"));

        let (copy, is_file) = match &entry.target {
            Target::App(app) => match application_location(app) {
                Some((path, file)) => (Some((if file { "Copy path" } else { "Copy app link" }.to_owned(), path)), file),
                None => (None, false),
            },
            Target::WebApp { url, .. } => (Some(("Copy link".into(), url.clone())), false),
            Target::Windows(setting) => (Some(("Copy settings link".into(), setting.uri().into())), false),
            Target::Web { url, .. } if !entry.is_browser() => (Some(("Copy link".into(), url.clone())), false),
            Target::Service(service) => (Some(("Copy service name".into(), service.name.clone())), false),
            _ => (None, false),
        };

        let menu_items = items(entry, frequent, pinned, copy.as_ref(), is_file, admin.is_some());
        let chosen = Menu::new(owner, menu_items).map(|menu| menu.show(owner, point)).unwrap_or(0);
        let result = match chosen {
            OPEN => Action::Execute,
            PIN => Action::Pin(!pinned),
            COPY => copy.map(|(_, value)| Action::Copy(value)).unwrap_or(Action::None),
            REVEAL => copy.map(|(_, value)| Action::Reveal(value)).unwrap_or(Action::None),
            START_SERVICE => Action::Service(true),
            STOP_SERVICE => Action::Service(false),
            BROWSER => {
                match &entry.target {
                    Target::Web { url, .. } | Target::WebApp { url, .. } => crate::shell::open(url),
                    _ => {}
                }
                Action::Invoked(false)
            }
            OPEN_IN_LUMO_BROWSER => {
                if let Target::WebApp { url, .. } = &entry.target {
                    Action::OpenWebAppInBrowser(url.clone())
                } else {
                    Action::None
                }
            }
            UNINSTALL_WEB_APP => {
                if let Target::WebApp { id, .. } = &entry.target {
                    Action::UninstallWebApp(id.clone())
                } else {
                    Action::None
                }
            }
            ADMIN => {
                if let Some((context, id)) = context.as_ref().zip(admin) {
                    let info = CMINVOKECOMMANDINFO {
                        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                        hwnd: owner,
                        lpVerb: windows::core::PCSTR(id as usize as *const u8),
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };
                    match context.InvokeCommand(&info) {
                        Ok(()) => Action::Invoked(true),
                        Err(_) => Action::Error("Windows could not open this app as administrator.".into()),
                    }
                } else {
                    Action::None
                }
            }
            _ => Action::None,
        };
        if let Some(menu) = hidden {
            let _ = DestroyMenu(menu);
        }
        result
    }
}

pub fn show_browser(owner: HWND, point: POINT, keep: bool, resume: bool, forward: bool, detached: bool, home: bool) -> Option<BrowserAction> {
    let entries = vec![
        Item::new(1, "Forward", Icon::ChevronRight).disabled(!forward),
        Item::new(2, "Open in default browser", Icon::ExternalLink).disabled(home),
        Item::separator(),
        Item::new(3, if keep { "Keep open: On" } else { "Keep open: Off" }, Icon::Pin),
        Item::new(4, if resume { "Resume page: On" } else { "Resume page: Off" }, Icon::ResumePage),
        Item::separator(),
        Item::new(6, "Ad blocking settings", Icon::Gear),
        Item::new(5, if detached { "Close browser" } else { "Close" }, Icon::Close).destructive(),
    ];
    match Menu::new(owner, entries).ok()?.show(owner, point) {
        1 => Some(BrowserAction::Forward),
        2 => Some(BrowserAction::External),
        3 => Some(BrowserAction::Keep),
        4 => Some(BrowserAction::Resume),
        5 => Some(BrowserAction::Close),
        6 => Some(BrowserAction::Filters),
        _ => None,
    }
}

pub fn show_web_app_quickball(owner: HWND, point: POINT, name: &str) -> Option<u32> {
    let restore = format!("Restore {name}");
    let entries = vec![
        Item::new(1, &restore, Icon::Open).primary(),
        Item::new(2, "Close window", Icon::Close),
        Item::separator(),
        Item::new(3, "Uninstall web app", Icon::Trash).destructive(),
    ];
    let choice = Menu::new(owner, entries).ok()?.show(owner, point);
    (choice != 0).then_some(choice)
}

pub fn show_browser_quickball(owner: HWND, point: POINT) -> Option<u32> {
    let entries = vec![
        Item::new(1, "Restore Browser", Icon::Globe).primary(),
        Item::new(2, "Close Browser", Icon::Close).destructive(),
    ];
    let choice = Menu::new(owner, entries).ok()?.show(owner, point);
    (choice != 0).then_some(choice)
}

unsafe fn build_shell(owner: HWND, target: &Target, menu: HMENU) -> windows::core::Result<IContextMenu> {
    let pidl = match target {
        Target::App(app) => app.id_list().as_ptr().cast(),
        _ => return Err(E_INVALIDARG.into()),
    };
    let mut child = std::ptr::null_mut();
    let parent: IShellFolder = SHBindToParent(pidl, Some(&mut child))?;
    let context: IContextMenu = parent.GetUIObjectOf(owner, &[child as *const _], None)?;
    context.QueryContextMenu(menu, 0, 1, 0x6000, CMF_NORMAL | CMF_EXTENDEDVERBS)?;
    Ok(context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_actions_match_entry_type() {
        let entry = Entry::new(
            "settings:about".into(),
            "About your PC".into(),
            String::new(),
            "",
            lumo_core::search::Group::Settings,
            Target::Windows(lumo_core::search::WindowsSetting::About),
        );
        let copy = Some(("Copy settings link".into(), "ms-settings:about".into()));
        let normal = items(&entry, false, false, copy.as_ref(), false, false);
        assert!(normal.iter().any(|item| item.id == COPY));
        assert!(!normal.iter().any(|item| matches!(item.id, ADMIN | PIN | UNINSTALL_WEB_APP)));

        let browser = lumo_core::search::browser_entry();
        let browser_items = items(&browser, true, true, None, false, false);
        assert!(browser_items.iter().any(|item| item.id == PIN));
        assert!(!browser_items.iter().any(|item| item.id == UNINSTALL_WEB_APP));

        let webapp = Entry::new(
            "webapp:yt".into(),
            "YouTube".into(),
            "youtube.com".into(),
            "youtube.com",
            lumo_core::search::Group::WebApp,
            Target::WebApp { id: "yt".into(), url: "https://youtube.com/".into() },
        );
        let wa_items = items(&webapp, false, true, None, false, false);
        assert!(wa_items.iter().any(|i| i.id == OPEN_IN_LUMO_BROWSER));
        assert!(wa_items.iter().any(|i| i.id == UNINSTALL_WEB_APP && i.destructive));
    }
}

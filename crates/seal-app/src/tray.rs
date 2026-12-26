use std::path::Path;

use seal_core::dev::{summarize_state, RepoState};
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::sprites::load_asset_bytes;
use crate::ui::MenuCommand;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleVisible,
    Command(MenuCommand),
    DevToggle,
    DevPanel,
    DevChooseRepo,
    DevOpenRepo,
    ToggleDnd,
    ToggleAutostart,
}

pub fn format_tray_tooltip(dev_enabled: bool, state: Option<&RepoState>) -> String {
    if dev_enabled {
        format!("Fok — {}", summarize_state(state))
    } else {
        "Fok — masaüstü dostun".to_owned()
    }
}

fn load_tray_icon(assets_dir: Option<&Path>) -> Result<Icon, String> {
    let bytes = load_asset_bytes(assets_dir, "tray.png")?;
    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("failed to decode tray.png: {e}"))?
        .into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).map_err(|e| format!("invalid tray icon: {e}"))
}

pub struct TrayController {
    tray: TrayIcon,
    dev_enabled_item: CheckMenuItem,
    dnd_item: CheckMenuItem,
    autostart_item: CheckMenuItem,
    bindings: Vec<(MenuId, TrayCommand)>,
}

impl TrayController {
    pub fn new(
        assets_dir: Option<&Path>,
        dev_enabled: bool,
        dev_state: Option<&RepoState>,
        dnd: bool,
        autostart_enabled: bool,
    ) -> Result<Self, String> {
        let icon = load_tray_icon(assets_dir)?;
        let menu = Menu::new();
        let mut bindings = Vec::new();

        let add_item = |menu: &Menu,
                        bindings: &mut Vec<(MenuId, TrayCommand)>,
                        label: &str,
                        cmd: TrayCommand|
         -> Result<(), String> {
            let item = MenuItem::new(label, true, None);
            bindings.push((item.id().clone(), cmd));
            menu.append(&item).map_err(|e| e.to_string())
        };

        let add_sep = |menu: &Menu| -> Result<(), String> {
            menu.append(&PredefinedMenuItem::separator())
                .map_err(|e| e.to_string())
        };

        add_item(
            &menu,
            &mut bindings,
            "Göster / Gizle",
            TrayCommand::ToggleVisible,
        )?;
        add_sep(&menu)?;

        for (label, mc) in [
            ("🐟 Besle", MenuCommand::Feed),
            ("❤️ Sev", MenuCommand::Pet),
            ("🛁 Yıka", MenuCommand::Wash),
            ("⚽ Oyna", MenuCommand::Play),
            ("🎵 Dans et", MenuCommand::Dance),
            ("🐧 Arkadaş çağır", MenuCommand::Friend),
            ("😴 Uyut / Uyandır", MenuCommand::Sleep),
        ] {
            add_item(&menu, &mut bindings, label, TrayCommand::Command(mc))?;
        }
        add_sep(&menu)?;

        for (label, mc) in [
            ("🛍 Mağaza", MenuCommand::Shop),
            ("🎮 Balık yakala", MenuCommand::GameFish),
            ("🫧 Köpük patlat", MenuCommand::GameBubble),
        ] {
            add_item(&menu, &mut bindings, label, TrayCommand::Command(mc))?;
        }
        add_sep(&menu)?;

        add_item(
            &menu,
            &mut bindings,
            "📊 Durum",
            TrayCommand::Command(MenuCommand::Stats),
        )?;
        add_item(
            &menu,
            &mut bindings,
            "⚙️ Ayarlar",
            TrayCommand::Command(MenuCommand::Settings),
        )?;
        add_sep(&menu)?;

        let dev_submenu = Submenu::new("💻 Geliştirici", true);
        let dev_enabled_item = CheckMenuItem::new("Dev modu", true, dev_enabled, None);
        bindings.push((dev_enabled_item.id().clone(), TrayCommand::DevToggle));
        dev_submenu
            .append(&dev_enabled_item)
            .map_err(|e| e.to_string())?;

        for (label, cmd) in [
            ("Paneli aç", TrayCommand::DevPanel),
            ("Repo seç…", TrayCommand::DevChooseRepo),
            ("Klasörü aç", TrayCommand::DevOpenRepo),
        ] {
            let sub_item = MenuItem::new(label, true, None);
            bindings.push((sub_item.id().clone(), cmd));
            dev_submenu.append(&sub_item).map_err(|e| e.to_string())?;
        }
        menu.append(&dev_submenu).map_err(|e| e.to_string())?;
        add_sep(&menu)?;

        let dnd_item = CheckMenuItem::new("Rahatsız Etme", true, dnd, None);
        bindings.push((dnd_item.id().clone(), TrayCommand::ToggleDnd));
        menu.append(&dnd_item).map_err(|e| e.to_string())?;

        let autostart_item = CheckMenuItem::new("Başlangıçta aç", true, autostart_enabled, None);
        bindings.push((autostart_item.id().clone(), TrayCommand::ToggleAutostart));
        menu.append(&autostart_item).map_err(|e| e.to_string())?;
        add_sep(&menu)?;

        add_item(
            &menu,
            &mut bindings,
            "Çıkış",
            TrayCommand::Command(MenuCommand::Quit),
        )?;

        let tooltip = format_tray_tooltip(dev_enabled, dev_state);
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(tooltip)
            .with_icon(icon)
            .build()
            .map_err(|e| format!("failed to build tray icon: {e}"))?;

        Ok(Self {
            tray,
            dev_enabled_item,
            dnd_item,
            autostart_item,
            bindings,
        })
    }

    pub fn set_dev_state(&self, enabled: bool, state: Option<&RepoState>) {
        self.dev_enabled_item.set_checked(enabled);
        let _ = self
            .tray
            .set_tooltip(Some(format_tray_tooltip(enabled, state)));
    }

    pub fn set_dnd(&self, checked: bool) {
        self.dnd_item.set_checked(checked);
    }

    pub fn set_autostart(&self, checked: bool) {
        self.autostart_item.set_checked(checked);
    }

    pub fn poll_actions(&self) -> Vec<TrayCommand> {
        let mut actions = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if let Some((_, cmd)) = self.bindings.iter().find(|(id, _)| *id == event.id) {
                actions.push(*cmd);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                actions.push(TrayCommand::ToggleVisible);
            }
        }
        actions
    }
}

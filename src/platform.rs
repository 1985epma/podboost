//! Small OS differences: notifications, opening links and settings, where
//! preferences live and how the app names the computer.

use std::path::PathBuf;
use std::process::Command;

/// How the UI refers to this computer.
#[cfg(target_os = "macos")]
pub const COMPUTER: &str = "Mac";
#[cfg(target_os = "windows")]
pub const COMPUTER: &str = "PC";
#[cfg(target_os = "linux")]
pub const COMPUTER: &str = "computer";

/// Where to pair new headphones.
#[cfg(target_os = "macos")]
pub const BLUETOOTH_SETTINGS_NAME: &str = "System Settings › Bluetooth";
#[cfg(target_os = "windows")]
pub const BLUETOOTH_SETTINGS_NAME: &str = "Settings › Bluetooth & devices";
#[cfg(target_os = "linux")]
pub const BLUETOOTH_SETTINGS_NAME: &str = "your Bluetooth settings";

/// Folder for settings.json.
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    return Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/PodBoost"));
    #[cfg(target_os = "windows")]
    return Some(PathBuf::from(std::env::var_os("APPDATA")?).join("PodBoost"));
    #[cfg(target_os = "linux")]
    return Some(
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?
            .join("podboost"),
    );
}

/// Running inside a Flatpak sandbox?
#[cfg(target_os = "linux")]
pub fn in_flatpak() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}


/// A program that should not flash a console window on Windows.
#[cfg(target_os = "windows")]
pub fn quiet_command(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("/usr/bin/open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = quiet_command("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

pub fn open_bluetooth_settings() {
    #[cfg(target_os = "macos")]
    open_url("x-apple.systempreferences:com.apple.BluetoothSettings");
    #[cfg(target_os = "windows")]
    open_url("ms-settings:bluetooth");
    #[cfg(target_os = "linux")]
    {
        // The Flatpak sandbox can't start the desktop's settings app.
        if in_flatpak() {
            notify("Bluetooth settings", "Open your desktop's Bluetooth settings to pair new headphones.");
            return;
        }
        // GNOME, KDE Plasma, then Blueman (Xfce, Cinnamon, MATE…).
        let options: [(&str, &[&str]); 3] = [
            ("gnome-control-center", &["bluetooth"]),
            ("systemsettings", &["kcm_bluetooth"]),
            ("blueman-manager", &[]),
        ];
        for (program, args) in options {
            if Command::new(program).args(args).spawn().is_ok() {
                return;
            }
        }
    }
}

/// Shows a system notification.
pub fn notify(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let script = format!("display notification {body:?} with title {title:?} sound name \"Funk\"");
        let _ = Command::new("/usr/bin/osascript").args(["-e", &script]).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let (title, body) = (title.to_owned(), body.to_owned());
        // D-Bus (Linux) and WinRT (Windows) calls can block: keep the UI free.
        std::thread::spawn(move || {
            let mut n = notify_rust::Notification::new();
            n.appname("PodBoost").summary(&title).body(&body);
            #[cfg(target_os = "linux")]
            n.icon("io.github._1985epma.PodBoost");
            if let Err(e) = n.show() {
                eprintln!("PodBoost: couldn't show a notification: {e}");
            }
        });
    }
}

/// Windows GUI apps have no console: attach to the one that started us so
/// the diagnostic flags (`--probe`…) can print.
pub fn attach_console() {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

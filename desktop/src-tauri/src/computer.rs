//! Computer Use (Wayland) — ported from GLM Desktop.
//! Screenshot via grim (Hyprland/wlroots) or Spectacle (KDE Plasma); keyboard/pointer via
//! wtype + wlrctl (wlroots), or ydotool (KDE Plasma, and fallback on wlroots when wlrctl is
//! unavailable). Disabled by default; every action can require user approval.
use crate::models::*;
use crate::store::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const TOOL_TIMEOUT: Duration = Duration::from_secs(5);
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputerAction {
    CursorMove { x: i64, y: i64 },
    Click { button: String },
    TypeText { text: String },
    PressKey { keys: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputBackend {
    Wlroots,
    Ydotool,
}

impl InputBackend {
    pub fn name(&self) -> &'static str {
        match self {
            InputBackend::Wlroots => "wlroots",
            InputBackend::Ydotool => "ydotool",
        }
    }
}

pub fn is_computer_tool(name: &str) -> bool {
    matches!(
        name,
        "screenshot" | "cursor_move" | "click" | "type_text" | "press_key"
    )
}

/// Maps MCP/REST tool aliases (`wroom_screenshot`, `screenshot`, ...) to the internal tool name.
pub fn tool_name_short(name: &str) -> Option<&'static str> {
    match name {
        "screenshot" | "wroom_screenshot" => Some("screenshot"),
        "cursor_move" | "wroom_cursor_move" => Some("cursor_move"),
        "click" | "wroom_click" => Some("click"),
        "type_text" | "wroom_type_text" => Some("type_text"),
        "press_key" | "wroom_press_key" => Some("press_key"),
        _ => None,
    }
}

fn has_binary(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|entry| entry.join(name).is_file()))
        .unwrap_or(false)
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn is_kde_plasma_from(kde_session: bool, desktop: &str) -> bool {
    kde_session
        || desktop.split(':').any(|part| {
            matches!(
                part.trim().to_ascii_lowercase().as_str(),
                "kde" | "plasma" | "kde-plasma"
            )
        })
}

pub fn is_kde_plasma() -> bool {
    is_kde_plasma_from(
        std::env::var_os("KDE_FULL_SESSION").is_some(),
        &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
    )
}

pub fn desktop_name() -> String {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if is_kde_plasma() {
        return "KDE Plasma".to_string();
    }
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
        || desktop.to_ascii_lowercase().contains("hyprland")
    {
        return "Hyprland".to_string();
    }
    let trimmed = desktop.trim();
    if trimmed.is_empty() {
        "Linux".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Fullscreen screenshot command for the compositor (pure, testable without a session).
pub fn screenshot_command_for(kde: bool, output: &str) -> (String, Vec<String>) {
    if kde {
        (
            "spectacle".to_string(),
            vec![
                "-b".into(),
                "-n".into(),
                "-f".into(),
                "-o".into(),
                output.to_string(),
            ],
        )
    } else {
        ("grim".to_string(), vec![output.to_string()])
    }
}

pub fn screenshot_command(output: &str) -> (String, Vec<String>) {
    screenshot_command_for(is_kde_plasma(), output)
}

/// Pure environment validators (ported from GLM Desktop).
pub fn screenshot_environment_error(
    wayland: bool,
    kde: bool,
    spectacle: bool,
    grim: bool,
) -> Option<String> {
    if !wayland {
        return Some("Computer Use nécessite une session Wayland (X11 non pris en charge).".into());
    }
    if kde {
        if !spectacle {
            return Some("spectacle introuvable : installez-le (pacman -S spectacle) pour les captures sous KDE Plasma.".into());
        }
        return None;
    }
    if !grim {
        return Some("grim introuvable : installez-le (pacman -S grim).".into());
    }
    None
}

/// Choose the input backend. wlroots uses wtype + wlrctl; KDE uses ydotool; on wlroots,
/// ydotool is accepted as a fallback when wlrctl is not installed.
pub fn choose_input_backend(
    wayland: bool,
    kde: bool,
    wtype: bool,
    wlrctl: bool,
    ydotool: bool,
) -> Result<InputBackend, String> {
    if !wayland {
        return Err("Computer Use nécessite une session Wayland (X11 non pris en charge).".into());
    }
    if kde {
        if !ydotool {
            return Err(
                "ydotool introuvable : installez-le (pacman -S ydotool) pour le clavier et le pointeur sous KDE Plasma. Il faut aussi autoriser /dev/uinput (groupe input ou règle udev) et lancer ydotoold.".into(),
            );
        }
        return Ok(InputBackend::Ydotool);
    }
    if wtype && wlrctl {
        return Ok(InputBackend::Wlroots);
    }
    if ydotool {
        return Ok(InputBackend::Ydotool);
    }
    if !wtype {
        return Err(
            "wtype introuvable : installez-le (pacman -S wtype), ou installez ydotool.".into(),
        );
    }
    Err("wlrctl introuvable pour le pointeur : installez-le (pacman -S wlrctl), ou installez ydotool.".into())
}

pub fn input_backend() -> Result<InputBackend, String> {
    choose_input_backend(
        is_wayland(),
        is_kde_plasma(),
        has_binary("wtype"),
        has_binary("wlrctl"),
        has_binary("ydotool"),
    )
}

fn ydotool_socket_running() -> bool {
    let runtime = std::env::var("XDG_RUNTIME_DIR")
        .unwrap_or_else(|_| format!("/run/user/{}", uid_fallback()));
    std::path::Path::new(&runtime)
        .join(".ydotool_socket")
        .exists()
        || std::path::Path::new("/tmp/.ydotool_socket").exists()
}

fn uid_fallback() -> u32 {
    // /run/user/<uid> detection without extra crates.
    std::env::var("UID")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000)
}

fn uinput_accessible() -> bool {
    std::path::Path::new("/dev/uinput").exists()
}

pub fn status() -> Value {
    let wayland = is_wayland();
    let kde = is_kde_plasma();
    let has_grim = has_binary("grim");
    let has_spectacle = has_binary("spectacle");
    let has_wtype = has_binary("wtype");
    let has_wlrctl = has_binary("wlrctl");
    let has_ydotool = has_binary("ydotool");
    let shot_error = screenshot_environment_error(wayland, kde, has_spectacle, has_grim);
    let backend = choose_input_backend(wayland, kde, has_wtype, has_wlrctl, has_ydotool);
    let input_error = backend.clone().err();
    let backend_name = backend.as_ref().map(|b| b.name()).unwrap_or("none");
    json!({
        "wayland": wayland,
        "desktop": desktop_name(),
        "kde": kde,
        "screenshotTool": if kde { "spectacle" } else { "grim" },
        "canScreenshot": shot_error.is_none(),
        "screenshotError": shot_error,
        "inputBackend": backend_name,
        "canInput": input_error.is_none(),
        "inputError": input_error,
        "hasGrim": has_grim,
        "hasSpectacle": has_spectacle,
        "hasWtype": has_wtype,
        "hasWlrctl": has_wlrctl,
        "hasYdotool": has_ydotool,
        "ydotooldRunning": ydotool_socket_running(),
        "uinputAccessible": uinput_accessible(),
    })
}

/// Status plus the persisted settings and the screenshot folder, for the settings screen and agents.
pub fn status_with(enabled: bool, scope: String, paths: &AppPaths) -> Value {
    let mut value = status();
    if let Some(obj) = value.as_object_mut() {
        obj.insert("enabled".into(), json!(enabled));
        obj.insert("scope".into(), json!(scope));
        obj.insert(
            "screenshotsDir".into(),
            json!(paths
                .data_dir
                .join("screenshots")
                .to_string_lossy()
                .to_string()),
        );
    }
    value
}

pub fn validate_screenshot_environment() -> Result<(), String> {
    let wayland = is_wayland();
    let kde = is_kde_plasma();
    match screenshot_environment_error(wayland, kde, has_binary("spectacle"), has_binary("grim")) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Parses `hyprctl cursorpos` output ("620, 761") into (x, y).
pub fn parse_cursor_position(text: &str) -> Option<(f64, f64)> {
    let (x, y) = text.trim().split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// Current pointer position on Hyprland (wlrctl only moves relatively, so absolute moves need the origin).
fn current_cursor_position() -> Option<(f64, f64)> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() || !has_binary("hyprctl") {
        return None;
    }
    let out = std::process::Command::new("hyprctl")
        .arg("cursorpos")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_cursor_position(&String::from_utf8_lossy(&out.stdout))
}

fn format_delta(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

fn build_wlroots_command(
    action: &ComputerAction,
    cursor_pos: Option<(f64, f64)>,
) -> Result<(String, Vec<String>, Option<String>), String> {
    match action {
        ComputerAction::TypeText { text } => {
            if text.is_empty() {
                return Err("Texte vide.".into());
            }
            Ok((
                "wtype".to_string(),
                vec!["--".to_string(), text.clone()],
                None,
            ))
        }
        ComputerAction::CursorMove { x, y } => {
            // `wlrctl pointer move dx dy` is relative: compute the delta from the current pointer position.
            let (cx, cy) = cursor_pos.ok_or_else(|| "Position actuelle du curseur indisponible pour wlrctl (Hyprland/hyprctl requis).".to_string())?;
            let dx = format_delta(*x as f64 - cx);
            let dy = format_delta(*y as f64 - cy);
            Ok((
                "wlrctl".to_string(),
                vec!["pointer".into(), "move".into(), dx, dy],
                None,
            ))
        }
        ComputerAction::Click { button } => {
            let button = match button.trim().to_ascii_lowercase().as_str() {
                "right" => "right",
                "middle" => "middle",
                _ => "left",
            };
            Ok((
                "wlrctl".to_string(),
                vec!["pointer".into(), "click".into(), button.to_string()],
                None,
            ))
        }
        ComputerAction::PressKey { keys } => {
            let (modifiers, key) = parse_combo(keys)?;
            let mut args = Vec::new();
            for m in &modifiers {
                args.push("-M".to_string());
                args.push(wlroots_modifier(m).to_string());
            }
            args.push("-k".to_string());
            args.push(wlroots_key(&key)?);
            for m in modifiers.iter().rev() {
                args.push("-m".to_string());
                args.push(wlroots_modifier(m).to_string());
            }
            Ok(("wtype".to_string(), args, None))
        }
    }
}

fn build_ydotool_command(
    action: &ComputerAction,
) -> Result<(String, Vec<String>, Option<String>), String> {
    match action {
        ComputerAction::TypeText { text } => {
            if text.is_empty() {
                return Err("Texte vide.".into());
            }
            Ok((
                "ydotool".to_string(),
                vec!["type".into(), "-f".into(), "-".into()],
                Some(text.clone()),
            ))
        }
        ComputerAction::CursorMove { x, y } => Ok((
            "ydotool".to_string(),
            vec![
                "mousemove".into(),
                "--absolute".into(),
                x.to_string(),
                y.to_string(),
            ],
            None,
        )),
        ComputerAction::Click { button } => {
            let code = match button.trim().to_ascii_lowercase().as_str() {
                "right" => "0xC1",
                "middle" => "0xC2",
                _ => "0xC0",
            };
            Ok((
                "ydotool".to_string(),
                vec!["click".into(), code.to_string()],
                None,
            ))
        }
        ComputerAction::PressKey { keys } => {
            let (modifiers, key) = parse_combo(keys)?;
            let mut args = vec!["key".to_string()];
            let mut codes = Vec::new();
            for m in &modifiers {
                codes.push(
                    ydotool_modifier(m)
                        .ok_or_else(|| format!("Modificateur non pris en charge : {m}"))?,
                );
            }
            let main =
                ydotool_key(&key).ok_or_else(|| format!("Touche non prise en charge : {key}"))?;
            for code in &codes {
                args.push(format!("{code}:1"));
            }
            args.push(format!("{main}:1"));
            args.push(format!("{main}:0"));
            for code in codes.iter().rev() {
                args.push(format!("{code}:0"));
            }
            Ok(("ydotool".to_string(), args, None))
        }
    }
}

pub fn build_command_for_with_cursor(
    action: &ComputerAction,
    backend: InputBackend,
    cursor_pos: Option<(f64, f64)>,
) -> Result<(String, Vec<String>, Option<String>), String> {
    match backend {
        InputBackend::Wlroots => build_wlroots_command(action, cursor_pos),
        InputBackend::Ydotool => build_ydotool_command(action),
    }
}

pub fn build_command_for(
    action: &ComputerAction,
    backend: InputBackend,
) -> Result<(String, Vec<String>, Option<String>), String> {
    build_command_for_with_cursor(action, backend, None)
}

fn parse_combo(keys: &str) -> Result<(Vec<String>, String), String> {
    let parts: Vec<String> = keys
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("Combinaison de touches vide.".into());
    }
    let mut modifiers = Vec::new();
    let mut main = Vec::new();
    for part in parts {
        if is_modifier(&part) {
            modifiers.push(part);
        } else {
            main.push(part);
        }
    }
    if main.len() != 1 {
        return Err(
            "Combinaison invalide : une seule touche principale est attendue (ex. `ctrl+l`)."
                .into(),
        );
    }
    Ok((modifiers, main.remove(0)))
}

fn is_modifier(part: &str) -> bool {
    matches!(
        part,
        "ctrl" | "control" | "shift" | "alt" | "altgr" | "super" | "meta" | "win" | "logo"
    )
}

fn wlroots_modifier(modifier: &str) -> &'static str {
    match modifier {
        "control" => "ctrl",
        "super" | "meta" | "win" | "logo" => "logo",
        "altgr" => "altgr",
        "shift" => "shift",
        "alt" => "alt",
        _ => "ctrl",
    }
}

fn ydotool_modifier(modifier: &str) -> Option<u32> {
    Some(match modifier {
        "ctrl" | "control" => 29,
        "shift" => 42,
        "alt" | "altgr" => 56,
        "super" | "meta" | "win" | "logo" => 125,
        _ => return None,
    })
}

fn wlroots_key(key: &str) -> Result<String, String> {
    Ok(match key {
        "enter" | "return" => "Return".to_string(),
        "tab" => "Tab".to_string(),
        "esc" | "escape" => "Escape".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "space" => "space".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" | "pgup" => "Prior".to_string(),
        "pagedown" | "pgdn" => "Next".to_string(),
        "insert" => "Insert".to_string(),
        "capslock" => "Caps_Lock".to_string(),
        key if key.chars().count() == 1 => key.to_string(),
        key if key.starts_with('f') && key[1..].parse::<u8>().is_ok() => {
            let number: u8 = key[1..].parse().map_err(|_| "touche F invalide")?;
            if (1..=12).contains(&number) {
                format!("F{number}")
            } else {
                return Err(format!("Touche non prise en charge : {key}"));
            }
        }
        _ => return Err(format!("Touche non prise en charge : {key}")),
    })
}

fn ydotool_key(key: &str) -> Option<u32> {
    let code = match key {
        "esc" | "escape" => 1,
        "1" => 2,
        "2" => 3,
        "3" => 4,
        "4" => 5,
        "5" => 6,
        "6" => 7,
        "7" => 8,
        "8" => 9,
        "9" => 10,
        "0" => 11,
        "minus" => 12,
        "equal" => 13,
        "backspace" => 14,
        "tab" => 15,
        "q" => 16,
        "w" => 17,
        "e" => 18,
        "r" => 19,
        "t" => 20,
        "y" => 21,
        "u" => 22,
        "i" => 23,
        "o" => 24,
        "p" => 25,
        "leftbrace" | "[" => 26,
        "rightbrace" | "]" => 27,
        "enter" | "return" => 28,
        "a" => 30,
        "s" => 31,
        "d" => 32,
        "f" => 33,
        "g" => 34,
        "h" => 35,
        "j" => 36,
        "k" => 37,
        "l" => 38,
        "semicolon" | ";" => 39,
        "apostrophe" | "'" => 40,
        "grave" | "`" => 41,
        "backslash" | "\\" => 43,
        "z" => 44,
        "x" => 45,
        "c" => 46,
        "v" => 47,
        "b" => 48,
        "n" => 49,
        "m" => 50,
        "comma" | "," => 51,
        "dot" | "." => 52,
        "slash" | "/" => 53,
        "space" => 57,
        "capslock" => 58,
        "f1" => 59,
        "f2" => 60,
        "f3" => 61,
        "f4" => 62,
        "f5" => 63,
        "f6" => 64,
        "f7" => 65,
        "f8" => 66,
        "f9" => 67,
        "f10" => 68,
        "f11" => 87,
        "f12" => 88,
        "home" => 102,
        "up" => 103,
        "pageup" | "pgup" => 104,
        "left" => 105,
        "right" => 106,
        "end" => 107,
        "down" => 108,
        "pagedown" | "pgdn" => 109,
        "insert" => 110,
        "delete" | "del" => 111,
        _ => return None,
    };
    Some(code)
}

pub async fn execute(action: ComputerAction) -> Result<String, String> {
    let mut backend = input_backend()?;
    let mut cursor_pos: Option<(f64, f64)> = None;
    if let ComputerAction::CursorMove { x, y } = &action {
        if backend == InputBackend::Wlroots {
            match current_cursor_position() {
                Some(pos) => {
                    if (pos.0 - *x as f64).abs() < 0.5 && (pos.1 - *y as f64).abs() < 0.5 {
                        return Ok(format!("Curseur déjà en ({x}, {y})."));
                    }
                    cursor_pos = Some(pos);
                }
                None if has_binary("ydotool") => {
                    // wlrctl only moves relatively and no compositor query is available: ydotool handles absolute moves.
                    backend = InputBackend::Ydotool;
                }
                None => {
                    return Err("Déplacement absolu du curseur indisponible : hyprctl (Hyprland) ou ydotool requis.".into());
                }
            }
        }
    }
    let (program, args, stdin_text) = build_command_for_with_cursor(&action, backend, cursor_pos)?;
    let mut process = tokio::process::Command::new(&program);
    process
        .args(&args)
        .stdin(if stdin_text.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = process
        .spawn()
        .map_err(|error| format!("Exécution {program} impossible : {error}"))?;
    if let Some(text) = stdin_text {
        if let Some(mut stdin) = child.stdin.take() {
            use tokio::io::AsyncWriteExt;
            stdin
                .write_all(text.as_bytes())
                .await
                .map_err(|error| format!("Écriture stdin {program} : {error}"))?;
        }
    }
    let output = tokio::time::timeout(TOOL_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| {
            format!(
                "{program} interrompu après {} s (timeout).",
                TOOL_TIMEOUT.as_secs()
            )
        })?
        .map_err(|error| format!("Exécution {program} impossible : {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let hint = if program == "ydotool" {
            " — vérifie que ydotoold est lancé et que /dev/uinput est accessible (groupe input ou règle udev)."
        } else {
            ""
        };
        return Err(format!(
            "{program} a échoué (code {:?}) : {}{hint}",
            output.status.code(),
            stderr.chars().take(300).collect::<String>()
        ));
    }
    Ok(match action {
        ComputerAction::TypeText { text } => {
            format!("Texte saisi ({} caractère(s)).", text.chars().count())
        }
        ComputerAction::CursorMove { x, y } => format!("Curseur déplacé vers ({x}, {y})."),
        ComputerAction::Click { button } => format!("Clic {button} envoyé."),
        ComputerAction::PressKey { keys } => format!("Touches envoyées : {keys}."),
    })
}

/// Resolves the screenshot output file inside the app's screenshots folder (rejects path traversal).
pub fn resolve_screenshot_path(
    paths: &AppPaths,
    requested: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    let dir = paths.data_dir.join("screenshots");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Impossible de créer le dossier des captures : {e}"))?;
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(dir.join(format!("computer-{}.png", now_ms()))),
        Some(raw) => {
            let p = std::path::Path::new(raw);
            if p.is_absolute() {
                let norm: std::path::PathBuf = p.components().collect();
                if norm.starts_with(&dir) && norm.extension().is_some() {
                    Ok(norm)
                } else {
                    Err("Chemin de capture refusé : la capture doit rester dans le dossier des captures de Wroom.".into())
                }
            } else {
                let mut comps = p.components();
                let first = comps.next();
                let only_one = comps.next().is_none();
                match first {
                    Some(std::path::Component::Normal(name)) if only_one => {
                        let s = name.to_string_lossy();
                        if s.is_empty() || s == "." || s == ".." {
                            return Err("Nom de capture invalide.".into());
                        }
                        Ok(dir.join(name))
                    }
                    _ => Err("Nom de capture invalide (pas de dossier ni de « .. »).".into()),
                }
            }
        }
    }
}

pub async fn screenshot(paths: &AppPaths, requested: Option<&str>) -> Result<String, String> {
    let out = resolve_screenshot_path(paths, requested)?;
    validate_screenshot_environment()?;
    let text = out.to_string_lossy().to_string();
    let (program, args) = screenshot_command(&text);
    let output = tokio::time::timeout(
        Duration::from_secs(20),
        tokio::process::Command::new(&program).args(&args).output(),
    )
    .await
    .map_err(|_| format!("{program} interrompu après 20 s (timeout)."))?
    .map_err(|error| format!("{program} introuvable : {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{program} a échoué ({}) : {}",
            output.status,
            stderr.chars().take(300).collect::<String>()
        ));
    }
    if !out.exists() {
        return Err(format!("{program} n'a produit aucun fichier de capture."));
    }
    Ok(text)
}

/// Captures the current screen and returns a PNG data URL for the approval preview.
pub async fn preview_data_url(paths: &AppPaths) -> Result<String, String> {
    let path = screenshot(paths, Some("approval-preview.png")).await?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Lecture aperçu : {e}"))?;
    use base64::Engine;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Requests user approval in the Wroom window (scope « ask »). Waits up to 120 s.
pub async fn request_approval(
    app: &AppHandle,
    approvals: &Arc<tokio::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>>,
    tool: &str,
    arguments: &Value,
) -> Result<(), String> {
    let id = format!("apr_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let (tx, rx) = tokio::sync::oneshot::channel();
    approvals.lock().await.insert(id.clone(), tx);
    app.state::<crate::store::AppState>()
        .approval_info
        .lock()
        .await
        .insert(id.clone(), json!({"id": id, "kind": "computer", "tool": tool, "arguments": arguments, "taskId": "computer", "site": Value::Null, "createdAt": crate::models::now_ms()}));
    let payload = json!({"id": id, "kind": "computer", "tool": tool, "arguments": arguments, "taskId": "computer", "site": Value::Null});
    crate::agent::alert_approval(app, tool, arguments);
    let _ = app.emit(
        "muse:events",
        &vec![EventItem {
            kind: "computer.approval".into(),
            payload,
            rev: 0,
        }],
    );
    match tokio::time::timeout(APPROVAL_TIMEOUT, rx).await {
        Ok(Ok(true)) => {
            app.state::<crate::store::AppState>()
                .approval_info
                .lock()
                .await
                .remove(&id);
            Ok(())
        }
        Ok(Ok(false)) => {
            app.state::<crate::store::AppState>()
                .approval_info
                .lock()
                .await
                .remove(&id);
            Err("Action Computer Use refusée par l'utilisateur.".into())
        }
        Ok(Err(_)) => {
            app.state::<crate::store::AppState>()
                .approval_info
                .lock()
                .await
                .remove(&id);
            Err("Approbation Computer Use annulée.".into())
        }
        Err(_) => {
            approvals.lock().await.remove(&id);
            app.state::<crate::store::AppState>()
                .approval_info
                .lock()
                .await
                .remove(&id);
            let _ = app.emit(
                "muse:events",
                &vec![EventItem {
                    kind: "approval.resolved".into(),
                    payload: json!({"id": id}),
                    rev: 0,
                }],
            );
            Err("Délai d'approbation Computer Use dépassé (120 s).".into())
        }
    }
}

/// Central entry point used by MCP, REST and the settings test button.
pub async fn run_tool(
    app: &AppHandle,
    db: &Arc<tokio::sync::Mutex<Db>>,
    paths: &AppPaths,
    approvals: &Arc<tokio::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>>,
    tool: &str,
    arguments: &Value,
    skip_approval: bool,
) -> Result<Value, String> {
    if !is_computer_tool(tool) {
        return Err(format!("Outil Computer Use inconnu : {tool}"));
    }
    let (enabled, scope) = {
        let db = db.lock().await;
        (
            db.settings.computer_enabled,
            db.settings.computer_scope.clone(),
        )
    };
    if !enabled {
        return Err("Computer Use est désactivé (Réglages → Computer Use).".into());
    }
    // Parse and validate arguments before asking for approval.
    enum Prepared {
        Shot(Option<String>),
        Action(ComputerAction),
    }
    let prepared = match tool {
        "screenshot" => Prepared::Shot(
            arguments
                .get("path")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        ),
        "cursor_move" => {
            let x = arguments
                .get("x")
                .and_then(|v| v.as_i64())
                .ok_or("x manquant")?;
            let y = arguments
                .get("y")
                .and_then(|v| v.as_i64())
                .ok_or("y manquant")?;
            Prepared::Action(ComputerAction::CursorMove { x, y })
        }
        "click" => Prepared::Action(ComputerAction::Click {
            button: arguments
                .get("button")
                .and_then(|v| v.as_str())
                .unwrap_or("left")
                .to_string(),
        }),
        "press_key" => {
            let keys = arguments
                .get("key")
                .and_then(|v| v.as_str())
                .ok_or("key manquant")?
                .to_string();
            Prepared::Action(ComputerAction::PressKey { keys })
        }
        _ => {
            let text = arguments
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or("text manquant")?
                .to_string();
            Prepared::Action(ComputerAction::TypeText { text })
        }
    };
    if let Prepared::Shot(req) = &prepared {
        let _ = resolve_screenshot_path(paths, req.as_deref())?;
    }
    if let Prepared::Action(a) = &prepared {
        let backend = input_backend()?;
        match (a, backend) {
            (ComputerAction::CursorMove { .. }, InputBackend::Wlroots) => {
                if current_cursor_position().is_none() && !has_binary("ydotool") {
                    return Err("Déplacement absolu du curseur indisponible : hyprctl (Hyprland) ou ydotool requis.".into());
                }
            }
            _ => {
                let _ = build_command_for(a, backend)?;
            }
        }
    }
    if scope != "always" && !skip_approval {
        request_approval(app, approvals, tool, arguments).await?;
    }
    match prepared {
        Prepared::Shot(req) => {
            let path = screenshot(paths, req.as_deref()).await?;
            Ok(json!({"message": format!("Capture enregistrée : {path}"), "path": path}))
        }
        Prepared::Action(action) => {
            let message = execute(action).await?;
            Ok(json!({"message": message}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_wtype_and_pointer_commands() {
        assert_eq!(
            build_command_for(
                &ComputerAction::TypeText {
                    text: "bonjour le monde".into()
                },
                InputBackend::Wlroots
            )
            .unwrap(),
            (
                "wtype".to_string(),
                vec!["--".to_string(), "bonjour le monde".to_string()],
                None
            )
        );
        assert_eq!(
            build_command_for(
                &ComputerAction::TypeText {
                    text: "-option".into()
                },
                InputBackend::Wlroots
            )
            .unwrap()
            .1,
            vec!["--".to_string(), "-option".to_string()]
        );
        assert_eq!(
            build_command_for_with_cursor(
                &ComputerAction::CursorMove { x: 120, y: 340 },
                InputBackend::Wlroots,
                Some((20.0, 40.0))
            )
            .unwrap()
            .1,
            vec!["pointer", "move", "100", "300"]
        );
        let (_, args, _) = build_command_for_with_cursor(
            &ComputerAction::CursorMove { x: 100, y: 300 },
            InputBackend::Wlroots,
            Some((120.5, 299.75)),
        )
        .unwrap();
        assert_eq!(args, vec!["pointer", "move", "-20.5", "0.25"]);
        assert!(build_command_for(
            &ComputerAction::CursorMove { x: 120, y: 340 },
            InputBackend::Wlroots
        )
        .is_err());
        assert_eq!(
            build_command_for(
                &ComputerAction::Click {
                    button: "right".into()
                },
                InputBackend::Wlroots
            )
            .unwrap()
            .1,
            vec!["pointer", "click", "right"]
        );
        assert_eq!(
            build_command_for(
                &ComputerAction::Click {
                    button: "inconnu".into()
                },
                InputBackend::Wlroots
            )
            .unwrap()
            .1,
            vec!["pointer", "click", "left"]
        );
        assert!(build_command_for(
            &ComputerAction::TypeText {
                text: String::new()
            },
            InputBackend::Wlroots
        )
        .is_err());
    }

    #[test]
    fn builds_ydotool_commands() {
        let (program, args, stdin) = build_command_for(
            &ComputerAction::TypeText {
                text: "bonjour\nmonde".into(),
            },
            InputBackend::Ydotool,
        )
        .unwrap();
        assert_eq!(program, "ydotool");
        assert_eq!(args, vec!["type", "-f", "-"]);
        assert_eq!(stdin.as_deref(), Some("bonjour\nmonde"));
        let (_, args, stdin) = build_command_for(
            &ComputerAction::CursorMove { x: 120, y: 340 },
            InputBackend::Ydotool,
        )
        .unwrap();
        assert_eq!(args, vec!["mousemove", "--absolute", "120", "340"]);
        assert!(stdin.is_none());
        let (_, args, _) = build_command_for(
            &ComputerAction::Click {
                button: "right".into(),
            },
            InputBackend::Ydotool,
        )
        .unwrap();
        assert_eq!(args, vec!["click", "0xC1"]);
        let (_, args, _) = build_command_for(
            &ComputerAction::PressKey {
                keys: "ctrl+shift+t".into(),
            },
            InputBackend::Ydotool,
        )
        .unwrap();
        assert_eq!(
            args,
            vec!["key", "29:1", "42:1", "20:1", "20:0", "42:0", "29:0"]
        );
    }

    #[test]
    fn builds_wtype_key_combinations() {
        let (program, args, stdin) = build_command_for(
            &ComputerAction::PressKey {
                keys: "ctrl+l".into(),
            },
            InputBackend::Wlroots,
        )
        .unwrap();
        assert_eq!(program, "wtype");
        assert_eq!(args, vec!["-M", "ctrl", "-k", "l", "-m", "ctrl"]);
        assert!(stdin.is_none());
        assert!(build_command_for(
            &ComputerAction::PressKey {
                keys: "ctrl+shift+a+b".into()
            },
            InputBackend::Wlroots
        )
        .is_err());
        assert!(build_command_for(
            &ComputerAction::PressKey { keys: "f13".into() },
            InputBackend::Wlroots
        )
        .is_err());
        assert!(build_command_for(
            &ComputerAction::PressKey {
                keys: "enter".into()
            },
            InputBackend::Wlroots
        )
        .is_ok());
    }

    #[test]
    fn reports_x11_and_missing_tools_clearly() {
        assert!(choose_input_backend(true, false, true, true, false).is_ok());
        assert!(choose_input_backend(false, false, true, true, false)
            .unwrap_err()
            .contains("Wayland"));
        assert!(choose_input_backend(true, false, false, true, false)
            .unwrap_err()
            .contains("wtype"));
        assert!(choose_input_backend(true, false, true, false, false)
            .unwrap_err()
            .contains("wlrctl"));
        // Fallback ydotool when wlrctl is missing (Hyprland without wlrctl).
        assert_eq!(
            choose_input_backend(true, false, true, false, true).unwrap(),
            InputBackend::Ydotool
        );
        assert!(screenshot_environment_error(true, false, false, true).is_none());
        assert!(screenshot_environment_error(true, false, false, false)
            .unwrap()
            .contains("grim"));
        assert!(screenshot_environment_error(false, false, true, true)
            .unwrap()
            .contains("Wayland"));
    }

    #[test]
    fn adapts_kde_plasma_capture_and_requires_ydotool() {
        assert!(screenshot_environment_error(true, true, true, false).is_none());
        assert!(screenshot_environment_error(true, true, false, true)
            .unwrap()
            .contains("spectacle"));
        assert_eq!(
            choose_input_backend(true, true, false, false, true).unwrap(),
            InputBackend::Ydotool
        );
        assert!(choose_input_backend(true, true, false, false, false)
            .unwrap_err()
            .contains("ydotool"));
        assert_eq!(
            screenshot_command_for(true, "/tmp/out.png"),
            (
                "spectacle".to_string(),
                vec![
                    "-b".to_string(),
                    "-n".to_string(),
                    "-f".to_string(),
                    "-o".to_string(),
                    "/tmp/out.png".to_string()
                ]
            )
        );
        assert_eq!(
            screenshot_command_for(false, "/tmp/out.png"),
            ("grim".to_string(), vec!["/tmp/out.png".to_string()])
        );
        assert!(is_kde_plasma_from(false, "KDE:Plasma"));
        assert!(is_kde_plasma_from(false, "plasma"));
        assert!(!is_kde_plasma_from(false, "Hyprland"));
        assert!(is_kde_plasma_from(true, "Hyprland"));
    }

    #[test]
    fn screenshot_paths_are_confined_to_screenshots_dir() {
        let base = std::env::temp_dir().join(format!("wroom-computer-test-{}", std::process::id()));
        let paths = AppPaths {
            db_file: base.join("state.json"),
            refs_dir: base.join("refs"),
            thumbs_dir: base.join("thumbs"),
            employees_dir: base.join("employees"),
            profiles_dir: base.join("profiles"),
            logs_dir: base.join("logs"),
            data_dir: base.clone(),
        };
        let dir = base.join("screenshots");
        let auto = resolve_screenshot_path(&paths, None).unwrap();
        assert!(auto.starts_with(&dir));
        let named = resolve_screenshot_path(&paths, Some("test.png")).unwrap();
        assert_eq!(named, dir.join("test.png"));
        assert!(resolve_screenshot_path(&paths, Some("../escape.png")).is_err());
        assert!(resolve_screenshot_path(&paths, Some("sub/escape.png")).is_err());
        assert!(resolve_screenshot_path(&paths, Some("/etc/passwd")).is_err());
        let absolute_ok = dir.join("ok.png").to_string_lossy().to_string();
        assert_eq!(
            resolve_screenshot_path(&paths, Some(&absolute_ok)).unwrap(),
            dir.join("ok.png")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_hyprland_cursor_position() {
        assert_eq!(parse_cursor_position("620, 761\n"), Some((620.0, 761.0)));
        assert_eq!(
            parse_cursor_position("620.5, 761.25"),
            Some((620.5, 761.25))
        );
        assert_eq!(parse_cursor_position("garbage"), None);
        assert_eq!(parse_cursor_position("12"), None);
    }

    #[test]
    fn computer_tools_are_recognized() {
        for tool in [
            "screenshot",
            "cursor_move",
            "click",
            "type_text",
            "press_key",
        ] {
            assert!(is_computer_tool(tool));
        }
        assert!(!is_computer_tool("read_file"));
        assert_eq!(tool_name_short("wroom_screenshot"), Some("screenshot"));
        assert_eq!(tool_name_short("screenshot"), Some("screenshot"));
        assert_eq!(tool_name_short("wroom_press_key"), Some("press_key"));
        assert_eq!(tool_name_short("wroom_generate"), None);
    }
}

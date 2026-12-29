//! Ecosystem theme sync for `mako` (`~/.config/mako/config`) and `anyrun`
//! (`~/.config/anyrun/style.css`).

use std::{env, fs, path::PathBuf};

use super::theme::{mix, Theme};

const ANYRUN_START: &str = "/* lintel-sync-start */";
const ANYRUN_END: &str = "/* lintel-sync-end */";

#[inline]
fn hex6(argb: u32) -> String {
    format!("#{:06x}", argb & 0x00FF_FFFF)
}

#[inline]
fn rgb(argb: u32) -> (u32, u32, u32) {
    ((argb >> 16) & 0xFF, (argb >> 8) & 0xFF, argb & 0xFF)
}

/// Update palette lines inside an existing mako config without touching unrelated rules.
pub fn sync_mako_str(existing: &str, theme: &Theme, opacity: u8) -> String {
    let op = opacity.clamp(10, 100);
    let alpha = ((u32::from(op) * 255 + 50) / 100) as u8;
    let bg_hex = hex6(theme.bg);
    let bg_rgba = format!("{bg_hex}{alpha:02x}");
    let text_hex = hex6(theme.text);
    let dim_hex = hex6(theme.dim);
    let border_hex = hex6(theme.border);
    let border_low = hex6(mix(theme.border, theme.bg, 70));
    let accent_hex = hex6(theme.accent);
    let err_hex = hex6(theme.err);
    let progress_hex = format!("{accent_hex}33");

    let mut section = String::new();
    let mut out = String::with_capacity(existing.len() + 64);

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.to_ascii_lowercase();
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let updated = if section.is_empty() {
            if trimmed.starts_with("background-color=") {
                format!("background-color={bg_rgba}")
            } else if trimmed.starts_with("text-color=") {
                format!("text-color={text_hex}")
            } else if trimmed.starts_with("border-color=") {
                format!("border-color={border_hex}")
            } else if trimmed.starts_with("progress-color=") {
                format!("progress-color=over {progress_hex}")
            } else if trimmed.starts_with("format=") && trimmed.contains("%b") {
                format!(
                    "format=<span foreground=\"{accent_hex}\" size=\"8192\">%a</span>\\n<span foreground=\"{text_hex}\" size=\"11264\" weight=\"bold\">%s</span>\\n<span foreground=\"{dim_hex}\" size=\"9728\">%b</span>"
                )
            } else {
                line.to_string()
            }
        } else if section == "[urgency=low]" {
            if trimmed.starts_with("border-color=") {
                format!("border-color={border_low}")
            } else if trimmed.starts_with("text-color=") {
                format!("text-color={dim_hex}")
            } else {
                line.to_string()
            }
        } else if section == "[urgency=normal]" {
            if trimmed.starts_with("border-color=") {
                format!("border-color={border_hex}")
            } else {
                line.to_string()
            }
        } else if section == "[urgency=critical]" {
            if trimmed.starts_with("border-color=") {
                format!("border-color={err_hex}")
            } else {
                line.to_string()
            }
        } else if section == "[body=\"\"]" && trimmed.starts_with("format=") {
            format!(
                "format=<span foreground=\"{accent_hex}\" size=\"8192\">%a</span>\\n<span foreground=\"{text_hex}\" size=\"11264\" weight=\"bold\">%s</span>"
            )
        } else if section == "[hidden]" && trimmed.starts_with("format=") {
            format!("format=<span foreground=\"{dim_hex}\" size=\"9216\">+%h thông báo khác</span>")
        } else {
            line.to_string()
        };

        out.push_str(&updated);
        out.push('\n');
    }

    out
}

/// Replace or append a marked CSS override block inside `anyrun/style.css`.
pub fn sync_anyrun_str(existing: &str, theme: &Theme, opacity: u8) -> String {
    let op = f32::from(opacity.clamp(10, 100)) / 100.0;
    let (br, bg, bb) = rgb(theme.bg);
    let (pr, pg, pb) = rgb(theme.pane_bg());
    let (sr, sg, sb) = rgb(theme.panel);
    let border = hex6(theme.border);
    let border_lo = hex6(mix(theme.border, theme.bg, 70));
    let text = hex6(theme.text);
    let dim = hex6(theme.dim);
    let accent = hex6(theme.accent);
    let desc_sel = hex6(mix(theme.text, theme.dim, 55));

    let block = format!(
        "{ANYRUN_START}\n\
box.main {{\n  background-color: rgba({br}, {bg}, {bb}, {op:.2});\n  border-color: {border};\n}}\n\
text {{\n  color: {text};\n  caret-color: {accent};\n}}\n\
box.plugin {{\n  border-top-color: {border_lo};\n}}\n\
box.plugin.info {{\n  border-right-color: {border_lo};\n  background-color: rgba({pr}, {pg}, {pb}, 0.65);\n}}\n\
label.plugin.info {{\n  color: {dim};\n}}\n\
row.match:hover {{\n  background-color: rgba({sr}, {sg}, {sb}, 0.75);\n}}\n\
row.match:selected {{\n  background-color: {};\n  border-color: {border};\n  border-left: 3px solid {accent};\n}}\n\
row.match:selected label.match.title {{\n  color: {accent};\n}}\n\
row.match:selected label.match.description {{\n  color: {desc_sel};\n}}\n\
label.match.title {{\n  color: {text};\n}}\n\
label.match.description {{\n  color: {dim};\n}}\n\
{ANYRUN_END}\n",
        hex6(theme.panel)
    );

    if let (Some(start), Some(end)) = (existing.find(ANYRUN_START), existing.find(ANYRUN_END)) {
        if end >= start {
            let after = end + ANYRUN_END.len();
            let tail = existing[after..].strip_prefix('\n').unwrap_or(&existing[after..]);
            let prefix = existing[..start].trim_end_matches('\n');
            if prefix.is_empty() {
                return format!("{block}{tail}");
            }
            return format!("{prefix}\n\n{block}{tail}");
        }
    }

    let trimmed = existing.trim_end();
    if trimmed.is_empty() {
        block
    } else {
        format!("{trimmed}\n\n{block}")
    }
}

fn xdg_config_dir() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg));
        }
    }
    env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
}

fn write_atomic(path: &PathBuf, content: &str) -> Result<(), std::io::Error> {
    let tmp = path.with_extension("lintel.tmp");
    fs::write(&tmp, content)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Apply theme sync to enabled targets and return a short status toast.
pub fn apply_ecosystem_sync(
    theme: &Theme,
    opacity: u8,
    do_mako: bool,
    do_anyrun: bool,
) -> &'static str {
    if !do_mako && !do_anyrun {
        return "SYNC DISABLED";
    }
    let Some(cfg_dir) = xdg_config_dir() else {
        return "SYNC FAILED";
    };

    let mut mako_ok = false;
    let mut anyrun_ok = false;
    let mut any_err = false;

    if do_mako {
        let path = cfg_dir.join("mako").join("config");
        match fs::read_to_string(&path) {
            Ok(raw) => {
                let next = sync_mako_str(&raw, theme, opacity);
                match write_atomic(&path, &next) {
                    Ok(()) => {
                        crate::spawn::detached(&["makoctl", "reload"]);
                        mako_ok = true;
                    }
                    Err(err) => {
                        eprintln!("lintel: mako sync write failed: {err}");
                        any_err = true;
                    }
                }
            }
            Err(err) => {
                eprintln!("lintel: mako sync skipped ({}): {err}", path.display());
                any_err = true;
            }
        }
    }

    if do_anyrun {
        let path = cfg_dir.join("anyrun").join("style.css");
        match fs::read_to_string(&path) {
            Ok(raw) => {
                let next = sync_anyrun_str(&raw, theme, opacity);
                match write_atomic(&path, &next) {
                    Ok(()) => anyrun_ok = true,
                    Err(err) => {
                        eprintln!("lintel: anyrun sync write failed: {err}");
                        any_err = true;
                    }
                }
            }
            Err(err) => {
                eprintln!("lintel: anyrun sync skipped ({}): {err}", path.display());
                any_err = true;
            }
        }
    }

    match (mako_ok, anyrun_ok, any_err) {
        (true, true, _) => "SYNCED MAKO + ANYRUN",
        (true, false, false) => "SYNCED MAKO",
        (false, true, false) => "SYNCED ANYRUN",
        (true, false, true) => "SYNCED MAKO (ANYRUN ERR)",
        (false, true, true) => "SYNCED ANYRUN (MAKO ERR)",
        (false, false, _) => "SYNC FAILED",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mako_sync_updates_palette_preserves_dnd_and_is_idempotent() {
        let src = "\
sort=-time
background-color=#101010e6
text-color=#d6d6d6
border-color=#363636
progress-color=over #d6c2b333
format=<span foreground=\"#d6c2b3\" size=\"8192\">%a</span>\\n<span foreground=\"#d6d6d6\" size=\"11264\" weight=\"bold\">%s</span>\\n<span foreground=\"#848484\" size=\"9728\">%b</span>

[urgency=low]
border-color=#262626
text-color=#848484

[urgency=critical]
border-color=#d47a7a

[mode=dnd]
invisible=1
";
        let light = Theme::seoulbones_light();
        let once = sync_mako_str(src, &light, 90);
        let twice = sync_mako_str(&once, &light, 90);
        assert_eq!(once, twice, "mako sync must be idempotent");
        assert!(once.contains("background-color=#e2e2e2e6"));
        assert!(once.contains("text-color=#555555"));
        assert!(once.contains("border-color=#be3c6d"));
        assert!(once.contains("[mode=dnd]\ninvisible=1"));
        assert!(once.contains("sort=-time"));
    }

    #[test]
    fn anyrun_sync_replaces_marked_block_idempotently() {
        let src = "box.main { border-radius: 0px; }\n";
        let vesper = Theme::vesper();
        let once = sync_anyrun_str(src, &vesper, 95);
        let twice = sync_anyrun_str(&once, &vesper, 95);
        assert_eq!(once, twice, "anyrun sync must be idempotent");
        assert!(once.starts_with("box.main { border-radius: 0px; }"));
        assert!(once.contains("rgba(16, 16, 16, 0.95)"));
        assert!(once.contains("caret-color: #d6c2b3;"));
        assert_eq!(once.matches(ANYRUN_START).count(), 1);
    }
}

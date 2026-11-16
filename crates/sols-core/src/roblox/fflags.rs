//! Read-only check of the running client's FFlags for settings that break screen automation
//! (1 FPS caps, tiny render resolution, UI scale overrides...). Log-only features are unaffected.

use std::path::Path;

use super::process::newest_roblox;

/// Warnings for a ClientAppSettings.json body.
pub fn check_flags_json(json: &str) -> Vec<String> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(json) else {
        return vec!["ClientAppSettings.json could not be parsed.".into()];
    };
    let num = |k: &str| -> Option<f64> {
        map.get(k).and_then(|v| match v {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => s.trim().parse().ok(),
            _ => None,
        })
    };
    let truthy = |k: &str| -> bool {
        map.get(k)
            .map(|v| match v {
                serde_json::Value::Bool(b) => *b,
                serde_json::Value::String(s) => s.eq_ignore_ascii_case("true"),
                _ => false,
            })
            .unwrap_or(false)
    };
    let mut out = Vec::new();
    if let Some(fps) = num("DFIntTaskSchedulerTargetFps")
        && fps < 30.0
    {
        out.push(format!("DFIntTaskSchedulerTargetFps = {fps}: fishing/clicking need at least 30 FPS."));
    }
    if map.contains_key("DFIntDebugDynamicRenderKiloPixels") {
        out.push(
            "DFIntDebugDynamicRenderKiloPixels is set: the game renders at a tiny resolution (OCR/pixel checks fail)."
                .into(),
        );
    }
    if let Some(scale) = num("DFIntUIScale")
        && (scale - 100.0).abs() > 0.5
    {
        out.push(format!("DFIntUIScale = {scale}: UI positions will not match the calibration."));
    }
    if map.contains_key("FIntUIFontScalingPercentage") {
        out.push("FIntUIFontScalingPercentage is set: text size changes break OCR.".into());
    }
    if truthy("DFFlagDisableDPIScale") || truthy("DFFlagDebugOverrideDPIScale") {
        out.push("DPI-scale FFlags are set: UI positions may not match the calibration.".into());
    }
    if truthy("FFlagDebugForceChatDisabled") {
        out.push("FFlagDebugForceChatDisabled = true: chat OCR merchant detection cannot work.".into());
    }
    out
}

/// Check the running client's FFlags: `ClientSettings/ClientAppSettings.json` next to the Roblox
/// executable (Windows and macOS). Returns `None` when Roblox is not running.
#[cfg(not(target_os = "linux"))]
pub fn check_running_client() -> Option<Vec<String>> {
    let proc = newest_roblox()?;
    let exe = proc.exe_path()?;
    let dir = exe.parent()?;
    Some(check_dir(dir))
}

/// Check the running client's FFlags. Sober keeps them in the `fflags` object of its
/// `config.json`. Returns `None` when Sober is not running.
#[cfg(target_os = "linux")]
pub fn check_running_client() -> Option<Vec<String>> {
    newest_roblox()?;
    let path = super::home_dir()
        .join(".var")
        .join("app")
        .join(super::SOBER_APP_ID)
        .join("config")
        .join("sober")
        .join("config.json");
    let text = std::fs::read_to_string(path).ok()?;
    Some(check_sober_config(&text))
}

/// Warnings for the `fflags` object of a Sober `config.json` (none when it has no FFlags).
pub fn check_sober_config(json: &str) -> Vec<String> {
    match serde_json::from_str::<serde_json::Value>(json.trim_start_matches('\u{feff}')) {
        Ok(v) => match v.get("fflags") {
            Some(flags @ serde_json::Value::Object(_)) => check_flags_json(&flags.to_string()),
            _ => Vec::new(),
        },
        Err(_) => Vec::new(),
    }
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn check_dir(dir: &Path) -> Vec<String> {
    let path = dir.join("ClientSettings").join("ClientAppSettings.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => check_flags_json(text.trim_start_matches('\u{feff}')),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags() {
        let w = check_flags_json(
            r#"{"DFIntTaskSchedulerTargetFps":"1","DFIntDebugDynamicRenderKiloPixels":"32","DFIntUIScale":"50","DFFlagDisableDPIScale":"True"}"#,
        );
        assert_eq!(w.len(), 4);
        assert!(check_flags_json(r#"{"DFIntTaskSchedulerTargetFps":"60"}"#).is_empty());
        let sober = r#"{"touch_mode":"off","fflags":{"DFIntTaskSchedulerTargetFps":5}}"#;
        assert_eq!(check_sober_config(sober).len(), 1);
        assert!(check_sober_config(r#"{"touch_mode":"off","fflags":{}}"#).is_empty());
        assert!(check_sober_config(r#"{"touch_mode":"off"}"#).is_empty());
    }
}

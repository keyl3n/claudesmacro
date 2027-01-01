//! What the user has to allow or install before the macro can work.
//!
//! Only Wayland needs this: there a program can't see the screen or use the keyboard and mouse
//! until the user lets it. The steps are done from the Status page, while the macro runs.

/// Something that is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupStep {
    pub text: String,
    /// What the macro can do about it.
    pub action: Option<SetupAction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    /// Let the macro use the input devices (asks for the password).
    AllowInput,
    /// Choose the screen the macro may see.
    ShareScreen,
    /// Install the GNOME extension.
    InstallExtension,
}

impl SetupAction {
    pub fn label(self) -> &'static str {
        match self {
            SetupAction::AllowInput => "Allow keyboard and mouse",
            SetupAction::ShareScreen => "Choose the screen",
            SetupAction::InstallExtension => "Install the extension",
        }
    }
}

/// What is missing right now. Cheap enough to call for every drawn frame.
pub fn steps() -> Vec<SetupStep> {
    #[cfg(target_os = "linux")]
    if super::sys::is_wayland() {
        return super::sys::wayland::steps();
    }
    Vec::new()
}

/// Is the macro without a picture of the screen, because the desktop doesn't share it at the moment? While the macro is
/// `running`, a screen that was lost is asked for again.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn is_blind(running: bool) -> bool {
    #[cfg(target_os = "linux")]
    if super::sys::is_wayland() {
        super::sys::wayland::capture::set_wanted(running);
        return super::sys::wayland::capture::is_blind();
    }
    false
}

/// Do what a step offers. Blocks while the system asks the user; returns what to tell them.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn run(action: SetupAction) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    if super::sys::is_wayland() {
        return super::sys::wayland::run_step(action);
    }
    Err("This system doesn't need it.".into())
}

/// The elevated helper behind [`SetupAction::AllowInput`]: "apply" or "remove". Returns the process
/// exit code.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn run_input_access_helper(mode: &str) -> i32 {
    #[cfg(target_os = "linux")]
    return super::sys::wayland::access::run_helper(mode);
    #[cfg(not(target_os = "linux"))]
    2
}

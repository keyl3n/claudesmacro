//! Code the Linux and macOS backends share.

pub mod elevate;
pub mod ocr;
pub mod process;
pub mod single_instance;

/// Hotkey matching for backends that see every key press themselves (Windows registers the
/// hotkeys with the system instead).
pub mod hotkeys {
    use crate::config::HotkeyConfig;
    use crate::platform::keys::vk_from_name;
    use crate::platform::listener::{ListenerEvent, hotkey_event, hotkey_slots};

    /// The event of the hotkey bound to `vk`, if any.
    pub fn event_for(cfg: &HotkeyConfig, vk: u16) -> Option<ListenerEvent> {
        let id = hotkey_slots(cfg).into_iter().find(|(_, name)| vk_from_name(name) == Some(vk))?.0;
        hotkey_event(id)
    }

    /// A message for every hotkey whose name isn't a key.
    pub fn unknown_names(cfg: &HotkeyConfig) -> Vec<String> {
        hotkey_slots(cfg)
            .into_iter()
            .filter(|(_, name)| !name.trim().is_empty() && vk_from_name(name).is_none())
            .map(|(_, name)| format!("Unknown hotkey name: {name}"))
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::platform::keys::vk_from_name;

        #[test]
        fn matches_hotkeys() {
            let mut cfg = HotkeyConfig::default();
            assert_eq!(event_for(&cfg, vk_from_name("f1").unwrap()), Some(ListenerEvent::Start));
            assert_eq!(event_for(&cfg, vk_from_name("F3").unwrap()), Some(ListenerEvent::Stop));
            assert_eq!(event_for(&cfg, vk_from_name("f8").unwrap()), Some(ListenerEvent::RecordStop));
            assert_eq!(event_for(&cfg, vk_from_name("w").unwrap()), None);
            assert!(unknown_names(&cfg).is_empty());
            cfg.pause = "nope".into();
            cfg.stop = String::new();
            assert_eq!(unknown_names(&cfg), vec!["Unknown hotkey name: nope".to_string()]);
            assert_eq!(event_for(&cfg, vk_from_name("f3").unwrap()), None);
        }
    }
}

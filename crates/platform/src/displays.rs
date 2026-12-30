//! Which screens are on: all of them next to each other, or one alone.
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::Gdi::DISPLAYCONFIG_PATH_MODE_IDX_INVALID;

/// Set on a path that is in use.
const ACTIVE: u32 = 1;

/// A screen that is plugged in, whether or not it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// The graphics adapter and the socket on it.
    pub id: (u32, i32, u32),
    pub name: String,
    pub active: bool,
}

fn id(a: LUID, target: u32) -> (u32, i32, u32) {
    (a.LowPart, a.HighPart, target)
}

/// Every way Windows could drive the screens.
fn paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut n, &mut k) != ERROR_SUCCESS {
            return vec![];
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ALL_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return vec![];
        }
        paths.truncate(n as usize);
        paths.retain(|p| p.targetInfo.targetAvailable.as_bool());
        paths
    }
}

fn name(t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> String {
    unsafe {
        let mut n = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        n.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        n.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
        n.header.adapterId = t.adapterId;
        n.header.id = t.id;
        if DisplayConfigGetDeviceInfo(&mut n.header) == 0 {
            crate::util::text(&n.monitorFriendlyDeviceName)
        } else {
            String::new()
        }
    }
}

/// The screens, each once. A screen without a name of its own is the panel of a laptop.
pub fn list() -> Vec<Display> {
    let mut out: Vec<Display> = vec![];
    for p in paths() {
        let (id, active) = (id(p.targetInfo.adapterId, p.targetInfo.id), p.flags & ACTIVE != 0);
        match out.iter_mut().find(|d| d.id == id) {
            Some(d) => d.active |= active,
            None => out.push(Display { id, name: name(&p.targetInfo), active }),
        }
    }
    out.sort_by_key(|d| d.id);
    out
}

fn set(paths: Option<&[DISPLAYCONFIG_PATH_INFO]>, flags: SET_DISPLAY_CONFIG_FLAGS) -> bool {
    unsafe { SetDisplayConfig(paths, None, flags) == ERROR_SUCCESS.0 as i32 }
}

/// Every screen on, arranged as they were last extended. `check` only asks whether Windows would.
pub fn extend(check: bool) -> bool {
    set(None, SDC_TOPOLOGY_EXTEND | if check { SDC_VALIDATE } else { SDC_APPLY })
}

/// This screen on and the others off. Windows chooses its resolution, as it was last used.
pub fn only(which: (u32, i32, u32), check: bool) -> bool {
    let mut mine: Vec<_> = paths().into_iter().filter(|p| id(p.targetInfo.adapterId, p.targetInfo.id) == which).collect();
    // The way it is driven now comes first.
    mine.sort_by_key(|p| p.flags & ACTIVE == 0);
    mine.into_iter().any(|mut p| {
        p.flags |= ACTIVE;
        p.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        p.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        let how = SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES;
        set(Some(&[p]), how | if check { SDC_VALIDATE } else { SDC_APPLY | SDC_SAVE_TO_DATABASE })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the screens of this computer; changes nothing"]
    fn windows_would_accept_each_choice() {
        let all = list();
        println!("{all:?}");
        assert!(extend(true) || all.len() < 2);
        for d in &all {
            assert!(only(d.id, true), "{d:?}");
        }
    }
}

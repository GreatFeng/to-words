//! Resolve audio sessions to applications. Never persist or blindly reuse a PID.
use anyhow::{Context, Result, bail};
use std::collections::{HashMap, HashSet};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    },
};

pub(crate) struct Target {
    pub(crate) pid: u32,
    handle: HANDLE,
    path: String,
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

impl Target {
    pub(super) fn open(pid: u32) -> Option<Self> {
        if pid == 0 {
            return None;
        }
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let mut target = Self {
            pid,
            handle,
            path: String::new(),
        };
        let mut buffer = vec![0u16; 32768];
        let mut len = buffer.len() as u32;
        if unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        target.path = String::from_utf16(&buffer[..len as usize]).ok()?;
        Some(target)
    }

    pub(crate) fn running(&self) -> bool {
        let mut code = 0;
        unsafe { GetExitCodeProcess(self.handle, &mut code) != 0 && code == 259 }
    }
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> i32 {
    // EnumWindows invokes this synchronously with the caller's set.
    unsafe {
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            (*(data as *mut HashSet<u32>)).insert(pid);
        }
    }
    1
}

fn parents() -> HashMap<u32, u32> {
    let mut parents = HashMap::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return parents;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut found = Process32FirstW(snapshot, &mut entry);
        while found != 0 {
            parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            found = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    parents
}

// Include background players as well as apps which have not played anything yet.
fn applications() -> Result<Vec<Target>> {
    let mut pids = HashSet::<u32>::new();
    unsafe {
        EnumWindows(Some(collect_window), &mut pids as *mut _ as LPARAM);
    }
    let devices =
        wasapi::DeviceEnumerator::new()?.get_device_collection(&wasapi::Direction::Render)?;
    let mut playing = HashSet::new();
    for i in 0..devices.get_nbr_devices()? {
        let Ok(sessions) = devices
            .get_device_at_index(i)
            .and_then(|d| d.get_iaudiosessionmanager())
            .and_then(|manager| manager.get_audiosessionenumerator())
        else {
            continue;
        };
        for j in 0..sessions.get_count().unwrap_or(0) {
            let Ok(session) = sessions.get_session(j) else {
                continue;
            };
            if let Ok(pid) = session.get_process_id() {
                pids.insert(pid);
                if matches!(session.get_state(), Ok(wasapi::SessionState::Active)) {
                    playing.insert(pid);
                }
            }
        }
    }
    let parents = parents();
    let mut apps = Vec::new();
    for pid in pids {
        if pid == std::process::id() {
            continue;
        }
        let Some(mut target) = Target::open(pid) else {
            continue;
        };
        // Chromium renders audio in a utility child. Stop at the executable
        // boundary so an unrelated launcher is never included in capture.
        let mut seen = HashSet::new();
        while seen.insert(target.pid) {
            let Some(parent) = parents.get(&target.pid).and_then(|id| Target::open(*id)) else {
                break;
            };
            if parent.path != target.path {
                break;
            }
            target = parent;
        }
        apps.push((!playing.contains(&pid), target));
    }
    apps.sort_by_key(|(inactive, target)| (*inactive, target.pid));
    let mut unique = HashSet::new();
    Ok(apps
        .into_iter()
        .map(|(_, t)| t)
        .filter(|t| unique.insert(t.path.clone()))
        .collect())
}

pub(crate) fn list() -> Result<Vec<String>> {
    wasapi::initialize_mta().ok()?;
    let result = applications().map(|apps| apps.iter().map(|t| t.path.clone()).collect());
    wasapi::deinitialize();
    result
}

/// Called on the COM-initialized recorder thread. Keep the handle for its lifetime.
pub(crate) fn resolve(path: &str) -> Result<Target> {
    if path.is_empty() {
        bail!("请先选择要识别的程序");
    }
    applications()?
        .into_iter()
        .find(|app| app.path == path && app.running())
        .context("所选程序未运行或无法访问")
}

//! Prevents a second to_words process in the same Windows logon session.

use std::io;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

const MUTEX_NAME: &str = "Local\\com.towords.desktop.single_instance";

pub(crate) struct SingleInstance(HANDLE);

impl SingleInstance {
    pub(crate) fn acquire() -> io::Result<Option<Self>> {
        Self::acquire_named(MUTEX_NAME)
    }

    fn acquire_named(name: &str) -> io::Result<Option<Self>> {
        let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: name is NUL-terminated and remains alive through this call.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // GetLastError must be read before any other Windows API call.
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            // SAFETY: CreateMutexW returned a valid handle owned by this process.
            unsafe { CloseHandle(handle) };
            return Ok(None);
        }
        Ok(Some(Self(handle)))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: this process owns the valid handle until the guard is dropped.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::SingleInstance;

    #[test]
    fn only_one_instance_holds_a_name_at_a_time() {
        let name = format!(
            "Local\\com.towords.desktop.single_instance.test.{}",
            std::process::id()
        );
        let first = SingleInstance::acquire_named(&name).unwrap().unwrap();
        assert!(SingleInstance::acquire_named(&name).unwrap().is_none());
        drop(first);
        assert!(SingleInstance::acquire_named(&name).unwrap().is_some());
    }
}

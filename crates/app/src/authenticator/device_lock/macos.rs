use std::sync::Arc;

use crate::authenticator::device_lock::DeviceLock;

pub fn system() -> Option<Arc<dyn DeviceLock>> {
    #[cfg(unlock_shim)]
    {
        Some(Arc::new(swift::TouchId))
    }
    #[cfg(not(unlock_shim))]
    {
        None
    }
}

#[cfg(unlock_shim)]
mod swift {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::sync::OnceLock;

    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use zeroize::Zeroizing;

    use crate::authenticator::device_lock::{DeviceLock, DeviceRefusal, Readiness};

    const BUNDLED: &CStr = c"@executable_path/../Frameworks/libardia_unlock.dylib";
    const REASON: &CStr = c"unlock your authenticator";
    const ROOM: usize = 4096;

    type Seal = unsafe extern "C" fn(
        *const u8,
        isize,
        *const u8,
        isize,
        *mut u8,
        isize,
        *mut isize,
    ) -> c_int;
    type Open = unsafe extern "C" fn(
        *const u8,
        isize,
        *const u8,
        isize,
        *const c_char,
        *mut u8,
        isize,
        *mut isize,
    ) -> c_int;

    struct Api {
        ready: unsafe extern "C" fn() -> c_int,
        seal: Seal,
        open: Open,
    }

    fn candidates() -> Vec<CString> {
        #[cfg(debug_assertions)]
        if let Ok(built) = CString::new(env!("ARDIA_UNLOCK_DYLIB")) {
            return vec![built, BUNDLED.to_owned()];
        }
        vec![BUNDLED.to_owned()]
    }

    unsafe fn resolve<F: Copy>(handle: *mut c_void, name: &CStr) -> Option<F> {
        assert_eq!(size_of::<F>(), size_of::<*mut c_void>());
        let found = unsafe { libc::dlsym(handle, name.as_ptr()) };
        (!found.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, F>(&found) })
    }

    fn load() -> Option<Api> {
        let flags = libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_FIRST;
        let handle = candidates()
            .iter()
            .map(|path| unsafe { libc::dlopen(path.as_ptr(), flags) })
            .find(|handle| !handle.is_null())?;
        unsafe {
            Some(Api {
                ready: resolve(handle, c"ardia_unlock_ready")?,
                seal: resolve(handle, c"ardia_unlock_seal")?,
                open: resolve(handle, c"ardia_unlock_open")?,
            })
        }
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(load).as_ref()
    }

    fn answered(
        call: impl FnOnce(*mut u8, isize, *mut isize) -> c_int,
    ) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal> {
        let mut out = Zeroizing::new(vec![0u8; ROOM]);
        let mut length = 0isize;
        match call(out.as_mut_ptr(), ROOM as isize, &mut length) {
            0 => {
                let length = usize::try_from(length).unwrap_or(0);
                out.truncate(length);
                Ok(out)
            }
            1 => Err(DeviceRefusal::Cancelled),
            2 => Err(DeviceRefusal::NotNow),
            3 => Err(DeviceRefusal::Changed),
            _ => Err(DeviceRefusal::Failed),
        }
    }

    pub struct TouchId;

    impl DeviceLock for TouchId {
        fn name(&self) -> &'static str {
            "Touch ID"
        }

        fn readiness(&self) -> Readiness {
            match api().map(|api| unsafe { (api.ready)() }) {
                Some(2) => Readiness::Ready,
                Some(1) => Readiness::NotNow,
                _ => Readiness::Absent,
            }
        }

        fn seal(&self, key: &[u8; 32], vault: &str) -> Result<String, DeviceRefusal> {
            let api = api().ok_or(DeviceRefusal::Failed)?;
            let sealed = answered(|out, room, length| unsafe {
                (api.seal)(
                    key.as_ptr(),
                    key.len() as isize,
                    vault.as_ptr(),
                    vault.len() as isize,
                    out,
                    room,
                    length,
                )
            })?;
            Ok(BASE64.encode(&*sealed))
        }

        fn open(&self, sealed: &str, vault: &str) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal> {
            let api = api().ok_or(DeviceRefusal::Failed)?;
            let sealed = BASE64.decode(sealed).map_err(|_| DeviceRefusal::Changed)?;
            answered(|out, room, length| unsafe {
                (api.open)(
                    sealed.as_ptr(),
                    sealed.len() as isize,
                    vault.as_ptr(),
                    vault.len() as isize,
                    REASON.as_ptr(),
                    out,
                    room,
                    length,
                )
            })
        }

        fn forget(&self, _vault: &str) {}
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_helper_loads_and_refuses_what_it_did_not_seal_without_asking() {
            assert!(api().is_some());
            let garbage = BASE64.encode(b"{\"version\":1}");
            assert!(TouchId.open(&garbage, "vault").is_err());
        }
    }
}

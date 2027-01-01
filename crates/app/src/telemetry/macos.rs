pub fn os_version() -> Option<String> {
    sysctl_text(c"kern.osproductversion")
}

pub fn model() -> Option<String> {
    sysctl_text(c"hw.model")
}

fn sysctl_text(name: &std::ffi::CStr) -> Option<String> {
    let mut buffer = [0u8; 64];
    let mut size = buffer.len();
    let ok = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    if ok {
        let text = String::from_utf8_lossy(&buffer[..size])
            .trim_end_matches('\0')
            .trim()
            .to_owned();
        return Some(text).filter(|t| !t.is_empty());
    }
    None
}

pub fn boot_time_ms() -> Option<i64> {
    let name = c"kern.boottime";
    let mut value = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let mut size = std::mem::size_of::<libc::timeval>();
    let ok = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut libc::timeval).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    if ok && value.tv_sec > 0 {
        return Some(value.tv_sec * 1000 + i64::from(value.tv_usec) / 1000);
    }
    None
}

pub fn memory_gb() -> Option<u64> {
    let name = c"hw.memsize";
    let mut value: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    let ok = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut u64).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    if ok && value > 0 {
        return Some(value.div_ceil(1 << 30));
    }
    None
}

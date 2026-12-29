pub fn clear_errno() {
    errno::set_errno(errno::Errno(0));
}

pub fn random_u32() -> u32 {
    uuid::Uuid::new_v4().as_u64_pair().0 as u32
}

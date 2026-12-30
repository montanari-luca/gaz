use std::path::PathBuf;

use crate::error::{CoreError, CoreResult, InvalidReason};

const LONGEST_PATH: usize = 1024;

pub(crate) fn checked_dir(text: &str, field: &str) -> CoreResult<PathBuf> {
    if text.is_empty() || text.len() > LONGEST_PATH || text.contains('\0') {
        return Err(CoreError::invalid(field, InvalidReason::Malformed));
    }
    let path = PathBuf::from(text);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(CoreError::invalid(field, InvalidReason::NotAllowed));
    }
    Ok(path)
}

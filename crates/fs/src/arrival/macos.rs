use std::io;
use std::path::Path;

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSString, NSURL};

pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    crate::atomic::rename_excl_raw(libc::AT_FDCWD, from, libc::AT_FDCWD, to)
}

pub fn mark_from_internet(file: &Path) -> io::Result<()> {
    let path = file.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let is_marked = autoreleasepool(|_| unsafe {
        let properties: Retained<AnyObject> =
            msg_send![objc2::class!(NSMutableDictionary), dictionary];
        let set = |key: &str, value: &AnyObject| {
            let _: () =
                msg_send![&*properties, setObject: value, forKey: &*NSString::from_str(key)];
        };
        let bundle: Retained<AnyObject> = msg_send![objc2::class!(NSBundle), mainBundle];
        let name: Option<Retained<NSString>> = msg_send![
            &*bundle,
            objectForInfoDictionaryKey: &*NSString::from_str("CFBundleName")
        ];
        let identifier: Option<Retained<NSString>> = msg_send![&*bundle, bundleIdentifier];
        let now: Retained<AnyObject> = msg_send![objc2::class!(NSDate), date];
        set(
            "LSQuarantineAgentName",
            &name.unwrap_or_else(|| NSString::from_str("Gaz")),
        );
        set("LSQuarantineTimeStamp", &now);
        set(
            "LSQuarantineType",
            &NSString::from_str("LSQuarantineTypeOtherDownload"),
        );
        if let Some(identifier) = identifier {
            set("LSQuarantineAgentBundleIdentifier", &identifier);
        }
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let done: bool = msg_send![
            &*url,
            setResourceValue: &*properties,
            forKey: &*NSString::from_str("NSURLQuarantinePropertiesKey"),
            error: std::ptr::null_mut::<*mut AnyObject>()
        ];
        done
    });
    is_marked
        .then_some(())
        .ok_or_else(|| io::Error::other("the quarantine mark wasn't set"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_file_is_quarantined_and_stays_so_when_it_moves() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("one.command"), folder.path().join("two"));
        std::fs::write(&from, "echo").unwrap();
        mark_from_internet(&from).unwrap();
        rename_new(&from, &to).unwrap();
        let shown = std::process::Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&to)
            .output()
            .unwrap();
        let mark = String::from_utf8_lossy(&shown.stdout).into_owned();
        assert!(mark.split(';').count() >= 3, "{mark:?}");
        assert!(mark_from_internet(&from).is_err(), "it's gone");
    }
}

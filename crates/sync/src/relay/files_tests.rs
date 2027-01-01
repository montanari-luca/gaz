use std::path::Path;

use super::tests::{Host, keys};
use super::*;
use crate::local_files::{LocalFiles, Received, Refusal};
use crate::vault::{BlobRead, Vault};

const SCOPE: &str = "p:one";

fn files<'a>(vault: &'a Vault, data: &'a Path, home: &Path) -> LocalFiles<'a> {
    LocalFiles {
        vault,
        data_dir: data,
        home: Some(home.to_path_buf()),
    }
}

fn pdf(size: usize) -> Vec<u8> {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    bytes.extend((bytes.len()..size).map(|at| (at / 7 % 251) as u8));
    bytes
}

#[test]
fn a_local_file_of_any_size_opens_on_the_other_device() {
    let keys = keys(31);
    let host = Host::for_keys(&keys);
    let one = host.device(&keys);
    one.create_chain().unwrap();
    let home = tempfile::tempdir().unwrap();
    let (data, theirs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let ours = files(&one, data.path(), home.path());
    let limit = MEDIA_LIMIT - 4096;
    for size in [40, limit, limit + 1, 9_000_000] {
        let place = home.path().join(format!("Report {size}.pdf"));
        std::fs::write(&place, pdf(size)).unwrap();
        let url = Url::from_file_path(&place).unwrap();
        let record = ours.send(SCOPE, url.as_str()).unwrap();
        assert_eq!(record.size, size as u64);
        let two = host.device(&keys);
        let received = files(&two, theirs.path(), home.path()).receive(SCOPE, &record);
        let Received::Here(here) = received else {
            panic!("{size} didn’t arrive");
        };
        let here = Url::parse(&here).unwrap().to_file_path().unwrap();
        assert!(here.starts_with(theirs.path()));
        assert_eq!(std::fs::read(here).unwrap(), pdf(size));
    }
}

#[test]
fn a_file_waits_for_its_last_piece_and_a_spoiled_one_is_refused() {
    let keys = keys(32);
    let host = Host::for_keys(&keys);
    let vault = host.device(&keys);
    vault.create_chain().unwrap();
    let id = "a".repeat(26);
    let bytes = pdf(9_000_000);
    let size = bytes.len() as u64;
    vault.write_blob(SCOPE, &id, &bytes).unwrap();
    let relay = Relay::new(Session::new(&host.address), &keys);
    let tag = keys.scope_tag(&format!("files/{SCOPE}"));
    let pieces = relay.scope(&tag).unwrap();
    assert_eq!(pieces.len(), 3);
    assert!(pieces.iter().all(|(piece, _)| *piece != id));

    let last = keys.tag(&format!("files/{SCOPE}/{id}/2/3"));
    relay.remove(&tag, std::slice::from_ref(&last)).unwrap();
    let read = |id: &str| host.device(&keys).read_blob(SCOPE, id, size);
    assert!(matches!(read(&id), BlobRead::Waiting));

    let spoiled = "b".repeat(26);
    for (n, bytes) in bytes.chunks(MEDIA_LIMIT - 4096).enumerate() {
        let piece = keys.tag(&format!("files/{SCOPE}/{spoiled}/{n}/3"));
        let sealed_for = if n == 1 { &last } else { &piece };
        let sealed = keys.seal(bytes, &tag, sealed_for).unwrap();
        relay.write(&tag, &piece, sealed).unwrap();
    }
    assert!(matches!(read(&spoiled), BlobRead::Refused));
}

#[test]
fn a_file_stays_waiting_while_the_relay_is_away() {
    let keys = keys(33);
    let mut host = Host::for_keys(&keys);
    let vault = host.device(&keys);
    vault.create_chain().unwrap();
    let id = "a".repeat(26);
    vault.write_blob(SCOPE, &id, &pdf(5_000)).unwrap();
    host.stop();
    let vault = host.device(&keys);
    assert!(matches!(
        vault.read_blob(SCOPE, &id, 5_000),
        BlobRead::Waiting
    ));
    let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let place = home.path().join("Report.pdf");
    std::fs::write(&place, pdf(5_000)).unwrap();
    let url = Url::from_file_path(&place).unwrap();
    let sent = files(&vault, data.path(), home.path()).send(SCOPE, url.as_str());
    assert_eq!(sent, Err(Refusal::TryLater));
}

use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorProblem as Problem,
    ExportKind, Phase, Preview, Secret,
};

use super::bench::{Bench, CHEAP, PASSWORD};
use crate::authenticator::desk::Desk;
use crate::authenticator::pictures;

const GITHUB: &str = "otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
const VERCEL: &str = "otpauth://totp/Vercel:ada?secret=GEZDGNBVGY3TQOJQ&issuer=Vercel";
const COUNTER: &str = "otpauth://hotp/Old:ada?secret=GEZDGNBVGY3TQOJQ&issuer=Old&counter=1";

fn open_desk(bench: &Bench) -> Desk {
    let keeper = bench.started();
    keeper.create(PASSWORD, 1).unwrap();
    let desk = Desk::new(keeper, CHEAP);
    desk.refresh_view();
    desk
}

fn read(desk: &Desk, text: &str) -> Preview {
    preview(desk.run(Call::ReadText(Secret::new(text)), 2))
}

fn preview(outcome: Result<Answer, Problem>) -> Preview {
    match outcome {
        Ok(Answer::Preview(preview)) => preview,
        other => panic!("not a preview: {other:?}"),
    }
}

fn import(desk: &Desk, chosen: Vec<usize>) -> (usize, usize) {
    let call = Call::Import {
        chosen,
        trash_file: false,
    };
    match desk.run(call, 3) {
        Ok(Answer::Added { ids, already, .. }) => (ids.len(), already),
        other => panic!("not added: {other:?}"),
    }
}

fn titles(desk: &Desk) -> Vec<String> {
    desk.refresh_view();
    let mut titles: Vec<_> = desk
        .view()
        .entries
        .iter()
        .map(|entry| entry.title.clone())
        .collect();
    titles.sort();
    titles
}

#[test]
fn an_import_shows_what_it_found_and_adds_only_what_was_chosen() {
    let bench = Bench::new();
    let desk = open_desk(&bench);
    let first = read(&desk, GITHUB);
    assert_eq!(first.fresh(), [0]);
    assert_eq!(import(&desk, vec![0]), (1, 0));

    let all = read(&desk, &format!("{GITHUB}\n{VERCEL}\n{VERCEL}\n{COUNTER}"));
    assert_eq!(all.fresh(), [1]);
    assert_eq!(all.skipped.len(), 1);
    assert_eq!(import(&desk, vec![0, 1, 2]), (1, 2));
    assert_eq!(titles(&desk), ["GitHub", "Vercel"]);
    assert_eq!(import(&desk, vec![0]), (0, 0));
}

#[test]
fn nothing_is_read_while_it_is_locked_and_locking_forgets_what_was_read() {
    let bench = Bench::new();
    let desk = open_desk(&bench);
    read(&desk, VERCEL);
    desk.keeper.lock();
    desk.refresh_view();
    assert_eq!(desk.view().phase, Phase::Locked);
    assert_eq!(
        desk.run(Call::ReadText(Secret::new(GITHUB)), 2).err(),
        Some(Problem::Locked)
    );
    let import_locked = Call::Import {
        chosen: vec![0],
        trash_file: false,
    };
    assert_eq!(desk.run(import_locked, 3).err(), Some(Problem::Locked));
    desk.keeper.unlock(PASSWORD).unwrap();
    assert_eq!(import(&desk, vec![0]), (0, 0));
    assert!(titles(&desk).is_empty());
}

#[test]
fn a_backup_needs_its_own_password_and_brings_everything_back() {
    let bench = Bench::new();
    let desk = open_desk(&bench);
    read(&desk, &format!("{GITHUB}\n{VERCEL}"));
    import(&desk, vec![0, 1]);
    let backup = Secret::new("backup password");
    assert_eq!(
        desk.export(ExportKind::Backup, &backup, &backup, 9).err(),
        Some(Problem::WrongPassword)
    );
    let bytes = desk
        .export(ExportKind::Backup, &Secret::new(PASSWORD), &backup, 9)
        .unwrap();
    let written = String::from_utf8_lossy(&bytes);
    assert!(!written.contains("GitHub") && !written.contains("JBSWY3DPEHPK3PXP"));

    let elsewhere = Bench::new();
    let path = elsewhere.dir.path().join("kept.gazbackup");
    std::fs::write(&path, &*bytes).unwrap();
    let other = open_desk(&elsewhere);
    assert!(matches!(other.take_file(&path), Ok(Answer::BackupLocked)));
    let open = |password: &str| {
        let password = Secret::new(password);
        other.run(Call::OpenBackup { password }, 2)
    };
    assert_eq!(open("not it").err(), Some(Problem::WrongPassword));
    let found = preview(open("backup password"));
    assert_eq!(found.fresh(), [0, 1]);
    assert_eq!(found.readable_file, None);
    import(&other, vec![0, 1]);
    assert_eq!(titles(&other), ["GitHub", "Vercel"]);
}

#[test]
fn every_readable_export_comes_back_in_and_offers_to_trash_its_file() {
    let bench = Bench::new();
    let desk = open_desk(&bench);
    read(&desk, &format!("{GITHUB}\n{VERCEL}"));
    import(&desk, vec![0, 1]);
    for kind in [ExportKind::ApplePasswords, ExportKind::SetupLinks] {
        let bytes = desk
            .export(kind, &Secret::new(PASSWORD), &Secret::default(), 9)
            .unwrap();
        let elsewhere = Bench::new();
        let path = elsewhere.dir.path().join(kind.file_name());
        std::fs::write(&path, &*bytes).unwrap();
        let other = open_desk(&elsewhere);
        let found = preview(other.take_file(&path));
        assert_eq!(found.fresh(), [0, 1], "{kind:?}");
        assert_eq!(found.readable_file.as_deref(), Some(kind.file_name()));
        assert_eq!(import(&other, vec![0, 1]), (2, 0));
        assert_eq!(titles(&other), ["GitHub", "Vercel"], "{kind:?}");
        assert!(path.exists());
    }
}

#[test]
fn a_code_shown_on_a_page_is_kept_for_that_site_only_when_it_is_the_only_one() {
    let bench = Bench::new();
    let desk = open_desk(&bench);
    let page = |links: &[&str], picture: Option<&[u8]>| {
        let links: Vec<String> = links.iter().map(|link| (*link).to_owned()).collect();
        desk.take_page(&links, picture, Some("https://console.example.com"))
    };
    let sites = || {
        desk.refresh_view();
        desk.view()
            .entries
            .iter()
            .flat_map(|entry| entry.sites.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(page(&[], None).err(), Some(Problem::NoCodeOnPage));
    assert_eq!(
        page(&[], Some(b"not a picture")).err(),
        Some(Problem::NoCodeOnPage)
    );
    preview(page(&[GITHUB, VERCEL], None));
    import(&desk, vec![1]);
    assert!(!sites().contains(&"example.com".to_owned()));
    let drawn = pictures::draw(GITHUB).unwrap();
    preview(page(&[], Some(&drawn.bytes)));
    import(&desk, vec![0]);
    assert!(sites().contains(&"example.com".to_owned()));
}

#[test]
fn a_google_export_in_several_pictures_is_joined_across_reads() {
    let bench = Bench::new();
    let desk = open_desk(&bench);
    let links: Vec<String> = (0..30u8)
        .map(|at| {
            let key = ardia_otp::base32::encode(&[at + 1; 20]).to_string();
            format!("otpauth://totp/Service{at}:ada?secret={key}&issuer=Service{at}")
        })
        .collect();
    let found = read(&desk, &links.join("\n"));
    import(&desk, found.fresh());
    let password = Secret::new(PASSWORD);
    let Ok(Answer::Pictures { pictures, skipped }) = desk.run(Call::Pictures { password }, 4)
    else {
        panic!("no pictures");
    };
    assert!(skipped.is_empty());
    assert!(pictures.len() > 1);

    let elsewhere = Bench::new();
    let other = open_desk(&elsewhere);
    let mut last = Preview::default();
    for (at, picture) in pictures.iter().enumerate() {
        let path = elsewhere.dir.path().join(format!("{at}.png"));
        std::fs::write(&path, &picture.bytes).unwrap();
        last = preview(other.take_file(&path));
        assert_eq!(last.parts_missing, pictures.len() - at - 1);
    }
    assert_eq!(last.found.len(), 30);
    import(&other, last.fresh());
    assert_eq!(titles(&other), titles(&desk));
}

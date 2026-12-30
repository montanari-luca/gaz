use std::sync::Arc;

use ardia_sync_protocol::commands::{OTHERS_KEPT_MS, PageAnswer, Stay, Verb};
use tempfile::TempDir;

use crate::{
    Asked, BroughtPage, OpenRequest, Store, TabAction, TabHere, TabOrigin, TabSpaces, schema,
};

const PAGE: &str = "https://page.example/";
const OTHER: &str = "https://other.example/";
const HOME: &str = "home";
const WORK: &str = "work";
const KEY: &str = "cmd:one";

struct Phone {
    folder: TempDir,
    store: Store,
}

fn open(folder: &TempDir) -> Store {
    let store = Store::open(folder.path(), false, Arc::new(|_| ())).unwrap();
    let spaces = TabSpaces {
        current: Some(HOME.into()),
        default_id: Some(HOME.into()),
        known: vec![HOME.into(), WORK.into()],
    };
    store.set_spaces(spaces, 1).unwrap();
    store
}

impl Phone {
    fn new() -> Phone {
        let folder = tempfile::tempdir().unwrap();
        let store = open(&folder);
        Phone { folder, store }
    }

    fn restarted(self) -> Phone {
        self.store.close().unwrap();
        let Phone { folder, store } = self;
        drop(store);
        let store = open(&folder);
        Phone { folder, store }
    }

    fn tab(&self, url: &str, at: i64, change: impl FnOnce(&mut OpenRequest)) -> String {
        let mut request = OpenRequest::new(url, TabOrigin::Typed);
        change(&mut request);
        let action = TabAction::Open { request };
        self.store.apply(action, at).unwrap().opened.unwrap().id
    }

    fn open_ids(&self) -> Vec<String> {
        let open = self.store.snapshot().open.into_iter();
        open.map(|tab| tab.id).collect()
    }
}

fn asked(verb: Verb, pages: &[&str]) -> Asked {
    Asked {
        key: KEY.into(),
        space_id: HOME.into(),
        verb,
        pages: pages.iter().map(|page| (*page).to_owned()).collect(),
    }
}

fn free(id: &str) -> TabHere {
    TabHere {
        id: id.to_owned(),
        stay: None,
        place: None,
    }
}

#[test]
fn a_tab_closes_with_its_answer_in_one_save_and_only_once() {
    let phone = Phone::new();
    let older = phone.tab(PAGE, 10, |_| ());
    let newer = phone.tab(PAGE, 20, |_| ());
    let asked = asked(Verb::Close, &[PAGE, OTHER]);
    let found = [free(&older), free(&newer)];
    let done = phone
        .store
        .answer_command(&asked, &found, 30)
        .unwrap()
        .unwrap();
    assert_eq!(done.closed, 1);
    let answers = [PageAnswer::default(), PageAnswer::stays(Stay::Gone)];
    assert_eq!(done.answers, answers);
    assert_eq!(phone.open_ids(), [older.as_str()], "the last used one goes");
    assert_eq!(phone.store.recently_closed(5)[0].id, newer);

    let phone = phone.restarted();
    assert_eq!(phone.open_ids(), [older.as_str()]);
    let kept = phone.store.command_answer(KEY).unwrap();
    assert_eq!(kept.as_deref(), Some(&answers[..]));
    let again = phone.store.answer_command(&asked, &found, 40).unwrap();
    assert_eq!(again, None);
    assert_eq!(phone.open_ids(), [older]);
    assert_eq!(phone.store.command_answer("cmd:two").unwrap(), None);
}

#[test]
fn a_save_that_fails_leaves_neither_a_closed_tab_nor_an_answer() {
    let phone = Phone::new();
    let tab = phone.tab(PAGE, 10, |_| ());
    phone.store.flush().unwrap();
    let step = "CREATE TRIGGER stop BEFORE INSERT ON answered_commands \
                BEGIN SELECT RAISE(ABORT, 'stopped'); END";
    let writer = phone.store.database().writer();
    writer
        .enqueue(move |tx| Ok(tx.execute_batch(step)?))
        .unwrap();
    writer.flush().unwrap();
    let asked = asked(Verb::Close, &[PAGE]);
    phone
        .store
        .answer_command(&asked, &[free(&tab)], 30)
        .unwrap();
    assert!(phone.store.command_answer(KEY).ok().flatten().is_none());
    let phone = phone.restarted();
    assert_eq!(phone.open_ids(), [tab]);
    assert_eq!(phone.store.command_answer(KEY).unwrap(), None);
}

#[test]
fn a_store_that_takes_no_more_saves_closes_no_tab_and_can_be_asked_again() {
    let phone = Phone::new();
    let tab = phone.tab(PAGE, 10, |_| ());
    phone.store.close().unwrap();
    for _ in 0..2 {
        let asked = asked(Verb::Close, &[PAGE]);
        let answered = phone.store.answer_command(&asked, &[free(&tab)], 30);
        assert!(answered.is_err());
        assert_eq!(phone.open_ids(), std::slice::from_ref(&tab));
    }
}

#[test]
fn a_tab_that_must_stay_stays_and_says_why() {
    let phone = Phone::new();
    let pinned = phone.tab(PAGE, 50, |tab| tab.pinned_key = Some("pin".into()));
    let busy = phone.tab(PAGE, 40, |_| ());
    let unseen = phone.tab(OTHER, 30, |_| ());
    let private = phone.tab("https://private.example/", 60, |tab| tab.is_private = true);
    let elsewhere = phone.tab("https://work.example/", 20, |tab| {
        tab.space_id = Some(WORK.into());
    });
    let call = TabHere {
        stay: Some(Stay::Call),
        ..free(&busy)
    };
    let pages = [
        PAGE,
        OTHER,
        "https://private.example/",
        "https://work.example/",
    ];
    let asked = asked(Verb::Bring, &pages);
    let showing = phone.store.tabs_showing(HOME, &asked.pages);
    assert_eq!(showing, [busy.clone(), pinned.clone(), unseen.clone()]);
    let found = [free(&pinned), call, free(&private), free(&elsewhere)];
    let done = phone
        .store
        .answer_command(&asked, &found, 70)
        .unwrap()
        .unwrap();
    let why = [Stay::Call, Stay::Unsaved, Stay::Gone, Stay::Gone];
    assert_eq!(done.answers, why.map(PageAnswer::stays));
    assert_eq!(done.closed, 0);
    let mut open = phone.open_ids();
    open.sort();
    let mut all = [pinned, busy, unseen, elsewhere];
    all.sort();
    assert_eq!(open, all);
    assert_eq!(phone.store.snapshot().privates.len(), 1);
}

#[test]
fn a_page_asked_for_twice_closes_two_tabs_and_a_place_closes_none() {
    let phone = Phone::new();
    let [one, two, three] = [10, 20, 30].map(|at| phone.tab(PAGE, at, |_| ()));
    let found = [free(&one), free(&two), free(&three)];
    let place = Asked {
        key: "cmd:place".into(),
        ..asked(Verb::Place, &[PAGE])
    };
    let done = phone.store.answer_command(&place, &found, 40).unwrap();
    assert_eq!(done.unwrap().answers, [PageAnswer::default()]);
    assert_eq!(phone.open_ids().len(), 3);
    let asked = asked(Verb::Close, &[PAGE, PAGE]);
    let done = phone.store.answer_command(&asked, &found, 50).unwrap();
    assert_eq!(done.unwrap().closed, 2);
    assert_eq!(phone.open_ids(), [one]);
}

#[test]
fn an_answer_is_kept_for_a_month() {
    let phone = Phone::new();
    let asked = asked(Verb::Close, &[PAGE]);
    phone.store.answer_command(&asked, &[], 100).unwrap();
    let later = |key: &str, at: i64| {
        let asked = Asked {
            key: key.into(),
            ..asked.clone()
        };
        phone.store.answer_command(&asked, &[], at).unwrap();
    };
    later("cmd:month", 100 + OTHERS_KEPT_MS);
    assert!(phone.store.command_answer(KEY).unwrap().is_some());
    later("cmd:after", 101 + OTHERS_KEPT_MS);
    assert!(phone.store.command_answer(KEY).unwrap().is_none());
}

#[test]
fn brought_tabs_open_once_unselected_and_are_on_disk() {
    let phone = Phone::new();
    let here = phone.tab(PAGE, 10, |_| ());
    phone.tab(OTHER, 20, |tab| tab.space_id = Some(WORK.into()));
    let pages = [PAGE, PAGE, OTHER].map(|url| BroughtPage {
        url: url.into(),
        title: "A\npage".into(),
    });
    let selected = phone.store.snapshot().selected_id;
    let brought = phone.store.bring_tabs(&pages, HOME, 30).unwrap();
    assert_eq!(brought.opened.len(), 2, "one of the two is open already");
    assert_eq!(phone.store.snapshot().selected_id, selected);
    let again = phone.store.bring_tabs(&pages, HOME, 40).unwrap();
    assert_eq!(again.opened, Vec::<String>::new());
    phone.store.flush().unwrap();
    let phone = phone.restarted();
    let open = phone.store.snapshot().open;
    assert_eq!(open.len(), 4);
    let mut ids = brought.opened;
    ids.push(here);
    let brought = open.iter().filter(|tab| ids.contains(&tab.id));
    assert!(
        brought
            .clone()
            .all(|tab| tab.space_id.as_deref().is_none_or(|id| id == HOME))
    );
    assert_eq!(brought.count(), 3);
    let bad = BroughtPage {
        url: "a\nb".into(),
        title: String::new(),
    };
    assert!(phone.store.bring_tabs(&[bad], HOME, 50).is_err());
}

#[test]
fn an_older_database_takes_answers_without_a_new_version() {
    let mut conn = rusqlite::Connection::open_in_memory().unwrap();
    schema::migrate(&mut conn).unwrap();
    conn.execute_batch("DROP TABLE answered_commands").unwrap();
    let version = schema::user_version(&conn).unwrap();
    schema::migrate(&mut conn).unwrap();
    assert_eq!(schema::user_version(&conn).unwrap(), version);
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM answered_commands", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 0);
}

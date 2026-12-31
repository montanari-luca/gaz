use super::*;

#[test]
fn a_pin_moved_beside_its_copy_in_little_ardia_is_listed_once() {
    use Op::*;
    for ops in [
        vec![
            Pin(0, 1),
            TearOff(vec![0]),
            OpenWindow(2, false),
            MoveBehind(96, 11, None),
            Duplicate(0),
            Duplicate(0),
            MoveBehind(111, 89, None),
        ],
        vec![
            Navigate(0),
            CloseElsewhere(vec![0, 0], true),
            OpenWindow(2, false),
            Reopen(None),
            PinTabs(vec![9], 1),
            Reopen(None),
            OpenWindow(0, false),
            Close(vec![230, 43], false),
            NewTab(156, false, None, false),
            PinTabs(vec![72, 6], 2),
            Group(vec![78, 115, 173]),
            Activate(0),
            FocusWindow(0),
            Navigate(0),
            Navigate(0),
            OpenWindow(2, false),
            MoveGroupToWindow(109, 47),
            MoveGroupToWindow(30, 125),
        ],
        vec![
            FocusWindow(0),
            OpenWindow(0, false),
            ClosePeek(0),
            FocusWindow(0),
            FocusWindow(0),
            Pin(30, 1),
            FocusWindow(0),
            OpenWindow(2, false),
            NewTab(28, false, None, false),
            Pin(0, 1),
            Activate(0),
            ForgetTabs(vec![39]),
            MoveBehind(20, 11, None),
            Move(186, 1, 0),
        ],
        vec![
            OpenWindow(2, false),
            OpenWindow(0, false),
            NewTab(0, false, None, false),
            Close(vec![211], false),
            NewTab(11, false, None, false),
            ForgetTabs(vec![26]),
            DropPinnedRows(vec![128], None),
            Move(30, 100, 0),
            ForgetTabs(vec![4]),
            Move(126, 253, 0),
        ],
        vec![
            DropTabsInProfile(vec![0], 0, None, Lane::Tile),
            CreateProfile,
            CloseWindow(0),
            LastWindow,
            OpenWindow(2, false),
            Navigate(96),
            SplitPane(0, 0),
            TearOff(vec![115]),
            DropTabsInProfile(vec![5], 157, None, Lane::Tile),
            Duplicate(76),
            GroupTabs(vec![181, 2], false),
            DeleteGroup(0),
            DropPinnedRows(vec![14], None),
            Move(0, 175, 0),
            MoveBehind(3, 187, None),
            Duplicate(0),
            SplitPane(0, 0),
            MoveBehind(212, 7, None),
        ],
        vec![
            RestoreLayout(0, 0, false),
            MoveGroup(0, None, false, None),
            OpenWindow(1, false),
            PutTabInPane(0, 0, 0),
            DropTabsInProfile(vec![114], 0, None, Lane::Row),
            OpenWindow(2, false),
            NewTab(183, false, None, false),
            TearOff(vec![71, 14]),
            Move(156, 254, 0),
            MoveBehind(77, 100, None),
        ],
    ] {
        keeps_the_state_consistent(&ops).unwrap();
    }
    for ops in [
        vec![
            OpenWindow(2, false),
            RemovePane(0),
            PinTabs(vec![14], 1),
            SplitBeside(19, 0),
            NewTab(71, false, None, false),
            OpenWindow(1, false),
            ForgetTabs(vec![11]),
            CreateProfile,
            NewTab(106, false, None, false),
            MoveBehind(5, 79, None),
            LastWindow,
            MoveBehind(236, 39, None),
            FocusWindow(0),
        ],
        vec![
            Duplicate(0),
            NewTab(0, true, Some(84), false),
            Close(vec![87], false),
            SplitPane(0, 0),
            DropTabsInProfile(vec![160, 95], 0, None, Lane::Row),
            OpenWindow(2, false),
            Close(vec![2], false),
            NewTab(0, false, None, false),
            TearOff(vec![32]),
            OpenWindow(0, false),
            Close(vec![57], false),
            Pin(222, 0),
            SplitBeside(123, 0),
            Move(40, 185, 0),
            DropPinnedRows(vec![114], None),
            NewTab(0, false, None, false),
            DropPinnedRows(vec![122], None),
            Close(vec![11], false),
            Move(20, 67, 0),
        ],
    ] {
        restores_each_window_unchanged(&ops).unwrap();
    }
}

#[test]
fn a_tab_undo_brings_back_shares_no_key_with_a_pin() {
    use Op::*;
    for ops in [
        vec![
            OpenWindow(0, false),
            SplitPane(0, 0),
            Close(vec![3, 7], true),
            SplitPane(0, 0),
            OpenWindow(0, false),
            OpenWindow(2, false),
            NewTab(0, false, None, false),
            RemovePane(0),
            Pin(15, 1),
            Reopen(None),
            MoveBehind(77, 113, None),
            Undo(0),
            ForgetTabs(vec![4]),
            NewTab(1, false, None, false),
            OpenWindow(0, false),
            Close(vec![8], false),
            Clear(44),
        ],
        vec![
            SplitBeside(0, 0),
            DropTabsInProfile(vec![224, 125], 0, None, Lane::Row),
            OpenWindow(0, false),
            ForgetTabs(vec![105]),
            SplitPane(32, 0),
            GroupTabs(vec![19, 8], false),
            OpenWindow(1, false),
            SplitPane(55, 0),
            SplitBeside(23, 0),
            ForgetTabs(vec![48]),
            OpenWindow(2, false),
            OpenWindow(1, false),
            CloseElsewhere(vec![58, 191], true),
            CloseGroup(138),
            Close(vec![188], false),
            NewTab(131, false, None, true),
            SplitPane(0, 0),
            NewTab(17, false, None, false),
            PinTabs(vec![199, 80, 9], 2),
            ForgetTabs(vec![35]),
            NewTab(7, false, None, false),
            GroupTabs(vec![232, 128], false),
            Navigate(200),
            MoveGroupToWindow(103, 48),
            Clear(66),
        ],
        vec![
            OpenWindow(2, false),
            OpenWindow(1, false),
            SplitPane(0, 0),
            NewTab(0, false, None, false),
            OpenWindow(0, true),
            RemovePane(0),
            NewTab(0, false, None, false),
            DropTabsInProfile(vec![152], 0, None, Lane::Row),
            MoveBehind(119, 57, None),
            Clear(27),
        ],
    ] {
        keeps_the_state_consistent(&ops).unwrap();
    }
}

#[test]
fn a_top_app_moved_out_of_little_ardia_to_a_sharing_profile_keeps_its_account() {
    use Op::*;
    for ops in [
        vec![
            CreateProfile,
            DropTabsInProfile(vec![0], 72, None, Lane::Tile),
            OpenWindow(2, false),
            MoveBehind(30, 49, None),
            MoveTabsToProfile(vec![72], 1, None, false),
        ],
        vec![
            CreateProfile,
            OpenWindow(2, false),
            Pin(110, 1),
            Move(104, 61, 0),
            MoveTabsToProfile(vec![216], 103, None, false),
        ],
    ] {
        keeps_the_state_consistent(&ops).unwrap();
    }
}

#[test]
fn sharing_profiles_list_the_same_top_apps_when_one_step_changes_several() {
    use Op::*;
    for ops in [
        vec![
            SplitPane(0, 0),
            NewTab(0, false, None, false),
            TearOff(vec![7, 0]),
            OpenWindow(1, false),
            CreateProfile,
            RestoreLayout(9, 177, true),
            NewTab(54, true, None, false),
            Settings(130),
            Navigate(0),
            DropTabsInProfile(vec![124, 62], 43, None, Lane::Tile),
            CloseElsewhere(vec![109, 74], true),
        ],
        vec![
            NewTab(0, false, None, false),
            DropIntoSplit(12, 31, 1),
            NewTab(0, false, None, false),
            CreateProfile,
            SwitchProfile(0, 85),
            OpenWindow(0, false),
            MoveBehind(212, 19, None),
            SplitPane(0, 0),
            OpenWindow(2, false),
            MoveBehind(160, 0, None),
            DropTabsInProfile(vec![35, 12], 44, None, Lane::Tile),
            Move(15, 56, 0),
            TileFolder(vec![41], 0, None),
            DropIntoSplit(0, 98, 0),
            Peek(4),
            CleanUp(vec![153, 31]),
        ],
        vec![
            Duplicate(0),
            SplitPane(0, 0),
            MoveGroupToProfile(0, 0, false),
            DropTabsInProfile(vec![134, 45], 0, None, Lane::Tile),
            CreateProfile,
            Navigate(0),
            CloseDuplicates(0),
            Undo(0),
            TearOff(vec![136]),
            SplitPane(0, 0),
            CloseElsewhere(vec![0], false),
            TearOff(vec![0]),
            TidyPins(0),
            SwitchProfile(0, 13),
            RemoveEmptySplitPane(0),
            CloseElsewhere(vec![207, 83], true),
        ],
        vec![
            SplitPane(0, 0),
            CreateProfile,
            TearOff(vec![13]),
            FocusWindow(0),
            DropTabsInProfile(vec![91], 0, None, Lane::Row),
            ForgetTabs(vec![66, 29]),
            NewTab(29, false, None, false),
            DropTabsInProfile(vec![177, 1], 253, None, Lane::Tile),
            DropTabsInProfile(vec![63, 53], 71, None, Lane::Tile),
        ],
        vec![
            FocusWindow(0),
            NewTab(0, false, None, false),
            SplitPane(0, 0),
            MoveGroupToProfile(0, 0, false),
            CreateProfile,
            DropTabsInProfile(vec![128, 3], 157, None, Lane::Tile),
            NewTab(0, false, None, false),
            TearOff(vec![0]),
            CloseElsewhere(vec![82, 75], true),
        ],
        vec![
            NewTab(0, false, None, false),
            RestoreLayout(0, 0, false),
            CreateProfile,
            DropTabsInProfile(vec![20, 71, 13], 73, None, Lane::Tile),
            Duplicate(0),
            Activate(129),
            CloseElsewhere(vec![9, 117], true),
        ],
        vec![
            NewTab(0, false, None, false),
            CreateProfile,
            Pin(133, 1),
            Duplicate(0),
            TearOff(vec![2]),
            TidyPins(0),
            NewTab(0, false, None, false),
            Pin(4, 1),
            NewTab(0, false, None, false),
            Activate(0),
            DropTabsInProfile(vec![21], 49, None, Lane::List(None)),
            CleanUp(vec![124, 144]),
        ],
        vec![
            Navigate(0),
            Clear(0),
            NewTab(0, false, None, false),
            SplitBeside(55, 1),
            RestoreLayout(0, 0, false),
            Pin(139, 2),
            ForgetTabs(vec![21, 34]),
            Move(212, 0, 91),
            CreateProfile,
            NewNestedGroup(0),
            OpenWindow(0, false),
            Reopen(None),
            DropTabsInProfile(vec![178, 144], 13, None, Lane::Tile),
            NewTab(29, false, None, false),
            Close(vec![76], false),
            PutTabInPane(0, 128, 164),
            DropPinnedRows(vec![163], None),
            NewTab(32, false, None, false),
            DropIntoSplit(48, 0, 0),
            Pin(185, 1),
            NewTab(0, false, None, false),
            NewTab(0, false, None, false),
            CloseElsewhere(vec![159, 211], true),
        ],
        vec![
            RemovePane(0),
            NewTab(0, true, None, true),
            CreateProfile,
            Clear(0),
            SwitchProfile(0, 215),
            RestoreLayout(0, 0, false),
            NewTab(0, false, None, false),
            SplitPane(0, 0),
            SplitPane(0, 0),
            RestoreClosed(0, None),
            NewTab(0, false, None, false),
            Duplicate(25),
            Duplicate(0),
            PinTabs(vec![196, 252], 1),
            Duplicate(10),
            ForgetTabs(vec![11, 65]),
        ],
        vec![
            SplitPane(0, 0),
            SplitPane(0, 0),
            CreateProfile,
            NewTab(0, false, None, false),
            NewTab(0, false, None, false),
            Rearrange(Box::new(PinTabs(vec![78], 1))),
            NewTab(0, false, None, false),
            Reopen(None),
            CloseElsewhere(vec![90, 154], false),
            TileFolder(vec![3], 170, None),
            TileFolder(vec![32], 38, None),
            MoveTabsToProfile(vec![0, 91], 19, None, false),
            FocusWindow(0),
            NewTab(0, false, None, false),
            Close(vec![24], false),
            CleanUp(vec![91, 128]),
        ],
        vec![
            SwitchProfile(0, 0),
            Clear(0),
            NewTab(0, false, None, false),
            CreateProfile,
            NewTab(0, false, None, false),
            NewTab(0, false, None, false),
            DropTabsInProfile(vec![12, 17], 19, None, Lane::Tile),
            Close(vec![249], false),
            OpenWindow(1, false),
            NewTab(0, false, None, false),
            ForgetTabs(vec![50, 236]),
        ],
        vec![
            NewTab(0, false, None, false),
            NewTab(0, false, None, false),
            OpenWindow(0, false),
            DropIntoSplit(2, 124, 0),
            Clear(162),
            DropTabsInProfile(vec![32], 0, None, Lane::Row),
            CreateProfile,
            DropTabsInProfile(vec![102], 19, None, Lane::Tile),
            CloseElsewhere(vec![154], true),
            Pin(0, 0),
            Pin(0, 0),
            FocusWindow(0),
            Settings(0),
        ],
    ] {
        restores_each_window_unchanged(&ops).unwrap();
    }
}

#[test]
fn a_pane_torn_off_with_its_split_is_found_in_its_new_pin() {
    use Op::*;
    let ops = [
        SplitPane(0, 0),
        OpenWindow(0, false),
        SplitPane(44, 0),
        Navigate(0),
        Close(vec![58], true),
        ForgetTabs(vec![0, 67]),
        NewTab(0, false, None, false),
        Close(vec![47], false),
        NewTab(0, false, None, false),
        TearOff(vec![0]),
        PinTabs(vec![2], 2),
        DropIntoSplit(254, 142, 0),
        TearOff(vec![181, 68]),
    ];
    replay(&ops);

    let mut w = World::new();
    w.open();
    let (tear_off, earlier) = ops.split_last().expect("the tear-off");
    for op in earlier {
        if let Some(action) = action(&w.state, op) {
            let _ = w.try_act(action);
        }
    }
    let before = w.state.clone();
    let tear_off = action(&before, tear_off).expect("a split to tear off");
    w.act(tear_off.clone());
    let went = before
        .tabs
        .keys()
        .filter(|id| !w.state.tabs.contains_key(*id));
    let went: Vec<_> = went.cloned().collect();
    assert_eq!(went.len(), 1, "the pane shows as its pin");
    let mut elsewhere = w.state.clone();
    for tab in Arc::make_mut(&mut elsewhere.tabs).values_mut() {
        if !before.tabs.contains_key(&tab.id) {
            let tab = Arc::make_mut(tab);
            tab.url = "https://away.com/".into();
            tab.pinned_url = Some("https://away.com/".into());
        }
    }
    let lost = lost_for_good(&before, &tear_off, &elsewhere, w.now);
    assert_eq!(lost, went, "a new pin for another page is no way back");
}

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

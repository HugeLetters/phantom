# Notes on #1407 PR 3 (not for merging)

Each build is a commit of its own, merged here with `-s ours`: check out its SHA to run it. This branch's own tree
is PR #1428's head (d5f842fc) plus the unfinished guard.

| Commit | What it is |
|---|---|
| 367084c5 | d5f842fc + the guard (`Slices::Look`) + the hang test `a_grant_of_many_slices_that_finds_files_gone_ends_at_missing_files`. The guard was never compiled or run. Without it the test hangs (killed at 90 s) |
| 8f691569 | Counting build: on 7f8ad1ba, counters in `slots.rs`, `actor.rs`, `store.rs`, size checks every 5 s |
| 0ccbbe20 | Logging of the hang: d5f842fc, one file a slice, `REPRO` lines for slices, size checks and dropped changes, and `repro_emptied` (the Downloading case, never run to the end) |
| 2e68edce | Logging of the missing-file bug: b2e8eea2, one file a slice, `repro_missing` in `oracle.rs` |
| 684d77cc | One file a slice with the guard, never run |
| 869821ef | One file a slice on master (23bc3cf4) |
| 36006edd | Timings on master's code (785f495b) |

Run from a worktree of the commit, `H=<main checkout>/scripts/heavy.sh`, `export PHANTOM_HEAVY_WHERE=remote`.

One file a slice, on any commit (skip the first line on those that have it):

    perl -pi -e 's/(const SLICE: Duration = ).*;/$1Duration::ZERO;/' service/src/engine/found.rs
    $H 2400 cargo nextest run --workspace --no-fail-fast --retries 0 -E 'package(service)'

Counting run:

    $H 2400 cargo nextest run --workspace --profile long --no-capture --no-fail-fast -E 'package(service) and test(/held_grant::count_/)'

Timings (3,000 files at 5 ms):

    $H 1500 cargo nextest run --workspace --profile long --run-ignored only --no-capture -E 'package(service) and test(/a_slow_drives_grant_measured/)'

Hang log:

    $H 600 cargo nextest run --workspace --no-capture --retries 0 -E 'package(service) and test(/repro_emptied/)'

## One file a slice, failures

On master too (9):
- `model_tests::the_same_steps_land_their_results_in_the_same_order`
- `tests::a_file_deleted_by_hand_is_closed_as_its_torrent_stops`
- `tests::a_step_held_during_the_sampling_runs_once_its_destination_goes`
- `tests::absent_file::a_start_after_the_destination_went_waits_for_it_and_checks_nothing`
- `tests::check_finds_a_changed_file_keeps_what_is_valid_and_keeps_the_torrent_running_or_stopped`
- `tests::edited::a_cancelled_check_checks_again_a_file_edited_in_place`
- `tests::edited::a_move_checks_again_a_file_edited_in_place`
- `tests::never_cut::a_longer_file_isnt_cut_by_a_check`
- `tests::resuming_a_torrent_missing_files_checks_it_and_downloads_them_again`

On the change only, on b2e8eea2 and d5f842fc, explained by reading, not by stepping through (11):
- `model_tests::a_deleted_file_that_didnt_match_is_made_by_the_grant_that_finds_another_replaced`
- `model_tests::a_move_to_trash_freeing_a_running_torrent_makes_the_file_that_isnt_there`
- `model_tests::an_empty_file_granted_at_a_resume_keeps_its_length_after_a_cancelled_check`
- `model_tests::files_a_resume_makes_while_its_check_is_held_are_its_own`
- `tests::letgo::a_move_to_trash_forgets_the_file_and_stops_seeding_it`
- `tests::never_cut::a_longer_file_set_normal_isnt_given_to_librqbit_while_it_runs`
- `tests::open_files::a_moved_torrents_files_are_open_once_where_they_went`
- `tests::open_files::a_pause_and_a_stop_let_go_of_the_files_off_the_actor`
- `tests::open_files::each_file_is_open_once_while_it_runs_and_not_while_paused_nor_after_a_remove`
- `tests::open_files::no_file_is_open_after_a_stop_and_each_once_after_the_next_start`
- `tests::open_files::no_file_is_open_while_the_destination_is_away`

New on d5f842fc: hangs (9, one of them logged: the grant is begun again before the size check it asked for):
- `model_tests::a_delete_takes_the_stub_of_a_torrent_whose_folder_was_moved_away`
- `model_tests::a_file_deleted_by_hand_is_missing_once_a_move_to_trash_of_another_is_undone`
- `model_tests::a_file_made_then_deleted_by_hand_is_missing_once_its_torrents_delete_is_undone`
- `model_tests::a_pause_while_a_delete_is_rolled_back_is_refused`
- `model_tests::a_torrent_missing_a_file_at_a_start_keeps_what_it_had`
- `model_tests::an_undone_delete_checks_an_off_file_put_back_by_hand_before_its_let_go_ended`
- `model_tests::an_undone_delete_of_a_torrent_missing_files_after_a_move_makes_nothing`
- `model_tests::an_undone_remove_checks_an_off_file_put_back_by_hand_before_its_let_go_ended`
- `model_tests::an_undone_remove_of_a_torrent_missing_its_files_makes_nothing`

New on d5f842fc, unexplained (2):
- `model_tests::a_torrent_freed_from_files_dont_match_by_a_file_set_off_stays_in_librqbit_67b37b6e`: file 1, set Off,
  isn't on disk where the model has it there.
- `tests::a_file_emptied_from_the_trash_stays_gone_and_the_rest_comes_back`: Downloading as it leaves Checking, where
  Missing files is expected. It passed on b2e8eea2. Not known: whether it gets to Missing files after.

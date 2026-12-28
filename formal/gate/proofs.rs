// The gate's properties (#617), proven by Verus for every input of the tables above: rules 1, 2, 3,
// 6, 7, 8 and 10 of docs/how-phantom-treats-your-files.md, as ADR 0015 states them. Each lemma names
// its rule. Appended to the tables by formal/gate/extract.py; run with formal/gate/verify.sh.

// ---- rule 1: closed by default ----

/// Rule 1: Phantom writes into, carries, trashes or vouches for only the torrent's own file: one
/// its note names, at its path.
proof fn only_its_own_is_written_carried_trashed_or_vouched(act: Act, file: File, asked: bool)
    requires
        act is Write || act is Carry || act is TrashOrRemove || act is Vouch,
        may(act, &file, asked) == May::Allow,
    ensures
        file.note == Noted::Same,
        file.at is File,
{
}

/// Rule 1 and 2: what's written is a file of its own, of a size the torrent's can have, with no other
/// name that would change with it, and no noted file of the torrent gone.
proof fn written_only_into_a_plain_file_of_a_size_it_can_have(file: File, asked: bool)
    requires
        may(Act::Write, &file, asked) == May::Allow,
    ensures
        file.at matches There::File { too_long: false, cut: false, linked: Linked::No, .. },
        !file.gone,
{
}

/// Rule 2: an empty file is no one's yet: only one, with no note of its own, is adopted.
proof fn adopted_only_when_empty_and_no_ones(file: File, asked: bool)
    requires
        may(Act::Adopt, &file, asked) == May::Allow,
    ensures
        file.at matches There::File { empty: true, too_long: false, cut: false, linked: Linked::No },
        file.note != Noted::Same,
        !file.gone,
{
}

/// Rule 1: never made over anything, and only where no note says a file was.
proof fn made_only_where_nothing_was(file: File, asked: bool)
    requires
        may(Act::Make, &file, asked) == May::Allow,
    ensures
        file.at is Nothing,
        file.note == Noted::None,
        !file.gone,
{
}

/// Rule 7: a Move's copy goes over something at its new path only when the person chose Replace.
proof fn placed_over_something_only_when_asked(staged_here: bool, file: File, asked: bool)
    requires
        may(Act::PlaceOver { staged_here }, &file, asked) == May::Allow,
        !(file.at is Nothing),
    ensures
        asked,
{
}

/// Rule 10: vouched for only as librqbit left it, written since its note was kept.
proof fn vouched_only_when_written(written: bool, file: File, asked: bool)
    requires
        may(Act::Vouch { written }, &file, asked) == May::Allow,
    ensures
        written,
{
}

/// Rule 1: whether the person asked changes only where a Move's copy goes.
proof fn asked_matters_only_to_place_over(act: Act, file: File)
    requires
        !(act is PlaceOver),
    ensures
        may(act, &file, true) == may(act, &file, false),
{
}

// ---- rule 3: a noted file gone ----

/// Rule 3 (#864): a noted file gone, nothing of the torrent is made, written or adopted till the
/// person's Check.
proof fn nothing_made_or_written_while_a_noted_file_is_gone(act: Act, file: File, asked: bool)
    requires
        act is Make || act is Write || act is Adopt,
        file.gone,
    ensures
        may(act, &file, asked) != May::Allow,
{
}

// ---- the grant: what librqbit may write ----

/// Rule 1: the grant opens for writing only a file Phantom made just now, one its note names, or an
/// empty one (no one's yet); never one longer than the torrent's, one shorter than what was had of it, a hard
/// link, or while a noted file is gone.
proof fn the_grant_writes_only_what_is_phantoms(o: Opened)
    requires
        grant(&o) is Write || grant(&o) is Adopt,
    ensures
        o.made_now || o.noted == Noted::Same || o.len == 0,
        o.len <= o.size,
        !o.cut,
        !o.linked,
        !o.gone,
{
}

/// The grant's Write is `may`'s Write; its Adopt is `may`'s Adopt where Write is denied.
proof fn the_grant_is_mays_rows(o: Opened)
    ensures
        (grant(&o) == Grant::Write) == (may(Act::Write, &File::opened(&o), false) == May::Allow),
        (grant(&o) == Grant::Adopt) == (may(Act::Write, &File::opened(&o), false) != May::Allow
            && may(Act::Adopt, &File::opened(&o), false) == May::Allow),
{
}

/// And the other way: the torrent's own file, of a size it can have, with no other name and no noted
/// file gone, is written; an empty one no note of its own names is adopted. (Without these, a gate
/// that writes nothing would pass every lemma above.)
proof fn its_own_is_written_and_an_empty_one_adopted(o: Opened)
    requires
        o.len <= o.size,
        !o.cut,
        !o.linked,
        !o.gone,
    ensures
        o.made_now || o.noted == Noted::Same ==> grant(&o) == Grant::Write,
        !o.made_now && o.noted != Noted::Same && o.len == 0 ==> grant(&o) == Grant::Adopt,
{
}

/// The torrent's own is carried and trashed, and vouched for once written (rules 7, 8, 10).
proof fn its_own_is_carried_trashed_and_vouched(at: There, gone: bool)
    requires
        at is File,
    ensures
        may(Act::Carry, &File { note: Noted::Same, at, gone }, false) == May::Allow,
        may(Act::TrashOrRemove, &File { note: Noted::Same, at, gone }, false) == May::Allow,
        may(Act::Vouch { written: true }, &File { note: Noted::Same, at, gone }, false) == May::Allow,
{
}

/// Rule 1: a whole hard link seeds read only; one incomplete is the person's.
proof fn a_hard_link_is_never_written(o: Opened)
    requires
        o.linked,
    ensures
        grant(&o) == (if o.len > o.size || o.cut { Grant::Theirs } else if o.complete { Grant::Read } else { Grant::Theirs }),
{
}

/// Rule 2 (#903): a file longer than the torrent's is the person's.
proof fn a_file_too_long_is_theirs(o: Opened)
    requires
        o.len > o.size,
    ensures
        grant(&o) == Grant::Theirs,
{
}

/// Rule 2 (#1407): a file shorter than what was had of it was cut: the person's, never lengthened.
proof fn a_file_cut_is_theirs(o: Opened)
    requires
        o.cut,
    ensures
        grant(&o) == Grant::Theirs,
{
}

// ---- rule 2: the check's verdict ----

/// Rule 2: any other bytes are someone's data.
proof fn other_bytes_are_theirs(noted: Noted)
    ensures
        judge(noted, Reading::Other) == Verdict::Theirs,
{
}

/// Rule 2: the torrent's own is a file where a piece matches, an empty one, or one noted as its own
/// (zeros: not downloaded yet; a shared piece beside a neighbour not downloaded, Q1).
proof fn own_only_by_a_match_emptiness_or_its_note(noted: Noted, read: Reading)
    requires
        judge(noted, read) == Verdict::Own,
    ensures
        read is Matches || read is Empty || noted == Noted::Same,
{
}

/// Rule 2's exception: zeros with no note of its own (a blank disk image) are the person's.
proof fn zeros_without_a_note_are_theirs(noted: Noted)
    requires
        noted != Noted::Same,
    ensures
        judge(noted, Reading::Zeros) == Verdict::Theirs,
{
}

/// Rule 2: an empty file is safe to download into, whatever its note.
proof fn empty_is_own(noted: Noted)
    ensures
        judge(noted, Reading::Empty) == Verdict::Own,
{
}

/// A note naming another file counts as none.
proof fn another_files_note_counts_as_none(read: Reading)
    ensures
        judge(Noted::Differs, read) == judge(Noted::None, read),
{
}

/// A note of its own only ever makes a file the torrent's: never the other way.
proof fn its_note_only_helps(noted: Noted, read: Reading)
    requires
        judge(noted, read) == Verdict::Own,
    ensures
        judge(Noted::Same, read) == Verdict::Own,
{
}

/// Rule 2: other bytes outweigh a piece that matches; zeros alone prove nothing.
proof fn what_a_check_read_sums_up(found: Found, empty: bool)
    ensures
        found.other ==> found.reading(empty) == Reading::Other,
        found.reading(empty) == Reading::Matches ==> found.matches && !found.other && !found.shared,
        found.reading(empty) == Reading::Empty ==> empty && !found.matches && !found.other && !found.shared,
        found.reading(empty) == Reading::Zeros ==> !empty && !found.matches && !found.other && !found.shared,
{
}

/// The verdict and the gate agree: a file a check finds the person's, with no note of the torrent's
/// naming it, is never written, carried, trashed or vouched for; and what the grant adopts, a check
/// finds the torrent's. (A file noted as the torrent's that a check finds holding other bytes, edited
/// in place, is still its own to `may`: the torrent's phase, Files don't match, is what stops it,
/// outside these tables. Verus found this when the lemma was stated for every note.)
proof fn may_agrees_with_judge(act: Act, noted: Noted, read: Reading, at: There, gone: bool, asked: bool)
    requires
        judge(noted, read) == Verdict::Theirs,
        noted != Noted::Same,
    ensures
        act is Write || act is Carry || act is TrashOrRemove || act is Vouch ==> may(
            act,
            &File { note: noted, at, gone },
            asked,
        ) != May::Allow,
        may(Act::Adopt, &File { note: noted, at, gone }, asked) == May::Allow ==> judge(noted, Reading::Empty)
            == Verdict::Own,
{
}

/// Rule 2: a file noted as the torrent's is the person's only by other bytes in it.
proof fn a_noted_file_is_theirs_only_by_other_bytes(read: Reading)
    requires
        judge(Noted::Same, read) == Verdict::Theirs,
    ensures
        read is Other,
{
}

// ---- the torrent as a whole: rules 2, 3, 6, 10 ----

/// Rules 2, 3 and 6: a torrent starts only with its destination there, no let-go to do first (its
/// files held by librqbit), no file of a size it can't have, and what librqbit read noted.
proof fn started_only_when_nothing_holds_it(t: Torrent)
    requires
        may_all(All::Start, &t) == May::Allow,
    ensures
        !t.away,
        !t.off_gone,
        !t.dont_match,
        !t.unnoted,
{
}

/// Rule 6: while a let-go is to be done, the start waits for it, and says so (unless the destination
/// itself is away).
proof fn a_let_go_comes_first(t: Torrent)
    requires
        t.off_gone,
        !t.away,
    ensures
        may_all(All::Start, &t) == May::Deny(Status::LettingGo),
{
}

/// Rule 10: resumed without a Check only from the pieces librqbit saved, every file as its note
/// keeps it; and nothing else counts.
proof fn resumed_without_a_check_only_as_kept(t: Torrent)
    ensures
        (may_all(All::ResumeWithoutCheck, &t) == May::Allow) == (t.pieces && t.as_kept),
{
}

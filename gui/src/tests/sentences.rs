//! Paths in sentences (#1345): each is a piece of its own, cut to the line's room, the whole of it on its
//! own hover while it's cut.

use std::path::Path;

use client::display::Sentence;
use rune::Runtime;

use super::{app, settle, wait};
use crate::model::Phantom;
use crate::notice::Notice;
use crate::service::MemoryService;

const LONG: &str = "/srv/Archive of Films/Season One Complete/Extras and Bonus Features/Interviews/Behind the Scenes";
const OTHER: &str = "/srv/Another drive entirely/Documentaries about the long road/Season Two Complete/Extras/Interviews";
const SIZES: [(f32, f32); 2] = [(640.0, 320.0), (960.0, 600.0)];

/// The app at `size` with the notices popover open on a notice whose reason is `why`.
fn told(why: Sentence, size: (f32, f32)) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new());
    rt.set_viewport(size, 2.0);
    rt.update(|s, _| {
        s.bar.tell(Notice::error("Couldn't move the torrent").with_text(why));
        s.bar.press();
    });
    settle(&mut rt);
    rt
}

/// The paths drawn in sentences: each one's text and rect.
fn paths(rt: &Runtime<Phantom>) -> Vec<(String, [f32; 4])> {
    let of = |e: &rune::ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("sentence-path-"));
    rt.elements().into_iter().filter(|e| !e.exiting && of(e)).map(|e| (e.text.unwrap_or_default(), e.rect)).collect()
}

/// The tooltip once the pointer has rested in the middle of `rect`.
fn hover(rt: &mut Runtime<Phantom>, rect: [f32; 4]) -> Option<String> {
    rt.pointer_move(1.0, 1.0);
    wait(rt, 1.0);
    rt.pointer_move(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    wait(rt, 1.0);
    rt.help_tooltip().map(|(t, _)| t.to_owned())
}

/// What the sentence is drawn in: the text the paths are in, and what a screen reader reads of it.
fn around(rt: &Runtime<Phantom>) -> ([f32; 4], Option<String>) {
    let elements = rt.elements();
    let path = elements.iter().find(|e| e.key.as_deref() == Some("sentence-path-0")).expect("a path").path.clone();
    let parent = elements.into_iter().filter(|e| path.starts_with(&format!("{}/", e.path))).max_by_key(|e| e.path.len());
    let parent = parent.expect("the sentence");
    (parent.rect, parent.label)
}

#[test]
fn a_cut_path_in_a_notice_shows_the_whole_of_it_on_hover_and_an_uncut_one_shows_nothing() {
    for size in SIZES {
        let mut rt = told(Sentence::from("Folder ").and(Path::new(LONG)).and(" doesn't exist"), size);
        let [(text, rect)] = &paths(&rt)[..] else { panic!("one path: {:?}", paths(&rt)) };
        assert!(text.starts_with("/srv") && text.contains('…') && text.ends_with("/Behind the Scenes"), "{size:?}: {text}");
        assert_eq!(hover(&mut rt, *rect).as_deref(), Some(LONG), "{size:?}");
        let (sentence, read) = around(&rt);
        assert_eq!(read, Some(format!("Folder {LONG} doesn't exist")), "read whole");
        assert!(rect[0] >= sentence[0] && rect[0] + rect[2] <= sentence[0] + sentence[2] + 0.5, "{size:?}: {rect:?} in {sentence:?}");

        let mut rt = told(Sentence::from("Folder ").and(Path::new("/srv/films")).and(" doesn't exist"), size);
        let [(text, rect)] = &paths(&rt)[..] else { panic!("one path: {:?}", paths(&rt)) };
        assert_eq!(text, "/srv/films");
        assert_eq!(hover(&mut rt, *rect), None, "{size:?}: whole as it is");
    }
}

#[test]
fn two_paths_in_a_sentence_each_have_their_own_hover() {
    for size in SIZES {
        let why = Sentence::from("They are still there: ").and(Path::new(LONG)).and(", ").and(Path::new(OTHER)).and(". Try again");
        let mut rt = told(why, size);
        let [(first, a), (second, b)] = &paths(&rt)[..] else { panic!("two paths: {:?}", paths(&rt)) };
        assert!(first.ends_with(',') && second.ends_with('.'), "what follows a path stays on its line: {first} {second}");
        assert_eq!(hover(&mut rt, *a).as_deref(), Some(LONG), "{size:?}");
        assert_eq!(hover(&mut rt, *b).as_deref(), Some(OTHER), "{size:?}");
    }
}

/// The words flow around a path: on its line while there's room, on the lines above and under it when not.
#[test]
fn a_sentence_wraps_around_a_path_in_its_middle() {
    let words = ["The files that were in the way went to ", " and stay there until the Trash is emptied"];
    let line = |path: &str, size| {
        let rt = told(Sentence::from(words[0]).and(Path::new(path)).and(words[1]), size);
        let (sentence, _) = around(&rt);
        (paths(&rt)[0].1, sentence)
    };
    for size in SIZES {
        let ([_, y, _, h], sentence) = line(LONG, size);
        assert!(y > sentence[1] + h / 2.0, "{size:?}: words above it");
        assert!(y + h < sentence[1] + sentence[3] - h / 2.0, "{size:?}: words under it");
        let (short, sentence) = line("/srv/films", size);
        assert!(short[0] > sentence[0] + 1.0, "{size:?}: a short one is on the words' own line: {short:?} in {sentence:?}");
        // A path's line is as tall as any other: the sentence is a whole number of lines.
        let lines = sentence[3] / short[3];
        assert!((lines - lines.round()).abs() < 0.05, "{size:?}: {lines} lines");
    }
}

/// On the bar's one line the path gives way and Phantom's words stay.
#[test]
fn a_path_in_the_bars_line_is_cut_to_what_the_words_leave() {
    let mut rt = app(MemoryService::new());
    rt.set_viewport((640.0, 320.0), 2.0);
    rt.update(|s, _| s.bar.tell(Notice::error(Sentence::from("Can't open ").and(Path::new(LONG)).and(" now"))));
    settle(&mut rt);
    let [(text, rect)] = &paths(&rt)[..] else { panic!("one path: {:?}", paths(&rt)) };
    assert!(text.contains('…') && text.ends_with("/Behind the Scenes"), "{text}");
    let open = super::notices::in_notice(&rt, "after").expect("›").rect;
    assert!(rect[0] + rect[2] < open[0], "{rect:?} before › {open:?}");
    assert_eq!(hover(&mut rt, *rect).as_deref(), Some(LONG));
    // It's part of the bar's button all the same.
    super::tap(&mut rt, "sentence-path-0");
    assert!(rt.state.bar.is_open(), "a press on the path opens the notices");
}

/// Only paths are cut where a sentence wraps: a long name wraps with the words, whole.
#[test]
fn a_long_name_in_a_wrapped_title_is_whole() {
    let name = "A very long name of a film ".repeat(8);
    let title = Sentence::from("Couldn't move ").and(Sentence::name(&name));
    let mut rt = app(MemoryService::new());
    rt.set_viewport((640.0, 320.0), 2.0);
    rt.update(|s, _| {
        s.bar.tell(Notice::error(title.clone()));
        s.bar.press();
    });
    settle(&mut rt);
    let whole = |e: &rune::ElementInfo| e.text.as_deref() == Some(title.as_str()) && e.rect[3] > 30.0;
    assert!(rt.elements().iter().any(whole), "wrapped, not cut");
}

/// A refusal's note can't be hovered, so its path is cut; a screen reader gets it whole.
#[test]
fn a_refusals_cut_path_is_read_whole() {
    let mut rt = super::files::selected(super::placing::album_and_movie(), 2, 1);
    super::placing::file_pick(&mut rt, 2, "Move to Folder…");
    let reason = proto::Unavailable::FolderMissing { path: proto::platform::test_path(LONG) };
    let why = proto::TorrentRefusal::DestinationUnavailable { action: proto::Action::Move, reason };
    rt.update(|s, _| s.placing.folders.as_mut().expect("the list").refused = Some(crate::model::placing::Refused::Placed(why)));
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("folders-note-content")), "the note");
    // As JSON writes it, with a Windows path's `\` twice.
    let whole = serde_json::to_string(&super::written(LONG)).unwrap();
    assert!(rt.accessibility_json().to_string().contains(whole.trim_matches('"')));
}

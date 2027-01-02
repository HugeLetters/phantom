//! The Text kit part (design/ui-kit.md §2, part 13): the screens say what a text is, how large and how
//! it's cut, and a style's block does the rest. Held to a stand-in style whose lettering is nothing like
//! Phantom's, as a style may draw it: letters of mixed faces, sizes and weights, one of them in a tilted
//! box, capitals for a role. It's in every headless scene, so a screen that sizes a text by any other
//! measure than the block's own shows here.

use std::collections::BTreeSet;
use std::sync::Mutex;

use rune::{Color, El, Env, Family, Runtime, TextStyle, el, text};

use super::grounds::{main_window, settings_window, wrong_in};
use super::*;
use crate::scenes::{MAIN, SETTINGS};
use crate::style::setting::{Setting, Values};
use crate::style::thieves::fonts;
use crate::style::{AppStyle, Built, Style, phantom::PHANTOM};
use crate::ui::{Cut, Ground, Plain, Role, Text, TextData, TextSize, TextSlot, Tone, Ui};

/// Phantom, its texts in cut-out letters.
struct CutOut;

static CUT_OUT: CutOut = CutOut;

impl AppStyle for CutOut {}

impl Style for CutOut {
    fn id(&self) -> &'static str {
        "cut-out"
    }
    fn name(&self) -> &'static str {
        "Cut out"
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let text =
            TextSlot { draw: Rc::new(draw), measure: Rc::new(|ui, d, shown, wrap| lay(ui, d, shown, wrap).1), plain: Rc::new(plain) };
        let mut built = PHANTOM.build(settings, parent);
        built.blocks.text = text;
        built
    }
}

/// A letter as it's laid: where, in what, and whether it's the one in the box.
struct Letter {
    at: (f32, f32),
    size: (f32, f32),
    shown: String,
    font: TextStyle,
    boxed: bool,
}

/// What a boxed letter has on each side.
const PAD: f32 = 2.0;

fn plain(_: &Ui, d: &TextData) -> Plain {
    let size = if d.role == Role::Title || d.size == TextSize::Large { 17.0 } else { 13.0 };
    Plain { font: TextStyle::new(size, 700.0).family(Family::Named(fonts::ROUNDED)).lh(d.line.unwrap_or(19.0)), ink: Color::BLACK }
}

/// `shown`, a letter after another, on lines `wrap` wide if it wraps, and how much room they take.
fn lay(ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>) -> (Vec<Letter>, (f32, f32)) {
    let Plain { font, .. } = plain(ui, d);
    let caps = matches!(d.role, Role::Heading | Role::Message | Role::Status);
    let (mut letters, mut at, mut wide): (Vec<Letter>, _, f32) = (Vec::new(), (0.0, 0.0), 0.0);
    let mut n = 0;
    for word in shown.split_inclusive(' ') {
        let mut set: Vec<Letter> = Vec::new();
        let mut x = 0.0;
        for c in word.chars() {
            // The second letter is in a box, and every third is large and of another face.
            let boxed = !d.plain && n == 1;
            let font = match n % 3 {
                0 if !d.plain => TextStyle { size: font.size * 1.2, weight: 900.0, ..font }.family(Family::Named(fonts::SERIF)),
                _ => font,
            };
            let c = if caps && !d.plain { c.to_uppercase().to_string() } else { c.to_string() };
            // A space alone measures nothing at a line's end.
            let w = rune::text::advance(&c, font) + if boxed { 2.0 * PAD } else { 0.0 };
            set.push(Letter { at: (x, 0.0), size: (w, font.line_height), shown: c, font, boxed });
            x += w;
            n += 1;
        }
        if at.0 > 0.0 && wrap.is_some_and(|wrap| at.0 + x > wrap) {
            at = (0.0, at.1 + font.line_height);
        }
        letters.extend(set.into_iter().map(|l| Letter { at: (at.0 + l.at.0, at.1), ..l }));
        at.0 += x;
        wide = wide.max(at.0);
    }
    (letters, (wide, at.1 + font.line_height))
}

fn draw(ui: &Ui, d: &TextData, shown: &str) -> El {
    let Plain { font, ink } = plain(ui, d);
    // Where the screen doesn't know the room, it wraps in its box, as Rune lays it.
    if d.cut == Cut::Wrap && d.room.is_none() {
        return el().trace_name(DRAWN).child(text(shown.to_owned()).font(font).color(ink).wrap().a11y_hidden());
    }
    let (letters, (w, h)) = lay(ui, d, shown, d.room.filter(|_| d.cut == Cut::Wrap));
    let letters = letters.into_iter().map(|l| {
        let letter = text(l.shown).font(l.font).color(if l.boxed { Color::WHITE } else { ink }).a11y_hidden();
        // The box leans, the letter in it doesn't.
        let behind = l.boxed.then(|| el().pin(Some(0.0), Some(1.0), Some(0.0), Some(1.0)).fill(ink).rotate(0.12));
        el().absolute(l.at.0, l.at.1).size(l.size.0, l.size.1).center().children(behind).child(letter)
    });
    el().size(w, h).trace_name(DRAWN).children(letters.collect::<Vec<_>>())
}

/// Marks what the stand-in drew.
const DRAWN: &str = "cut out";

/// The texts `rt` shows in cut-out letters: each, what's drawn of it, where, and its place in the elements.
fn drawn<S: 'static>(rt: &Runtime<S>) -> Vec<(String, String, [f32; 4], usize)> {
    let elements = rt.elements();
    let of = |i: usize| -> String {
        let inside = |mut at: usize| loop {
            match elements[at].parent {
                Some(up) if up == i => return true,
                Some(up) => at = up,
                None => return false,
            }
        };
        (0..elements.len()).filter(|&at| inside(at)).filter_map(|at| elements[at].text.clone()).collect()
    };
    let texts = elements.iter().enumerate().filter(|(_, e)| !e.exiting && e.trace_name == Some(DRAWN));
    texts.map(|(i, e)| (e.label.clone().expect("a text is read as the screen gave it"), of(i), e.rect, i)).collect()
}

/// What of a scene breaks the part's promises, in `wrong`: a text that's read as it's drawn rather than as
/// it was given, or that takes more room than its place has.
fn check<S: 'static>(scene: &str, rt: &Runtime<S>, wrong: &mut BTreeSet<String>) {
    let elements = rt.elements();
    for (whole, shown, rect, i) in drawn(rt) {
        let mut say = |what: String| wrong.insert(format!("{scene}: {whole:?}, drawn {shown:?}, {what} ({})", elements[i].path));
        let cut = shown.contains('…') && !whole.contains('…');
        if !cut && shown.to_lowercase() != whole.to_lowercase() {
            say("reads as another text".into());
        }
        // As far as what clips it, or the window's edge: the letters are where the part measured them.
        let mut up = elements[i].parent;
        while let Some(at) = up {
            let [x, _, w, _] = elements[at].rect;
            if elements[at].clips && rect[0] + rect[2] > x + w + 0.5 {
                say(format!("ends at {} in a place that ends at {}", rect[0] + rect[2], x + w));
                break;
            }
            up = elements[at].parent;
        }
        // The name under Rename's field gives the field its size, unseen.
        if elements[i].opacity == 0.0 {
            continue;
        }
        let beside =
            elements[i].parent.map(|parent| elements.iter().enumerate().filter(move |(at, e)| *at > i && e.parent == Some(parent)));
        for (_, next) in beside.into_iter().flatten() {
            let ([x, y, w, h], [nx, ny, nw, nh]) = (rect, next.rect);
            if nw > 0.5 && nh > 0.5 && nx < x + w - 0.5 && nx + nw > x + 0.5 && ny < y + h - 0.5 && ny + nh > y + 0.5 {
                say(format!("runs into {}", next.path));
            }
        }
    }
}

/// What the block was asked for.
struct Asks {
    /// Each role, and the ground it was on.
    grounds: BTreeSet<(String, String)>,
    /// Each text, and what was said of it: `"off"`, `"quiet"`, both or neither.
    said: BTreeSet<(String, &'static str)>,
    /// Each [`Role::Message`] and its size, by its words.
    messages: Vec<(String, TextSize)>,
}

impl Asks {
    const fn new() -> Self {
        Asks { grounds: BTreeSet::new(), said: BTreeSet::new(), messages: Vec::new() }
    }
}

type Asked = Mutex<Asks>;

/// [`CUT_OUT`], noting what it's asked for.
struct Noting(&'static Asked);

impl AppStyle for Noting {}

impl Style for Noting {
    fn id(&self) -> &'static str {
        CUT_OUT.id()
    }
    fn name(&self) -> &'static str {
        CUT_OUT.name()
    }
    fn settings(&self) -> &'static [Setting] {
        CUT_OUT.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let mut built = CUT_OUT.build(settings, parent);
        let slot = &mut built.blocks.text;
        let (draws, asked) = (slot.draw.clone(), self.0);
        slot.draw = Rc::new(move |ui, d, shown| {
            let said = match (d.tone == Tone::Muted, d.quiet) {
                (true, true) => "off and quiet",
                (true, false) => "off",
                (false, true) => "quiet",
                (false, false) => "",
            };
            let mut asked = asked.lock().unwrap();
            asked.grounds.insert((format!("{:?}", d.role), format!("{:?}", ui.ground())));
            asked.said.insert((d.text.to_owned(), said));
            if d.role == Role::Message {
                asked.messages.push((d.text.to_owned(), d.size));
                asked.messages.sort_by(|a, b| a.0.cmp(&b.0));
                asked.messages.dedup();
            }
            drop(asked);
            draws(ui, d, shown)
        });
        built
    }
}

/// That nothing's `wrong`, and the block was `asked` for the `expected` roles on the grounds they're on.
fn holds(wrong: BTreeSet<String>, asked: &Asked, expected: &[(&str, &str)]) {
    assert!(wrong.is_empty(), "{} texts:\n{}", wrong.len(), Vec::from_iter(wrong).join("\n"));
    let asked = asked.lock().unwrap();
    let asked: Vec<(&str, &str)> = asked.grounds.iter().map(|(role, ground)| (role.as_str(), ground.as_str())).collect();
    assert_eq!(asked, expected);
}

/// The main window's texts go through the block, and have room for the letters they
/// were measured in, in every scene.
#[test]
fn a_styles_own_lettering_fits_the_main_window() {
    static ASKED: Asked = Mutex::new(Asks::new());
    static NOTING: Noting = Noting(&ASKED);
    let expected = [
        ("Column", "Panel"),
        ("Detail", "Panel"),
        ("Detail", "Raised"),
        ("Detail", "Secondary"),
        ("Heading", "Raised"),
        ("Key", "Chosen"),
        ("Key", "Panel"),
        ("Key", "Raised"),
        ("Message", "Panel"),
        ("Name", "Chosen"),
        ("Name", "Panel"),
        ("Name", "Secondary"),
        ("State", "Panel"),
        ("Status", "Chosen"),
        ("Status", "Panel"),
        ("Text", "Chosen"),
        ("Text", "Panel"),
        ("Text", "Secondary"),
        ("Text", "Slip"),
        ("Title", "Panel"),
        ("Title", "Secondary"),
        ("Value", "Chosen"),
        ("Value", "Panel"),
        ("Value", "Raised"),
        ("Value", "Secondary"),
    ];
    holds(wrong_in(MAIN, main_window, &NOTING, |scene, rt, wrong| check(scene, rt, wrong)), &ASKED, &expected);
    // A file that's Off is told apart from what's only quiet: an item count, a status.
    let asked = ASKED.lock().unwrap();
    let said = |text: &str| asked.said.iter().filter(|(t, _)| t == text).map(|(_, said)| *said).collect::<Vec<_>>();
    // The other is a setting's value in the palette.
    assert_eq!(said("Off"), ["off", "quiet"]);
    assert_eq!(said("Paused"), ["quiet"]);
    let counts: Vec<_> = asked.said.iter().filter(|(t, _)| t.ends_with(" items")).collect();
    assert!(!counts.is_empty() && counts.iter().all(|(_, said)| *said == "quiet"), "{counts:?}");
}

/// Settings' too.
#[test]
fn a_styles_own_lettering_fits_settings() {
    static ASKED: Asked = Mutex::new(Asks::new());
    static NOTING: Noting = Noting(&ASKED);
    let expected = [
        ("Detail", "Panel"),
        ("Detail", "Secondary"),
        ("Heading", "Main"),
        ("Heading", "Panel"),
        ("Heading", "Raised"),
        ("Heading", "Secondary"),
        ("Key", "Chosen"),
        ("Key", "Raised"),
        ("Name", "Chosen"),
        ("Name", "Panel"),
        ("Name", "Secondary"),
        ("Text", "Panel"),
        ("Text", "Raised"),
        ("Title", "Secondary"),
        ("Value", "Chosen"),
        ("Value", "Panel"),
        ("Value", "Raised"),
    ];
    holds(wrong_in(SETTINGS, settings_window, &NOTING, |scene, rt, wrong| check(scene, rt, wrong)), &ASKED, &expected);
    // The zoom is quiet, not off.
    let asked = ASKED.lock().unwrap();
    assert!(asked.said.contains(&("100%".into(), "quiet")) && asked.said.iter().all(|(_, said)| *said != "off"), "{:?}", asked.said);
}

/// Both looks draw a message as they drew the large heading it was: Phantom, of either size, in its body's
/// medium, Phantom Thieves 17 on 22 in a heading's letters, each in a heading's ink. On a float Phantom set
/// that as any heading there. Phantom Thieves' large one, an area's that fills the list, is much larger.
#[test]
fn a_message_looks_as_a_large_heading_did() {
    for style in [&PHANTOM as &'static dyn AppStyle, &crate::style::thieves::THIEVES] {
        let base = crate::style::Look::build(&crate::style::ThemeHalf::defaults(style)).ui;
        for ground in [Ground::Main, Ground::Panel, Ground::Secondary, Ground::Raised, Ground::Slip, Ground::Chosen] {
            let ui = base.on(ground);
            let heading = ui.text(Role::Heading, "No torrents");
            let font = match (style.id() == PHANTOM.id(), ground) {
                (true, Ground::Raised) => heading.font(),
                (true, _) => ui.tokens().ty.body_medium,
                (false, _) => TextStyle { size: 17.0, ..heading.font() }.lh(22.0),
            };
            let [large, regular] = [TextSize::Large, TextSize::Regular].map(|size| ui.text(Role::Message, "No torrents").size(size));
            assert_eq!((regular.font(), regular.ink()), (font, heading.ink()), "{} on {ground:?}", style.id());
            if style.id() == PHANTOM.id() {
                assert_eq!((large.font(), large.ink()), (font, heading.ink()), "{} on {ground:?}", style.id());
                assert_eq!((large.width(), large.height()), (regular.width(), regular.height()), "{} on {ground:?}", style.id());
            } else {
                // The one thing a list with nothing in it says, as large as there's room for.
                assert!(large.font().size > 2.0 * regular.font().size && large.ink() == heading.ink(), "{} on {ground:?}", style.id());
            }
        }
    }
}

/// The window's message is large and the pane's regular: a style is told so.
#[test]
fn a_style_is_told_a_messages_size() {
    static ASKED: Asked = Mutex::new(Asks::new());
    static NOTING: Noting = Noting(&ASKED);
    let scene = |name: &str| MAIN.iter().find(|(n, _)| *n == name).expect("the scene").1;
    let none: fn(&mut Phantom) = |_| {};
    for set in [none, scene("fetching"), scene("outdated")] {
        let mut rt = main_window(set, &NOTING);
        for _ in 0..3 {
            settle(&mut rt);
        }
    }
    let outdated = client::display::connection::connection(&crate::service::Connection::Outdated);
    let asked = ASKED.lock().unwrap();
    let messages: Vec<(&str, TextSize)> = asked.messages.iter().map(|(text, size)| (text.as_str(), *size)).collect();
    assert_eq!(messages, [("No files yet", TextSize::Regular), ("No torrents", TextSize::Large), (outdated, TextSize::Large)]);
}

/// The longest titles of an area that fills the list are whole, on one line and inside the smallest window in every style:
/// a style that sets it large sets it smaller there.
#[test]
fn in_every_style_the_longest_title_of_an_empty_area_fits_the_smallest_window() {
    let titles = [("stuck", "An old app version is still running"), ("silent", "The Phantom service isn't answering")];
    for (style, (scene, title)) in super::wired::every_style().into_iter().flat_map(|style| titles.map(|title| (style, title))) {
        let id = style.id();
        let scene = MAIN.iter().find(|(name, _)| *name == scene).expect("the scene").1;
        let mut rt = main_window(scene, style);
        // The status bar says it too, under it.
        let mut shown = |size: (f32, f32)| {
            rt.set_viewport(size, 2.0);
            settle(&mut rt);
            let elements = rt.elements();
            let titles = elements.iter().filter(|e| e.label.as_deref() == Some(title)).map(|e| e.rect);
            titles.min_by(|a, b| a[1].total_cmp(&b[1])).unwrap_or_else(|| panic!("{id}: no title"))
        };
        let [_, _, _, whole] = shown((1600.0, 1000.0));
        let [x, _, w, h] = shown((640.0, 320.0));
        assert!(x >= 16.0 && x + w <= 624.0 && h <= whole, "{id}: {:?}, {whole} tall in a large window", [x, w, h]);
    }
}

struct Sample {
    ui: Ui,
    show: fn(&Ui) -> Vec<Text<'_>>,
}

/// Each text `show` gives, drawn one under another in `style`: its rect.
fn rects(style: &'static dyn AppStyle, show: fn(&Ui) -> Vec<Text<'_>>) -> Vec<[f32; 4]> {
    let ui = crate::style::Look::build(&crate::style::ThemeHalf::defaults(style)).ui;
    let view = |s: &Sample, _: &mut rune::Cx<Sample>| {
        let texts = (s.show)(&s.ui).into_iter().enumerate().map(|(i, t)| {
            // A wrapping text is as wide as its room, as its place is.
            rune::row().w(ROOM).child(t.build().key(format!("sample-{i}")).shrink())
        });
        rune::col().items_start().children(texts.collect::<Vec<_>>())
    };
    let mut rt = Runtime::new(Sample { ui, show }, view, (900.0, 600.0), Env { system_dark: true, scale: 1.0 });
    settle(&mut rt);
    let elements = rt.elements();
    let rect = |i: usize| elements.iter().find(|e| e.key.as_deref() == Some(&format!("sample-{i}"))).map(|e| e.rect);
    (0..).map_while(rect).collect()
}

const ROOM: f32 = 150.0;
const LONG: &str = "The Making of the Dragon and Other Stories";
const PATH: &str = "~/Movies/Archive of Films/Extras/Behind the Scenes";

fn samples(ui: &Ui) -> Vec<Text<'_>> {
    vec![
        ui.text(Role::Title, LONG).cut(Cut::Wrap).room(ROOM),
        ui.text(Role::Heading, "Icons"),
        ui.text(Role::Message, "Empty").large(),
        ui.text(Role::Name, LONG).cut(Cut::Middle).room(ROOM),
        ui.text(Role::Title, LONG).cut(Cut::Middle).room(ROOM),
        ui.text(Role::Title, LONG).cut(Cut::Middle).room(ROOM).plain(),
        ui.text(Role::Name, "Sintel").line(24.0),
        ui.text(Role::Text, LONG).cut(Cut::End).room(ROOM),
        ui.text(Role::Detail, PATH).cut(Cut::Path).room(ROOM),
        ui.text(Role::Text, "UPnP").large(),
        ui.text(Role::Value, "3.3 GiB"),
        ui.text(Role::Value, "1.1 MB/s").figures(),
        ui.text(Role::Value, "1.1 MB/s").column(),
        ui.text(Role::Status, "Seeding"),
        ui.text(Role::Detail, PATH).cut(Cut::Path).room(ROOM).small(),
    ]
}

/// What the part says a text takes is what it takes, in Phantom's letters and in the stand-in's.
#[test]
fn a_text_measures_as_its_drawn() {
    for style in [&PHANTOM as &'static dyn AppStyle, &CUT_OUT, &crate::style::thieves::THIEVES] {
        let ui = crate::style::Look::build(&crate::style::ThemeHalf::defaults(style)).ui;
        for (i, ([_, _, w, h], text)) in rects(style, samples).into_iter().zip(samples(&ui)).enumerate() {
            assert!((h - text.height()).abs() < 0.6, "{} {i}: {h} tall, measured {}", style.id(), text.height());
            // The first wraps, in its place's width. A large message fills the window's list: no place holds it, and in
            // this one's narrow row Rune shrinks it.
            let large = style.id() == crate::style::thieves::THIEVES.id() && i == 2;
            if i > 0 && !large {
                assert!(text.width() <= ROOM, "{} {i}: {} in {ROOM}", style.id(), text.width());
                // Phantom's end cut is Rune's, which fills the place, as Phantom Thieves' is in its plain letters.
                let slack = if text.is_cut() && style.id() != CUT_OUT.id() { 12.0 } else { 1.0 };
                assert!((w - text.width()).abs() < slack, "{} {i}: {w} wide, measured {}", style.id(), text.width());
            }
        }
    }
}

/// However a style's letters are wide, a text is cut as its cut says: once, a path by whole segments.
#[test]
fn a_text_is_cut_by_its_styles_own_measure() {
    let mut rt = Runtime::new(
        Sample { ui: crate::style::Look::build(&crate::style::ThemeHalf::defaults(&CUT_OUT)).ui, show: samples },
        |s: &Sample, _: &mut rune::Cx<Sample>| rune::col().children((s.show)(&s.ui).into_iter().map(Text::build).collect::<Vec<_>>()),
        (900.0, 600.0),
        Env { system_dark: true, scale: 1.0 },
    );
    settle(&mut rt);
    let drawn: Vec<(String, String)> = drawn(&rt).into_iter().map(|(whole, shown, ..)| (whole, shown)).collect();
    // The title is whole, over lines.
    assert_eq!(drawn[0], (LONG.into(), LONG.into()));
    // A role's capitals are its look's: it's read as it was written.
    assert_eq!(drawn[1], ("Icons".into(), "ICONS".into()));
    for (whole, shown) in &drawn[3..6] {
        let (start, end) = shown.split_once('…').expect("a long name is cut");
        assert!(whole == LONG && !start.is_empty() && !end.is_empty() && whole.starts_with(start) && whole.ends_with(end), "{shown}");
    }
    let (_, end) = &drawn[7];
    assert!(end.ends_with('…') && LONG.starts_with(end.trim_end_matches('…')), "{end}");
    let (whole, path) = &drawn[8];
    assert!(whole == PATH && path.starts_with("~/Mo") && path.contains('…') && path.ends_with("Scenes"), "{path}");
}

/// The main window as the scene named `name` has it, in cut-out letters.
fn scene(name: &str) -> Runtime<Phantom> {
    let set = MAIN.iter().find(|(scene, _)| *scene == name).expect("the scene").1;
    let mut rt = main_window(set, &CUT_OUT);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// A name being renamed is set plain, and the field over it types in that same face.
#[test]
fn a_name_typed_over_is_plain() {
    for (name, key, size) in [("rename", "rename-field", 17.0), ("place-refused", "file-rename-field", 13.0)] {
        let rt = scene(name);
        let elements = rt.elements();
        let typed = elements.iter().filter(|e| e.path.contains(key)).find_map(|e| e.text_style.as_ref()).expect("the field's text");
        assert_eq!((typed.size, typed.weight), (size, 700.0), "{name}");
        // Beside it, or under it: the pane's name, or the file's folder.
        let room = if name == "rename" { "details-name-room" } else { "prefix" };
        let letters: Vec<f32> = elements
            .iter()
            .filter(|e| !e.exiting && e.path.contains(room) && !e.path.ends_with("/input") && e.text.is_some())
            .filter_map(|e| e.text_style.as_ref().map(|t| t.size))
            .collect();
        assert!(!letters.is_empty() && letters.iter().all(|&s| s == size), "{name}: {letters:?}");
    }
}

/// In Phantom a path is quiet beside what it's the place of, but not on a chosen row: the file a clash
/// dialog's list is asking about.
#[test]
fn a_path_on_a_chosen_row_isnt_quiet() {
    let ui = crate::style::Look::build(&crate::style::ThemeHalf::defaults(&PHANTOM)).ui;
    let (quiet, chosen) = (ui.text(Role::Detail, PATH).ink(), ui.on(Ground::Chosen).text(Role::Detail, PATH).ink());
    assert_eq!((quiet, chosen), (ui.tone_color(Tone::Muted), ui.tone_color(Tone::Normal)));
}

/// A screen reader hears each text once, as the screen gave it, and none of the letters it's drawn in.
#[test]
fn a_screen_reader_hears_the_text_and_not_its_letters() {
    let rt = scene("long-name");
    let (whole, shown, ..) = drawn(&rt).into_iter().find(|(_, shown, ..)| shown.contains('…')).expect("a name that's cut");
    let heard = rt.accessibility_json().to_string();
    assert!(heard.contains(&whole), "{whole} in {heard}");
    assert!(!heard.contains(&shown) && !heard.contains("\"…\""), "{shown}");
}

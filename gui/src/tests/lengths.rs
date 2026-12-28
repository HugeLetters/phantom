//! What a style's lengths say (#1552): each is only the room it names. What the kit draws there, and how rows lie, a
//! style says by itself.

use rune::Runtime;

use super::grounds::{main_window, settings_window};
use super::settle;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::phantom::PHANTOM;
use crate::style::setting::{Setting, Values};
use crate::style::{Built, Style};

/// Phantom, but for what it changes.
pub(super) struct Altered(pub fn(&mut Built));

impl Style for Altered {
    fn id(&self) -> &'static str {
        "altered"
    }
    fn name(&self) -> &'static str {
        "Altered"
    }
    fn parent(&self) -> Option<&'static dyn Style> {
        Some(&PHANTOM)
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values) -> Built {
        let mut built = PHANTOM.build(settings);
        (self.0)(&mut built);
        built
    }
}

fn scene<W>(scenes: &[Scene<W>], name: &str) -> fn(&mut W) {
    scenes.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("the scene {name}")).1
}

fn shown<W: 'static>(mut rt: Runtime<W>) -> Runtime<W> {
    rt.frame(0.0);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

/// How many hairlines the column titles of the list and of the files have.
fn header_lines(style: &'static dyn Style) -> [usize; 2] {
    let rt = shown(main_window(scene(MAIN, "thieves-details"), style));
    ["table/header", "files/header"].map(|header| {
        let lines = rt.elements();
        let lines =
            lines.iter().filter(|e| !e.exiting && e.path.contains(header) && (e.path.ends_with("/rule") || e.path.ends_with("/line")));
        lines.filter(|e| e.fill.a > 0.0).count()
    })
}

/// Room past a list's edges takes no line from its column titles; a style whose own band does without them says so.
#[test]
fn a_list_with_room_past_its_edges_keeps_its_headers_lines() {
    static ROOM: Altered = Altered(|b| b.spacing.list_bleed = 12.0);
    static UNLINED: Altered = Altered(|b| {
        let phantom = std::rc::Rc::new(crate::ui::backdrop::phantom);
        b.blocks.backdrop = Some(crate::ui::Backdrop { draw: phantom, exit: None, draws_tips: false, header_lines: false });
    });
    let phantoms = header_lines(&PHANTOM);
    assert!(phantoms.iter().all(|n| *n > 3), "{phantoms:?}");
    let room = header_lines(&ROOM);
    assert!(room.iter().zip(phantoms).all(|(n, of)| *n >= of), "{room:?} of {phantoms:?}");
    assert_eq!(header_lines(&UNLINED), [0; 2]);
}

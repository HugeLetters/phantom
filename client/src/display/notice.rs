//! A notice's parts: its lines, its list of what failed with why, and a reason with its paths.

use super::*;

/// What a notice's list shows of the torrents or files it tells of: one a line.
pub(crate) fn names_listed(names: &[String]) -> String {
    names.join("\n")
}

/// A line of a notice's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// A name or a text of Phantom's, in the text's own color; it wraps.
    Name(Sentence),
    /// A reason or a label, muted; it wraps.
    Muted(Sentence),
    /// A path or a link, on a line of its own: shortened when it doesn't fit, whole
    /// on hover. One inside a sentence is a piece of it.
    Path(String),
}

impl Line {
    /// What the line says.
    pub fn text(&self) -> &str {
        match self {
            Line::Name(t) | Line::Muted(t) => t.as_str(),
            Line::Path(t) => t,
        }
    }
}

/// What a notice's list says under its line, as data: groups of lines, a group (a name and what's
/// to say of it) set apart from the next.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub groups: Vec<Vec<Line>>,
}

impl Listing {
    /// `names`, a line each, then `why`, muted.
    pub fn new(names: &str, why: impl Into<Sentence>) -> Self {
        let mut groups: Vec<Vec<Line>> = names.lines().filter(|n| !n.is_empty()).map(|n| vec![Line::Name(n.into())]).collect();
        let why = why.into();
        if !why.is_empty() {
            groups.push(vec![Line::Muted(why)]);
        }
        Self { groups }
    }

    /// Only `why`'s lines: the notice's title already names the torrent.
    pub fn reason(why: &Reason) -> Self {
        Self { groups: vec![why.lines()] }
    }

    /// Each of `failures`: what failed, and why under it.
    pub fn of_failures(failures: impl IntoIterator<Item = (String, Sentence)>) -> Self {
        let groups = failures
            .into_iter()
            .map(|(what, why)| std::iter::once(Line::Name(what.into())).chain((!why.is_empty()).then_some(Line::Muted(why))).collect())
            .collect();
        Self { groups }
    }

    /// Each of `failures`: what failed (a link, a file or a torrent's name), and its reason under it.
    pub fn of_entries<'a>(failures: impl IntoIterator<Item = (&'a str, &'a Reason)>) -> Self {
        Self { groups: failures.into_iter().map(|(what, why)| std::iter::once(add_what(what)).chain(why.lines()).collect()).collect() }
    }

    /// `self` with one more group at its end.
    pub fn then(mut self, group: Vec<Line>) -> Self {
        if !group.is_empty() {
            self.groups.push(group);
        }
        self
    }

    /// Every line, in order.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.groups.iter().flatten()
    }

    /// Its lines, one each, as plain text.
    pub fn plain(&self) -> String {
        self.lines().map(Line::text).collect::<Vec<_>>().join("\n")
    }

    /// Whether a group has more than one line: the groups are then set further apart.
    pub fn is_apart(&self) -> bool {
        self.groups.iter().any(|g| g.len() > 1)
    }
}

/// Why something didn't happen, split for a list: words, then the paths each on a line of its own,
/// under a `label` when the words don't lead into them ("Still at:").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reason {
    pub text: Sentence,
    pub label: String,
    pub paths: Vec<String>,
}

impl Reason {
    pub fn new(text: impl Into<Sentence>) -> Self {
        Self { text: text.into(), label: String::new(), paths: Vec::new() }
    }

    /// `text`, which leads into `path`: "Something is already at".
    pub fn at(text: impl Into<Sentence>, path: &std::path::Path) -> Self {
        Self { paths: vec![path.display().to_string()], ..Self::new(text) }
    }

    /// `self`, with `paths` under `label`.
    pub fn still(self, label: &str, paths: Vec<String>) -> Self {
        Self { label: label.into(), paths, ..self }
    }

    /// The lines it makes: the words and the label muted, the paths each a line.
    pub fn lines(&self) -> Vec<Line> {
        let words = [self.text.clone(), self.label.as_str().into()].into_iter().filter(|t| !t.is_empty()).map(Line::Muted);
        words.chain(self.paths.iter().map(|p| Line::Path(p.clone()))).collect()
    }
}

impl From<Sentence> for Reason {
    fn from(text: Sentence) -> Self {
        Self::new(text)
    }
}

impl From<String> for Reason {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for Reason {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

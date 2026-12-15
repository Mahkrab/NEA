//! Lay out only the visible tail of the bounded session transcript.

use unicode_width::UnicodeWidthStr;
use unicode_segmentation::UnicodeSegmentation;

use super::{Line, Rect, Span, Frame, Screen, Entry, Stylize, row, GOLD, MINT, INK, ROSE, LILAC, MUTED};

/// ### Wrap long tokens and words without splitting a grapheme
///
/// * `text` - Display-safe text
/// * `width` - Positive number of available terminal columns
pub(super) fn wrap(text: &str, width: u16) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut cells = 0;
    let mut word = None;
    for (i, g) in text.grapheme_indices(true) {
        if cells + g.width() > usize::from(width) {
            let split = word.take().unwrap_or(i);
            lines.push(&text[start..split]);
            start = split;
            cells = text[start..i].width();
        }
        cells += g.width();
        if g == " " {
            word = Some(i + 1);
        }
    }
    lines.push(&text[start..]);
    lines
}

impl Entry {
    /// ### Place a sender and delivery state above the corresponding message
    ///
    /// * `width` - Transcript width in cells
    fn lines(&self, width: u16) -> Vec<Line<'_>> {
        let (heading, body, color) = match self {
            Self::Incoming(name, text) => (Some(Line::from(name.as_str()).fg(MINT).bold()), text.as_str(), INK),
            Self::Outgoing { text, state, .. } => {
                let color = match *state {
                    "Confirmed" => MINT,
                    "Queued" => GOLD,
                    _ => MUTED,
                };
                let line = Line::from(vec!["You".fg(LILAC).bold(), Span::raw("  "), Span::raw(*state).fg(color)]);
                (Some(line), text.as_deref().unwrap_or("Retried from the protected outbox"), INK)
            }
            Self::Notice(text) => (None, text.as_str(), MUTED),
            Self::Error(text) => (Some(Line::from("!  Attention").fg(ROSE).bold()), text.as_str(), ROSE),
        };
        let mut lines: Vec<_> = heading.into_iter().collect();
        lines.extend(wrap(body, width).into_iter().map(|s| Line::from(s).fg(color)));
        lines
    }
}

impl Screen {
    /// ### Count the scroll offset from the newest message
    ///
    /// * `area` - Space above the composer
    pub(super) fn transcript(&mut self, frame: &mut Frame, area: Rect) {
        let height = usize::from(area.height);
        let mut rows = Vec::new();
        for entry in self.entries.iter().rev() {
            if !rows.is_empty() {
                rows.push(Line::default());
            }
            rows.extend(entry.lines(area.width).into_iter().rev());
            if rows.len() >= height + self.scroll {
                break;
            }
        }
        self.scroll = self.scroll.min(rows.len().saturating_sub(height));
        for (i, line) in rows.into_iter().skip(self.scroll).take(height).enumerate() {
            frame.render_widget(line, row(area, area.height - 1 - i as u16));
        }
    }
}

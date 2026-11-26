//! Device-local reading preferences: typeface, leading, measure, and alignment. Text size stays
//! on the existing `font_scale` profile field; this object holds everything else so the reader,
//! Settings, and Account read one durable set of values.

use rune::Family;
use serde::{Deserialize, Serialize};

use crate::fonts::SERIF;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Typeface {
    #[default]
    Sans,
    Serif,
}

impl Typeface {
    pub(crate) fn family(self) -> Family {
        match self {
            Typeface::Sans => Family::Sans,
            Typeface::Serif => SERIF,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineHeight {
    Compact,
    #[default]
    Standard,
    Relaxed,
}

impl LineHeight {
    /// Multiplier of the scaled body size. The chapter title keeps its own display leading.
    pub(crate) fn multiplier(self) -> f32 {
        match self {
            LineHeight::Compact => 1.45,
            LineHeight::Standard => 1.70,
            LineHeight::Relaxed => 1.95,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    Narrow,
    #[default]
    Standard,
    Wide,
}

impl Measure {
    pub(crate) fn max_width(self) -> f32 {
        match self {
            Measure::Narrow => 620.0,
            Measure::Standard => 700.0,
            Measure::Wide => 760.0,
        }
    }

    pub(crate) fn padding(self, mobile: bool) -> f32 {
        match (self, mobile) {
            (Measure::Narrow, true) => 32.0,
            (Measure::Narrow, false) => 44.0,
            (Measure::Standard, true) => 20.0,
            (Measure::Standard, false) => 28.0,
            (Measure::Wide, true) => 16.0,
            (Measure::Wide, false) => 20.0,
        }
    }

    pub(crate) fn column_width(self, viewport: f32, mobile: bool) -> f32 {
        (viewport - self.padding(mobile) * 2.0)
            .max(1.0)
            .min(self.max_width())
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    #[default]
    Start,
    Justify,
}

impl Alignment {
    pub(crate) fn justifies(self) -> bool {
        matches!(self, Alignment::Justify)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReaderPrefs {
    pub typeface: Typeface,
    pub line_height: LineHeight,
    pub measure: Measure,
    pub alignment: Alignment,
}

/// Per field, so one unreadable value cannot hide the values next to it, and an unknown enum
/// name falls back to that field's default instead of failing the whole profile.
impl<'de> Deserialize<'de> for ReaderPrefs {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        let Some(fields) = value.as_object() else {
            return Ok(Self::default());
        };
        Ok(Self {
            typeface: match fields.get("typeface").and_then(|v| v.as_str()) {
                Some("serif") => Typeface::Serif,
                _ => Typeface::Sans,
            },
            line_height: match fields.get("line_height").and_then(|v| v.as_str()) {
                Some("compact") => LineHeight::Compact,
                Some("relaxed") => LineHeight::Relaxed,
                _ => LineHeight::Standard,
            },
            measure: match fields.get("measure").and_then(|v| v.as_str()) {
                Some("narrow") => Measure::Narrow,
                Some("wide") => Measure::Wide,
                _ => Measure::Standard,
            },
            alignment: match fields.get("alignment").and_then(|v| v.as_str()) {
                Some("justify") => Alignment::Justify,
                _ => Alignment::Start,
            },
        })
    }
}

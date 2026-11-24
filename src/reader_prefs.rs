//! Device-local reading preferences: typeface, leading, measure, and alignment. Text size stays
//! on the existing `font_scale` profile field; this object holds everything else so the reader,
//! Settings, and Account read one durable set of values.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Typeface {
    #[default]
    Sans,
    Serif,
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

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    #[default]
    Start,
    Justify,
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

//! Optional bundled catalogue. Taishan ships without seeded books; source plugins provide the
//! library. The empty constant keeps the offline reader code paths compiling for future imports.

pub struct Chapter {
    pub title: &'static str,
    pub body: &'static str,
}

pub struct Novel {
    pub id: &'static str,
    pub title: &'static str,
    pub author: &'static str,
    pub genre: &'static str,
    pub blurb: &'static str,
    pub status: &'static str,
    /// OKLCH hue for the cover gradient.
    pub hue: f32,
    pub updated: &'static str,
    pub chapters: &'static [Chapter],
}

impl Novel {
    pub fn words(&self) -> usize {
        self.chapters
            .iter()
            .map(|c| c.body.split_whitespace().count())
            .sum()
    }

    pub fn chapter_words(&self, chapter: usize) -> usize {
        self.chapters
            .get(chapter)
            .map_or(0, |c| c.body.split_whitespace().count())
    }

    pub fn minutes(&self, chapter: usize) -> usize {
        self.chapter_words(chapter).div_ceil(220).max(1)
    }
}

pub const NOVELS: &[Novel] = &[];

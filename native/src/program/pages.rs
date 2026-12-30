//! Indexed motion pages. NC lines, ATC indices, time, lookahead and flip
//! coordinates stay global. A page boundary is never a synthetic G-code stop.
use super::Motion;
use std::{
    borrow::Cow,
    ops::{Index, IndexMut, Range},
};

pub(crate) const PAGE: usize = 32768;
// Account the resident archive in bytes. Other audits also need IPWs and
// sweeps. Never try to allocate an unbounded number of expanded arc pages.
const ARCHIVE_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug)]
pub struct Moves {
    pages: Vec<Vec<Motion>>,
    span: usize,
    len: usize,
    segmented: bool,
}

impl Moves {
    pub(super) fn new(page: Option<usize>) -> Self {
        Self {
            pages: vec![],
            span: page.unwrap_or(usize::MAX),
            len: 0,
            segmented: page.is_some(),
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn segmented(&self) -> bool {
        self.segmented
    }
    pub fn pages(&self) -> usize {
        self.pages.len()
    }
    pub(crate) fn span(&self) -> usize {
        self.span
    }
    pub(super) fn push(&mut self, m: Motion) -> Result<(), String> {
        if self.len % self.span == 0 {
            let mut p = Vec::new();
            if self.segmented {
                if self.len + self.span > ARCHIVE_BYTES / std::mem::size_of::<Motion>() {
                    return Err("分段运动历史超过内存预算".into());
                }
                p.try_reserve_exact(self.span)
                    .map_err(|_| "无法分配运动页")?;
            }
            self.pages.push(p);
        }
        self.pages.last_mut().unwrap().push(m);
        self.len += 1;
        Ok(())
    }
    pub fn last(&self) -> Option<&Motion> {
        self.pages.last()?.last()
    }
    pub(super) fn last_mut(&mut self) -> Option<&mut Motion> {
        self.pages.last_mut()?.last_mut()
    }
    pub fn get(&self, i: usize) -> Option<&Motion> {
        (i < self.len).then(|| &self[i])
    }
    pub fn par_iter(&self) -> impl rayon::iter::IndexedParallelIterator<Item = &Motion> {
        use rayon::prelude::*;
        (0..self.len).into_par_iter().map(|i| &self[i])
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Motion> + ExactSizeIterator {
        (0..self.len).map(|i| &self[i])
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Motion> {
        self.pages.iter_mut().flatten()
    }
    pub fn partition_point(&self, mut pred: impl FnMut(&Motion) -> bool) -> usize {
        let page = self.pages.partition_point(|p| pred(p.last().unwrap()));
        if page == self.pages.len() {
            self.len
        } else {
            page * self.span + self.pages[page].partition_point(pred)
        }
    }
    // A batch always terminates at the current page. Never flatten the archive.
    pub(crate) fn chunk(&self, start: usize, end: usize) -> &[Motion] {
        if start == end {
            return &[];
        }
        let page = &self.pages[start / self.span];
        let off = start % self.span;
        &page[off..page.len().min(off + end - start)]
    }
    // Up to eight future moves are needed to certify chip separation.
    pub(crate) fn lookahead(&self, start: usize) -> Cow<'_, [Motion]> {
        let end = (start + 8).min(self.len);
        let slice = self.chunk(start, end);
        if slice.len() == end - start {
            Cow::Borrowed(slice)
        } else {
            Cow::Owned((start..end).map(|i| self[i]).collect())
        }
    }
    pub(crate) fn range(&self, r: Range<usize>) -> impl ExactSizeIterator<Item = &Motion> {
        r.map(|i| &self[i])
    }
}
impl Index<usize> for Moves {
    type Output = Motion;
    fn index(&self, i: usize) -> &Motion {
        &self.pages[i / self.span][i % self.span]
    }
}
impl IndexMut<usize> for Moves {
    fn index_mut(&mut self, i: usize) -> &mut Motion {
        &mut self.pages[i / self.span][i % self.span]
    }
}
impl<'a> IntoIterator for &'a Moves {
    type Item = &'a Motion;
    type IntoIter = std::iter::Flatten<std::slice::Iter<'a, Vec<Motion>>>;
    fn into_iter(self) -> Self::IntoIter {
        self.pages.iter().flatten()
    }
}

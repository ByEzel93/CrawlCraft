//! The links of a crawl, kept so that a copy costs next to nothing and a change to one of the
//! copies touches only a small part: the analysis reads a copy while the crawl goes on adding.

use std::sync::Arc;

use crate::page::LinkRecord;

/// How many links stand together. A change copies at most the blocks it touches.
const BLOCK: usize = 1024;

/// Links in the order they were added, in blocks shared between copies.
#[derive(Clone, Debug, Default)]
pub struct LinkList {
    blocks: Vec<Block>,
}

/// Links that stand together in a [`LinkList`].
#[derive(Clone, Debug)]
pub struct Block {
    /// The place of its first link in the whole list.
    start: usize,
    links: Arc<Vec<LinkRecord>>,
}

impl LinkList {
    pub fn len(&self) -> usize {
        self.blocks.last().map_or(0, |b| b.start + b.links.len())
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn iter(&self) -> Iter<'_> {
        self.blocks.iter().flat_map(|b| b.links.iter())
    }

    pub fn get(&self, at: usize) -> Option<&LinkRecord> {
        let block = self.blocks.get(self.blocks.partition_point(|b| b.start <= at).checked_sub(1)?)?;
        block.links.get(at - block.start)
    }

    pub fn push(&mut self, link: LinkRecord) {
        let start = self.len();
        match self.blocks.last_mut().filter(|b| b.links.len() < BLOCK) {
            Some(b) => Arc::make_mut(&mut b.links).push(link),
            None => self.blocks.push(Block { start, links: Arc::new(vec![link]) }),
        }
    }

    /// Keeps the links `keep` says yes to, in their order.
    pub fn retain(&mut self, keep: impl Fn(&LinkRecord) -> bool) {
        let mut start = 0;
        self.blocks.retain_mut(|b| {
            if !b.links.iter().all(&keep) {
                Arc::make_mut(&mut b.links).retain(&keep);
            }
            b.start = start;
            start += b.links.len();
            !b.links.is_empty()
        });
    }
}

/// The links of a [`LinkList`], in order.
pub type Iter<'a> = std::iter::FlatMap<std::slice::Iter<'a, Block>, std::slice::Iter<'a, LinkRecord>, fn(&'a Block) -> std::slice::Iter<'a, LinkRecord>>;

impl<'a> IntoIterator for &'a LinkList {
    type Item = &'a LinkRecord;
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

impl Extend<LinkRecord> for LinkList {
    fn extend<I: IntoIterator<Item = LinkRecord>>(&mut self, links: I) {
        links.into_iter().for_each(|l| self.push(l));
    }
}

impl From<Vec<LinkRecord>> for LinkList {
    fn from(links: Vec<LinkRecord>) -> LinkList {
        let mut list = LinkList::default();
        list.extend(links);
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::LinkKind;

    fn link(i: usize) -> LinkRecord {
        LinkRecord::declared(&format!("/{}", i % 7), &format!("/{i}"), LinkKind::Hyperlink)
    }

    fn shared(a: &LinkList, b: &LinkList) -> usize {
        a.blocks.iter().zip(&b.blocks).filter(|(a, b)| Arc::ptr_eq(&a.links, &b.links)).count()
    }

    #[test]
    fn a_change_leaves_copies_alone_and_copies_only_the_blocks_it_touches() {
        let mut list = LinkList::from((0..5 * BLOCK + 10).map(link).collect::<Vec<_>>());
        let copy = list.clone();
        list.push(link(0));
        assert_eq!((list.len(), copy.len()), (copy.len() + 1, copy.iter().count()));
        assert_eq!(shared(&list, &copy), copy.blocks.len() - 1);

        let mut fewer = copy.clone();
        fewer.retain(|l| l.to != "/3");
        assert_eq!((fewer.len(), shared(&fewer, &copy)), (copy.len() - 1, copy.blocks.len() - 1));
    }

    #[test]
    fn it_reads_like_a_plain_list_after_any_change() {
        let mut plain: Vec<LinkRecord> = (0..3 * BLOCK).map(link).collect();
        let mut list = LinkList::from(plain.clone());
        // Takes a whole block out, and some links of the others.
        let keep = |l: &LinkRecord| l.from != "/2" && l.to.trim_start_matches('/').parse::<usize>().is_ok_and(|i| !(BLOCK..2 * BLOCK).contains(&i));
        for _ in 0..2 {
            plain.retain(keep);
            list.retain(keep);
            plain.extend((0..BLOCK).map(link));
            list.extend((0..BLOCK).map(link));
        }
        assert_eq!(list.len(), plain.len());
        assert!(list.iter().map(|l| &l.to).eq(plain.iter().map(|l| &l.to)));
        for at in [0, BLOCK - 1, BLOCK, plain.len() / 2, plain.len() - 1, plain.len()] {
            assert_eq!(list.get(at).map(|l| &l.to), plain.get(at).map(|l| &l.to), "{at}");
        }
    }
}

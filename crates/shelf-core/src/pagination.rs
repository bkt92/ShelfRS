use serde::Serialize;

/// Simple pagination matching `cps/pagination.py:Pagination`.
#[derive(Debug, Clone, Serialize)]
pub struct Pagination {
    pub page: usize,
    pub per_page: usize,
    pub total_count: usize,
}

impl Pagination {
    pub fn new(page: usize, per_page: usize, total_count: usize) -> Self {
        Self {
            page: page.max(1),
            per_page: per_page.max(1),
            total_count,
        }
    }

    pub fn offset(&self) -> usize {
        (self.page - 1) * self.per_page
    }

    pub fn next_offset(&self) -> usize {
        self.page * self.per_page
    }

    pub fn previous_offset(&self) -> usize {
        self.page.saturating_sub(2) * self.per_page
    }

    pub fn last_offset(&self) -> usize {
        self.total_count.saturating_sub(self.per_page)
    }

    pub fn pages(&self) -> usize {
        if self.total_count == 0 {
            0
        } else {
            (self.total_count + self.per_page - 1) / self.per_page
        }
    }

    pub fn has_prev(&self) -> bool {
        self.page > 1
    }

    pub fn has_next(&self) -> bool {
        self.page < self.pages()
    }

    pub fn iter_pages(
        &self,
        left_edge: usize,
        left_current: usize,
        right_current: usize,
        right_edge: usize,
    ) -> Vec<Option<usize>> {
        let pages = self.pages();
        let mut last = 0usize;
        let mut out = Vec::new();
        let lc = self.page.saturating_sub(left_current + 1);
        let rc = self.page + right_current + 1;
        let re = pages.saturating_sub(right_edge);

        for num in 1..=pages {
            if num <= left_edge || (lc < num && num < rc) || num > re {
                if last + 1 != num {
                    out.push(None);
                }
                out.push(Some(num));
                last = num;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pagination_basic() {
        let p = Pagination::new(2, 10, 45);
        assert_eq!(p.offset(), 10);
        assert_eq!(p.pages(), 5);
        assert!(p.has_prev());
        assert!(p.has_next());
        assert_eq!(p.last_offset(), 35);
    }

    #[test]
    fn test_iter_pages_with_ellipsis() {
        let p = Pagination::new(5, 10, 200);
        let pages = p.iter_pages(2, 2, 2, 2);
        assert_eq!(
            pages,
            vec![
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(5),
                Some(6),
                Some(7),
                None,
                Some(19),
                Some(20),
            ]
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Asc,
    Desc,
}

impl Direction {
    pub fn as_sql(&self) -> &'static str {
        match self {
            Direction::Asc => "ASC",
            Direction::Desc => "DESC",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sort {
    pub field: String,
    pub direction: Direction,
}

impl Sort {
    pub fn asc(field: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            direction: Direction::Asc,
        }
    }
    pub fn desc(field: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            direction: Direction::Desc,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pageable {
    pub page: u32,
    pub size: u32,
    pub sort: Option<Sort>,
}

impl Pageable {
    /// `page` is 0-based.
    pub fn of(page: u32, size: u32) -> Self {
        Self {
            page,
            size,
            sort: None,
        }
    }

    pub fn with_sort(mut self, sort: Sort) -> Self {
        self.sort = Some(sort);
        self
    }

    pub fn offset(&self) -> u32 {
        self.page.saturating_mul(self.size)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub content: Vec<T>,
    pub total_elements: i64,
    pub total_pages: u32,
    pub page: u32,
    pub size: u32,
}

impl<T> Page<T> {
    pub fn new(content: Vec<T>, total_elements: i64, pageable: &Pageable) -> Self {
        let size = pageable.size.max(1) as i64;
        let total_pages = ((total_elements + size - 1) / size) as u32;
        Self {
            content,
            total_elements,
            total_pages,
            page: pageable.page,
            size: pageable.size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_as_sql() {
        assert_eq!(Direction::Asc.as_sql(), "ASC");
        assert_eq!(Direction::Desc.as_sql(), "DESC");
    }

    #[test]
    fn sort_constructors() {
        let asc = Sort::asc("name");
        assert_eq!(asc.field, "name");
        assert_eq!(asc.direction, Direction::Asc);

        let desc = Sort::desc("age");
        assert_eq!(desc.field, "age");
        assert_eq!(desc.direction, Direction::Desc);
    }

    #[test]
    fn pageable_offset_and_sort() {
        let p = Pageable::of(0, 10);
        assert_eq!(p.offset(), 0);
        assert!(p.sort.is_none());

        let p2 = Pageable::of(3, 25).with_sort(Sort::desc("created_at"));
        assert_eq!(p2.offset(), 75);
        assert_eq!(p2.sort, Some(Sort::desc("created_at")));

        let overflow = Pageable::of(u32::MAX, 2);
        assert_eq!(overflow.offset(), u32::MAX);
    }

    #[test]
    fn page_total_pages_calculation() {
        let p = Pageable::of(0, 10);
        assert_eq!(Page::<i32>::new(vec![], 0, &p).total_pages, 0);
        assert_eq!(Page::new(vec![1], 1, &p).total_pages, 1);
        assert_eq!(Page::new(vec![1], 10, &p).total_pages, 1);
        assert_eq!(Page::new(vec![1], 11, &p).total_pages, 2);

        // size == 0 is clamped to 1 to avoid division by zero
        let zero_size = Pageable::of(0, 0);
        assert_eq!(Page::new(vec![1], 3, &zero_size).total_pages, 3);
    }
}

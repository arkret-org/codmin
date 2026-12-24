//! Cross-page cursor pagination value used by the admin SPA.

/// Cursor-shaped pagination result. `NextPage::Cursor` means the
/// server links another page. It is an opaque base64url string produced
/// by the backend and fed back unchanged on the next request.
///
/// This is a SPA-local aggregate (no `Serialize`/`Deserialize`) assembled
/// from a JSON:API paginated envelope; it never appears on the wire.
#[derive(Debug, Clone, Default)]
pub struct CursorPage<T> {
    pub data: Vec<T>,
    pub next: NextPage,
    /// Total when the server populated `meta.count` (best-effort).
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum NextPage {
    #[default]
    End,
    Cursor(String),
    Invalid,
}

impl NextPage {
    pub(crate) fn valid_cursor(value: &str, seen: impl FnOnce(&str) -> bool) -> bool {
        !value.trim().is_empty() && !seen(value)
    }

    pub fn checked<'a>(self, mut history: impl Iterator<Item = &'a str>) -> Self {
        match self {
            Self::Cursor(value)
                if !Self::valid_cursor(&value, |key| history.any(|old| old == key)) =>
            {
                Self::Invalid
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NextPage;

    #[test]
    fn cursor_cycles_are_not_the_last_page() {
        for next in ["", "a", "b"] {
            assert_eq!(
                NextPage::Cursor(next.into()).checked(["a", "b"].into_iter()),
                NextPage::Invalid
            );
        }
        assert_eq!(NextPage::End.checked(["a"].into_iter()), NextPage::End);
    }
}

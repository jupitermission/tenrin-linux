//! Counts in words people read: "1 window", "3 windows", never "window(s)".

/// `n` and the right form of the noun. Give both forms, as English plurals
/// aren't always an added "s".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn one_is_singular_and_every_other_number_plural() {
        assert_eq!(count(0, "open window", "open windows"), "0 open windows");
        assert_eq!(count(1, "open window", "open windows"), "1 open window");
        assert_eq!(count(2, "migration", "migrations"), "2 migrations");
    }
}

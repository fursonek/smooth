/// A leading --data-dir selects the existing portable storage mode for this invocation.
pub fn data_dir(args: &[String]) -> Result<(Option<&str>, &[String]), &'static str> {
    if args.first().is_none_or(|arg| arg != "--data-dir") {
        return Ok((None, args));
    }
    let folder = args.get(1).filter(|p| !p.trim().is_empty() && !p.starts_with("--")).ok_or("--data-dir needs a folder")?;
    let rest = &args[2..];
    if rest.first().is_some_and(|arg| arg == "--data-dir") {
        return Err("--data-dir can only be given once");
    }
    Ok((Some(folder), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_directory_is_optional_and_preserves_the_command() {
        let ordinary = ["--quit"].map(String::from);
        assert_eq!(data_dir(&[]), Ok((None, &[][..])));
        assert_eq!(data_dir(&ordinary), Ok((None, &ordinary[..])));
        let args = ["--data-dir", r"D:\Smooth Data", "--quit"].map(String::from);
        assert_eq!(data_dir(&args), Ok((Some(r"D:\Smooth Data"), &args[2..])));
        let start = ["--data-dir", "portable"].map(String::from);
        assert_eq!(data_dir(&start), Ok((Some("portable"), &start[2..])));
    }

    #[test]
    fn data_directory_rejects_missing_and_duplicate_values() {
        for args in [vec!["--data-dir"], vec!["--data-dir", ""], vec!["--data-dir", " "], vec!["--data-dir", "--try"], vec!["--data-dir", "one", "--data-dir", "two"]] {
            assert!(data_dir(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
    }
}

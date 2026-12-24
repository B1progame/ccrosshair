//! Command line, including the subset of Inno Setup switches the 1.x updater sends.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub silent: bool,
    pub uninstall: bool,
    /// Start the app again after a silent update.
    pub relaunch: bool,
    pub dir: Option<String>,
    pub log: Option<String>,
}

/// Unknown switches are ignored on purpose.
pub fn parse<I: IntoIterator<Item = String>>(items: I) -> Args {
    let mut args = Args::default();
    for item in items {
        let (name, value) = match item.split_once('=') {
            Some((n, v)) => (n.to_ascii_uppercase(), Some(v.trim_matches('"').to_string())),
            None => (item.to_ascii_uppercase(), None),
        };
        match (name.as_str(), value) {
            ("/SILENT" | "/VERYSILENT", None) => args.silent = true,
            ("/RELAUNCH", None) => args.relaunch = true,
            ("--UNINSTALL", None) => args.uninstall = true,
            ("/DIR", Some(v)) => args.dir = Some(v),
            ("/LOG", Some(v)) if !v.is_empty() => args.log = Some(v),
            _ => {}
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(list: &[&str]) -> Args {
        parse(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn old_updater_command_line() {
        let a = run(&[
            "/SP-", "/SILENT", "/NORESTART", "/CURRENTUSER", "/CLOSEAPPLICATIONS",
            "/FORCECLOSEAPPLICATIONS", r"/DIR=C:\Users\a b\App", r"/LOG=C:\t\setup.log",
        ]);
        assert!(a.silent && !a.uninstall);
        assert_eq!(a.dir.as_deref(), Some(r"C:\Users\a b\App"));
        assert_eq!(a.log.as_deref(), Some(r"C:\t\setup.log"));
    }

    #[test]
    fn case_quotes_and_uninstall() {
        let a = run(&["/verysilent", "/dir=\"D:\\x\"", "--uninstall"]);
        assert!(a.silent && a.uninstall);
        assert_eq!(a.dir.as_deref(), Some(r"D:\x"));
    }

    #[test]
    fn nothing_and_unknown() {
        assert_eq!(run(&["/NOPE", "/LOG", "/SILENTLY"]), Args::default());
    }
}

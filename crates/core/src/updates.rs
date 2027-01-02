//! Newer versions of programs, as the package manager of Windows lists them.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The version there is.
    pub to: String,
    /// It does not say which version it has. It may be the newest already, and would be installed again.
    pub unknown: bool,
    /// It wants to be updated only when somebody asks for it by name.
    pub alone: bool,
}
impl App {
    /// Whether it is ticked before anybody has chosen.
    pub fn usual(&self) -> bool {
        !self.unknown && !self.alone
    }
    /// The package manager goes by names. It takes the BatteryHub of krisgfx9 for an old version of "Battery Hub", which is a program of
    /// somebody else, and would install that beside it.
    fn mistaken(&self) -> bool {
        self.id == "DORON177.BatteryHub" && self.name == "BatteryHub"
    }
}

/// How many columns of a console a letter takes.
fn wide(c: char) -> usize {
    let two = [(0x1100, 0x115f), (0x2e80, 0xa4cf), (0xac00, 0xd7a3), (0xf900, 0xfaff), (0xfe30, 0xfe6f), (0xff00, 0xff60), (0xffe0, 0xffe6), (0x1f300, 0x1faff), (0x20000, 0x3fffd)];
    1 + two.iter().any(|(a, b)| (*a..=*b).contains(&(c as u32))) as usize
}
/// The part of a line between two columns.
fn between(line: &str, from: usize, to: usize) -> String {
    let mut at = 0;
    let part = line.chars().filter(|c| {
        let here = at;
        at += wide(*c);
        (from..to).contains(&here)
    });
    part.collect::<String>().trim().into()
}
/// Where the words of a heading begin.
fn columns(head: &str) -> Vec<usize> {
    let (mut at, mut gap, mut out) = (0, true, vec![]);
    for c in head.chars() {
        if gap && c != ' ' {
            out.push(at);
        }
        gap = c == ' ';
        at += wide(c);
    }
    out
}

/// What `winget upgrade` prints: a table, and perhaps a second one with those that want to be asked for by name. The words in it are in
/// the language of Windows.
pub fn apps(text: &str) -> Vec<App> {
    // It draws how far it is over and over on the same line.
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("")).collect();
    let (mut out, mut table, mut tables): (Vec<App>, Option<Vec<usize>>, usize) = (vec![], None, 0);
    for (i, line) in lines.iter().enumerate() {
        let rule = line.len() > 20 && line.trim().chars().all(|c| c == '-');
        if rule && i > 0 {
            table = Some(columns(lines[i - 1])).filter(|c| (4..=5).contains(&c.len()));
            tables += 1;
            continue;
        }
        let Some(c) = &table else { continue };
        let part = |n: usize| c.get(n).map_or(String::new(), |from| between(line, *from, c.get(n + 1).copied().unwrap_or(usize::MAX)));
        let a = App { name: part(0), id: part(1), version: part(2), to: part(3), ..Default::default() };
        // The line below the table, and ids that were cut off, are none.
        if [&a.name, &a.id, &a.version, &a.to].iter().any(|t| t.is_empty()) || a.id.contains([' ', '…']) || !a.to.contains(|c: char| c.is_ascii_digit()) {
            table = table.filter(|_| a.id.contains('…'));
            continue;
        }
        if !out.iter().any(|o| o.id == a.id) && !a.mistaken() {
            out.push(App { unknown: !a.version.contains(|c: char| c.is_ascii_digit()), alone: tables > 1, ..a });
        }
    }
    out
}

/// How an update went, by what the package manager says when it ends.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Done,
    /// Installed, but Windows has to start again.
    Restart,
    Failed(String),
}
pub fn end(code: i32) -> End {
    let why = match code as u32 {
        0 => return End::Done,
        0x8a150109 | 0x8a15010b => return End::Restart,
        0x8a150101 | 0x8a150103 | 0x8a150111 => "Close the program first",
        0x8a150102 => "Another installation is under way",
        0x8a150105 => "The disk is full",
        0x8a150107 | 0x8a150008 => "No connection",
        0x8a15010a => "Restart Windows first",
        0x8a15010c | 0x800704c7 => "Cancelled",
        0x8a15010d => "It is there already",
        0x8a15010f => "This computer does not allow it",
        0x8a150011 => "What arrived is not what was published",
        0x8a15002b => "No update that fits this computer",
        c => return End::Failed(format!("Its installer gave up (0x{c:08X})")),
    };
    End::Failed(why.into())
}

/// The name of an update of Windows without what every one of them says, and whether it is only what the virus scanner looks for.
pub fn is_signatures(title: &str) -> bool {
    title.contains("KB2267602")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn another_program_of_nearly_the_same_name_is_no_update() {
        let list = |name: &str, has: &str| apps(&format!("Name        Id                  Version Available Source\n{}\n{name:<12}DORON177.BatteryHub {has:<8}3.0.1     winget\n", "-".repeat(56)));
        assert!(list("BatteryHub", "1.1.5").is_empty());
        assert_eq!(list("Battery Hub", "3.0.0").len(), 1);
    }
    const LIST: &str = "\r   - \r   \\ \r                         \rName                     Id                   Version       Available Source\r\n\
----------------------------------------------------------------------------\r\n\
Battery Hub              DORON177.BatteryHub  1.1.5         3.0.0     winget\r\n\
HandBrake 1.11.2         HandBrake.HandBrake  1.11.2        1.12.0    winget\r\n\
Odd One                  Some.Odd             Unknown       2.0       winget\r\n\
Old One                  Some.Old             < 1.4.2       1.5       winget\r\n\
Long name that is cut o… Some.Long.Id.That.I… 1.0           2.0       winget\r\n\
PowerShell 7.6.11.0-x64  Microsoft.PowerShell 7.6.11.0      7.7.1.0   winget\r\n\
6 upgrades available.\r\n\r\n\
The following packages have an upgrade available, but require explicit targeting for upgrade:\r\n\
Name    Id              Version Available Source\r\n\
------------------------------------------------\r\n\
Discord Discord.Discord 1.0.1   1.0.9     winget\r\n";
    #[test]
    fn reads_the_list() {
        let all = apps(LIST);
        let ids: Vec<&str> = all.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["DORON177.BatteryHub", "HandBrake.HandBrake", "Some.Odd", "Some.Old", "Microsoft.PowerShell", "Discord.Discord"]);
        assert_eq!((all[0].name.as_str(), all[0].version.as_str(), all[0].to.as_str()), ("Battery Hub", "1.1.5", "3.0.0"));
        assert_eq!(all[3].version, "< 1.4.2");
        assert_eq!(all.iter().map(App::usual).collect::<Vec<_>>(), [true, true, false, true, true, false]);
        assert!(all[2].unknown && all[5].alone);
    }
    #[test]
    fn nothing_to_update_is_nothing() {
        for t in ["", "No installed package found matching input criteria.\r\n", "Es wurde kein installiertes Paket gefunden.\n"] {
            assert_eq!(apps(t), []);
        }
    }
    #[test]
    fn wide_letters_take_two_columns() {
        let t = "名前     ID       バージョン 利用可能 ソース\n-------------------------------------------\n微信     Te.Chat  3.9        4.0      winget\n";
        assert_eq!(apps(t), [App { id: "Te.Chat".into(), name: "微信".into(), version: "3.9".into(), to: "4.0".into(), ..Default::default() }]);
    }
    #[test]
    fn says_how_it_went() {
        assert_eq!((end(0), end(0x8a150109_u32 as i32)), (End::Done, End::Restart));
        assert_eq!(end(0x8a150101_u32 as i32), End::Failed("Close the program first".into()));
        assert_eq!(end(1603), End::Failed("Its installer gave up (0x00000643)".into()));
    }
}
